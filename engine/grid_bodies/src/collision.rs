//! What the blocks of a world mean to something that moves through or rests on them: the collision of each block, and the terrain of a level
//! and the voxels of a ship as sources of it for [`physics`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use block_models::{BlockTable, PropertyHandle, SharedBlockTable, engine};
use physics::{BrickHint, Collision, CollisionSource, Squish, Surface};
use server::{GridView, ServerWorld};
use voxel_grid::{Brick, ChannelIndex, Grid};
use voxel_space::{BrickCoordinate, GridId, LevelIndex, VoxelCoordinate};

/// The brick a source read a voxel of last, so that its other voxels are read from it without asking the world again: a body's colliders read all 32,768 voxels of a
/// brick one after another, and asking the world for each took look-ups in ordered maps and two counts of references, most of the time of making them. A source borrows
/// the world while it lives, so what is in the brick cannot change under it.
#[derive(Debug, Default)]
pub struct LastBrick(Option<(BrickCoordinate, Arc<Brick>)>);

impl LastBrick {
    /// The brick at `coordinate`, from `fetch` if it is not the one read last; `None` if it cannot be read.
    fn get(
        &mut self,
        coordinate: BrickCoordinate,
        fetch: impl FnOnce() -> Option<Arc<Brick>>,
    ) -> Option<&Brick> {
        if !matches!(&self.0, Some((held, _)) if *held == coordinate) {
            self.0 = fetch().map(|brick| (coordinate, brick));
        }
        self.0.as_ref().map(|(_, brick)| &**brick)
    }
}

/// What each block's shape means to something moving through it, worked out once: the whole cube, the boxes in it, or nothing (air, and
/// the blocks a game says can be passed through, such as flames). The sources below share one, so a body that meets several ships at
/// once needs only the one table.
///
/// It follows the table it was made for: when that is replaced (a [`SharedBlockTable`]), what was worked out is forgotten and worked out again from the new one, at the
/// next question. (The colliders that were made of the old answers are the business of whoever made them.)
#[derive(Debug)]
pub struct BlockCollisions {
    shared: SharedBlockTable,
    passable: Option<PropertyHandle<bool>>,
    worked: RefCell<Worked>,
}

/// What was worked out, and from which table.
#[derive(Debug)]
struct Worked {
    table: Arc<BlockTable>,
    version: u64,
    cache: HashMap<u32, Collision>,
    /// Where the table keeps the friction and the restitution of a block, and whether any block of it has a surface of its own.
    friction: Option<PropertyHandle<u16>>,
    restitution: Option<PropertyHandle<u16>>,
    /// Where it keeps how far a block gives way, its sag, its damping and its damping of rocking.
    squish: [Option<PropertyHandle<u16>>; 7],
    has_surfaces: bool,
    /// Where the table keeps what a face of a block takes before it breaks, and the least that any block does, if any can break.
    strength: Option<PropertyHandle<u32>>,
    weakest: Option<u32>,
}

impl Worked {
    fn from(table: Arc<BlockTable>, version: u64) -> Self {
        // (A table that does not declare the engine's properties has no surfaces.)
        let friction = table.handle(&engine::FRICTION).ok();
        let restitution = table.handle(&engine::RESTITUTION).ok();
        let squish = [
            engine::SQUISH_DEPTH,
            engine::SQUISH_SAG,
            engine::SQUISH_DAMPING,
            engine::SQUISH_TILT_DAMPING,
            engine::SQUISH_SLOW_RETURN,
            engine::SQUISH_FIRMING,
            engine::SQUISH_CRUMPLE,
        ]
        .map(|key| table.handle(&key).ok());
        // (A block that does not give way is no surface of its own, whatever its sag and damping say.)
        let differs = |handle: Option<PropertyHandle<u16>>, ordinary: u16| {
            handle.is_some_and(|handle| table.is_ever_other_than(handle, ordinary))
        };
        let has_surfaces = differs(friction, engine::FRICTION.default_value())
            || differs(restitution, engine::RESTITUTION.default_value())
            || differs(squish[0], engine::SQUISH_DEPTH.default_value());
        let strength = table.handle(&engine::STRENGTH).ok();
        let weakest = strength.and_then(|handle| {
            (0..table.block_count() as u32)
                .flat_map(|block| {
                    let table = &table;
                    (0..table.state_count(block))
                        .map(move |state| table.get_of(handle, block, state))
                })
                .filter(|&strength| strength > 0)
                .min()
        });
        Self {
            table,
            version,
            cache: HashMap::new(),
            friction,
            restitution,
            squish,
            has_surfaces,
            strength,
            weakest,
        }
    }
}

impl BlockCollisions {
    /// For a table that is not replaced. `passable` is the property of the game that says a block can be passed through, if it has one.
    pub fn new(table: impl Into<Arc<BlockTable>>, passable: Option<PropertyHandle<bool>>) -> Self {
        Self::following(&SharedBlockTable::new(table), passable)
    }

    /// For the table of a server, which is replaced while it runs. A replacement declares the properties the table did, so `passable` stays right.
    pub fn following(shared: &SharedBlockTable, passable: Option<PropertyHandle<bool>>) -> Self {
        let (table, version) = shared.snapshot();
        Self {
            shared: shared.clone(),
            passable,
            worked: RefCell::new(Worked::from(table, version)),
        }
    }

    /// The table that the answers are from now.
    pub fn table(&self) -> Arc<BlockTable> {
        let mut worked = self.worked.borrow_mut();
        self.keep_up(&mut worked);
        Arc::clone(&worked.table)
    }

    /// What the block in this state, standing in this orientation, is to a body.
    pub fn of(&self, block: u32, state: u32, orientation: u32) -> Collision {
        let mut worked = self.worked.borrow_mut();
        self.keep_up(&mut worked);
        let Worked { table, cache, .. } = &mut *worked;
        let model = table.model_of(block, state, orientation);
        let passable = self.passable;
        cache
            .entry(model.get())
            .or_insert_with(|| {
                let shape = table.shape(model);
                if passable.is_some_and(|handle| table.get(handle, model)) || shape.is_empty() {
                    Collision::Empty
                } else if shape.is_full() {
                    Collision::Full
                } else {
                    Collision::Partial(shape.boxes().to_vec().into())
                }
            })
            .clone()
    }

    /// Whether the block is nothing to a body in every state it has (air, a block with no shape, a block that bodies pass through): a voxel of it can be left out of a look at
    /// what a brick holds. A block that the table does not know is a whole cube, and so is not. (Whether a shape is empty does not depend on how the block is turned.)
    pub fn is_always_empty(&self, block: u32) -> bool {
        let states = self.table().state_count(block);
        (0..states).all(|state| self.of(block, state, 0) == Collision::Empty)
    }

    /// Whether any block has a surface of its own in some state.
    pub fn has_surfaces(&self) -> bool {
        let mut worked = self.worked.borrow_mut();
        self.keep_up(&mut worked);
        worked.has_surfaces
    }

    /// The surface of the block in this state.
    pub fn surface_of(&self, block: u32, state: u32) -> Surface {
        let mut worked = self.worked.borrow_mut();
        self.keep_up(&mut worked);
        if !worked.has_surfaces {
            return Surface::ORDINARY;
        }
        let read = |handle: Option<PropertyHandle<u16>>, ordinary: u16| {
            handle.map_or(ordinary, |handle| worked.table.get_of(handle, block, state))
        };
        let [
            depth,
            sag,
            damping,
            tilt_damping,
            slow_return,
            firming,
            crumple,
        ] = worked.squish;
        let depth = read(depth, 0);
        Surface {
            friction: read(worked.friction, Surface::ORDINARY.friction),
            restitution: read(worked.restitution, Surface::ORDINARY.restitution),
            squish: if depth == 0 {
                Squish::NONE
            } else {
                Squish {
                    depth,
                    sag: read(sag, engine::SQUISH_SAG.default_value()),
                    damping: read(damping, engine::SQUISH_DAMPING.default_value()),
                    tilt_damping: read(tilt_damping, engine::SQUISH_TILT_DAMPING.default_value()),
                    slow_return: read(slow_return, engine::SQUISH_SLOW_RETURN.default_value()),
                    firming: read(firming, engine::SQUISH_FIRMING.default_value()),
                    crumple: read(crumple, engine::SQUISH_CRUMPLE.default_value()),
                }
            },
        }
    }

    /// The force one face of the block in this state takes before it breaks, in kilonewtons (`engine:strength`); `None` for one that force never breaks.
    pub fn strength_of(&self, block: u32, state: u32) -> Option<u32> {
        let mut worked = self.worked.borrow_mut();
        self.keep_up(&mut worked);
        let strength = worked.table.get_of(worked.strength?, block, state);
        (strength > 0).then_some(strength)
    }

    /// The least that any block takes before it breaks, if any block can.
    pub fn weakest_strength(&self) -> Option<u32> {
        let mut worked = self.worked.borrow_mut();
        self.keep_up(&mut worked);
        worked.weakest
    }

    /// Whether the block has a surface of its own in any state it has.
    pub fn has_a_surface(&self, block: u32) -> bool {
        let states = self.table().state_count(block);
        (0..states).any(|state| self.surface_of(block, state) != Surface::ORDINARY)
    }

    /// Forgets what was worked out if the table was replaced since. (One atomic read when it was not: this is asked of every voxel.)
    fn keep_up(&self, worked: &mut Worked) {
        if self.shared.version() != worked.version {
            let (table, version) = self.shared.snapshot();
            *worked = Worked::from(table, version);
        }
    }
}

/// What the block at a voxel is to a body, given how to read the value a channel has there (`None` when it cannot be read: terrain that cannot be read is a wall, not
/// a void). The sources below differ in where the values come from and in nothing else.
fn collision_of_voxel(
    collisions: &BlockCollisions,
    block_channel: ChannelIndex,
    state_channel: ChannelIndex,
    orientation_channel: Option<ChannelIndex>,
    mut read: impl FnMut(ChannelIndex) -> Option<u32>,
) -> Collision {
    let (Some(block), Some(state)) = (read(block_channel), read(state_channel)) else {
        return Collision::Full;
    };
    let orientation = match orientation_channel {
        Some(channel) => match read(channel) {
            Some(orientation) => orientation,
            None => return Collision::Full,
        },
        None => 0,
    };
    collisions.of(block, state, orientation)
}

/// What a brick is to a body without looking at its voxels, given how to ask for the value that every voxel of it has in a channel (`None` when they are not all the
/// same, or it cannot be known): empty when it is all air, solid when it is all one block that fills its cell, and otherwise not known. (Whether a shape is empty, a
/// whole cell or part of one does not depend on how it is turned, so the orientations are not asked about.)
fn hint_of_brick(
    collisions: &BlockCollisions,
    air: u32,
    block_channel: ChannelIndex,
    state_channel: ChannelIndex,
    mut uniform: impl FnMut(ChannelIndex) -> Option<u32>,
) -> BrickHint {
    let Some(block) = uniform(block_channel) else {
        return BrickHint::Unknown;
    };
    if block == air {
        return BrickHint::Empty;
    }
    let Some(state) = uniform(state_channel) else {
        return BrickHint::Unknown;
    };
    match collisions.of(block, state, 0) {
        Collision::Empty => BrickHint::Empty,
        Collision::Full => BrickHint::Solid,
        Collision::Partial(_) => BrickHint::Unknown,
    }
}

/// The surface of the block at a voxel, given how to read the value a channel has there. What cannot be read has no surface of its own.
fn surface_of_voxel(
    collisions: &BlockCollisions,
    block_channel: ChannelIndex,
    state_channel: ChannelIndex,
    mut read: impl FnMut(ChannelIndex) -> Option<u32>,
) -> Surface {
    match (read(block_channel), read(state_channel)) {
        (Some(block), Some(state)) => collisions.surface_of(block, state),
        _ => Surface::ORDINARY,
    }
}

/// The surface every voxel of a brick has, if it is known without asking about each: ordinary when the brick holds no block that has one of its own, that of the one block
/// in the one state when it is all that, and otherwise not known.
fn surface_of_a_brick(
    collisions: &BlockCollisions,
    block_channel: ChannelIndex,
    state_channel: ChannelIndex,
    brick: &Brick,
) -> Option<Surface> {
    if !brick
        .channel(block_channel)
        .may_hold(|block| collisions.has_a_surface(block))
    {
        return Some(Surface::ORDINARY);
    }
    let block = brick.channel(block_channel).uniform_value()?;
    let state = brick.channel(state_channel).uniform_value()?;
    Some(collisions.surface_of(block, state))
}

/// One level of the server's world, as terrain for a body to move through. Terrain that cannot be read is a wall, not a void.
#[derive(Debug)]
pub struct WorldTerrain<'a> {
    pub world: &'a mut ServerWorld,
    pub level: LevelIndex,
    pub block_channel: ChannelIndex,
    pub state_channel: ChannelIndex,
    /// Where the game keeps the orientations of its blocks, if it has them.
    pub orientation_channel: Option<ChannelIndex>,
    pub air: u32,
    pub collisions: &'a BlockCollisions,
    /// (Empty to begin with.)
    pub last: LastBrick,
}

impl CollisionSource for WorldTerrain<'_> {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        let (coordinate, local) = voxel.split();
        let (world, level) = (&mut *self.world, self.level);
        let brick = self
            .last
            .get(coordinate, || world.terrain_brick(level, coordinate).ok());
        collision_of_voxel(
            self.collisions,
            self.block_channel,
            self.state_channel,
            self.orientation_channel,
            |channel| brick.map(|brick| brick.get(channel, local)),
        )
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        let Ok(mut terrain) = self.world.grid(GridId::root(self.level)) else {
            return BrickHint::Unknown;
        };
        hint_of_brick(
            self.collisions,
            self.air,
            self.block_channel,
            self.state_channel,
            |channel| terrain.uniform_value(channel, brick).ok().flatten(),
        )
    }

    fn has_surfaces(&self) -> bool {
        self.collisions.has_surfaces()
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        let (coordinate, local) = voxel.split();
        let (world, level) = (&mut *self.world, self.level);
        let brick = self
            .last
            .get(coordinate, || world.terrain_brick(level, coordinate).ok());
        surface_of_voxel(
            self.collisions,
            self.block_channel,
            self.state_channel,
            |channel| brick.map(|brick| brick.get(channel, local)),
        )
    }

    fn surface_of_brick(&mut self, brick: BrickCoordinate) -> Option<Surface> {
        let (world, level) = (&mut *self.world, self.level);
        let contents = self
            .last
            .get(brick, || world.terrain_brick(level, brick).ok())?;
        surface_of_a_brick(
            self.collisions,
            self.block_channel,
            self.state_channel,
            contents,
        )
    }
}

/// The blocks of a ship that has terrain (a planet), in the ship's own coordinates: the stored brick if there is one, else the brick its generator makes. Terrain that
/// cannot be read is a wall. It needs only a shared borrow of the world, so a body can meet it alongside the other ships.
#[derive(Debug)]
pub struct GeneratedHull<'a> {
    pub world: &'a ServerWorld,
    pub grid: GridId,
    pub block_channel: ChannelIndex,
    pub state_channel: ChannelIndex,
    pub orientation_channel: Option<ChannelIndex>,
    pub air: u32,
    pub collisions: &'a BlockCollisions,
    /// (Empty to begin with.)
    pub last: LastBrick,
}

impl CollisionSource for GeneratedHull<'_> {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        let (coordinate, local) = voxel.split();
        let (world, grid) = (self.world, self.grid);
        let brick = self
            .last
            .get(coordinate, || world.moving_brick(grid, coordinate).ok());
        collision_of_voxel(
            self.collisions,
            self.block_channel,
            self.state_channel,
            self.orientation_channel,
            |channel| brick.map(|brick| brick.get(channel, local)),
        )
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        hint_of_brick(
            self.collisions,
            self.air,
            self.block_channel,
            self.state_channel,
            |channel| {
                self.world
                    .moving_uniform_value(self.grid, channel, brick)
                    .ok()
                    .flatten()
            },
        )
    }

    fn has_surfaces(&self) -> bool {
        self.collisions.has_surfaces()
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        let (coordinate, local) = voxel.split();
        let (world, grid) = (self.world, self.grid);
        let brick = self
            .last
            .get(coordinate, || world.moving_brick(grid, coordinate).ok());
        surface_of_voxel(
            self.collisions,
            self.block_channel,
            self.state_channel,
            |channel| brick.map(|brick| brick.get(channel, local)),
        )
    }

    fn surface_of_brick(&mut self, brick: BrickCoordinate) -> Option<Surface> {
        let (world, grid) = (self.world, self.grid);
        let contents = self
            .last
            .get(brick, || world.moving_brick(grid, brick).ok())?;
        surface_of_a_brick(
            self.collisions,
            self.block_channel,
            self.state_channel,
            contents,
        )
    }
}

/// What a body meets of a ship: the blocks stored in its voxels, or for a ship with terrain the blocks its generator makes as well.
#[derive(Debug)]
pub enum ShipSource<'a> {
    Stored(ShipHull<'a>),
    Generated(GeneratedHull<'a>),
}

impl CollisionSource for ShipSource<'_> {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        match self {
            Self::Stored(hull) => hull.collision_at(voxel),
            Self::Generated(hull) => hull.collision_at(voxel),
        }
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        match self {
            Self::Stored(hull) => hull.brick_hint(brick),
            Self::Generated(hull) => hull.brick_hint(brick),
        }
    }

    fn voxels_that_may_collide(&mut self, brick: BrickCoordinate) -> Option<Vec<VoxelCoordinate>> {
        match self {
            Self::Stored(hull) => hull.voxels_that_may_collide(brick),
            Self::Generated(hull) => hull.voxels_that_may_collide(brick),
        }
    }

    fn has_surfaces(&self) -> bool {
        match self {
            Self::Stored(hull) => hull.has_surfaces(),
            Self::Generated(hull) => hull.has_surfaces(),
        }
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        match self {
            Self::Stored(hull) => hull.surface_at(voxel),
            Self::Generated(hull) => hull.surface_at(voxel),
        }
    }

    fn surface_of_brick(&mut self, brick: BrickCoordinate) -> Option<Surface> {
        match self {
            Self::Stored(hull) => hull.surface_of_brick(brick),
            Self::Generated(hull) => hull.surface_of_brick(brick),
        }
    }
}

/// Whether a place in a source's own coordinates, in voxels, is inside a block that something can stand on or bump into: the whole of a cube, or one of the
/// boxes of a block that fills only part of its cell. A place exactly on the top face of a box is not inside it.
pub trait SolidAt: CollisionSource {
    fn solid_at(&mut self, place: [f64; 3]) -> bool {
        let cell = place.map(f64::floor);
        let Ok(voxel) = VoxelCoordinate::try_new(cell[0] as i128, cell[1] as i128, cell[2] as i128)
        else {
            return false;
        };
        let inside = [0, 1, 2].map(|axis| place[axis] - cell[axis]);
        match self.collision_at(voxel) {
            Collision::Empty => false,
            Collision::Full => true,
            Collision::Partial(boxes) => boxes.iter().any(|part| {
                (0..3).all(|axis| {
                    inside[axis] >= f64::from(part.min[axis]) / 8.0
                        && inside[axis] < f64::from(part.max[axis]) / 8.0
                })
            }),
        }
    }
}

impl<T: CollisionSource + ?Sized> SolidAt for T {}

/// The voxels of a ship, in the ship's own coordinates: where nothing was put there is nothing.
#[derive(Debug)]
pub struct ShipHull<'a> {
    pub voxels: &'a Grid,
    pub block_channel: ChannelIndex,
    pub state_channel: ChannelIndex,
    pub orientation_channel: Option<ChannelIndex>,
    pub collisions: &'a BlockCollisions,
}

impl CollisionSource for ShipHull<'_> {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        let block = self.voxels.get(self.block_channel, voxel);
        let state = self.voxels.get(self.state_channel, voxel);
        let orientation = self
            .orientation_channel
            .map_or(0, |channel| self.voxels.get(channel, voxel));
        self.collisions.of(block, state, orientation)
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        if self.voxels.brick(brick).is_none() {
            BrickHint::Empty
        } else {
            BrickHint::Unknown
        }
    }

    /// The voxels of the brick whose block is something to a body in some state, found from the palette of the block channel (a ship's brick is a few blocks in a space of
    /// 32,768 places, and asking a grid for the block, the state and the orientation at each took 2 milliseconds).
    fn voxels_that_may_collide(&mut self, brick: BrickCoordinate) -> Option<Vec<VoxelCoordinate>> {
        let contents = self.voxels.brick(brick)?;
        let collisions = self.collisions;
        Some(
            contents
                .channel(self.block_channel)
                .indices_where(|block| !collisions.is_always_empty(block))
                .into_iter()
                .map(|local| brick.voxel_at(local))
                .collect(),
        )
    }

    fn has_surfaces(&self) -> bool {
        self.collisions.has_surfaces()
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        let voxels = self.voxels;
        surface_of_voxel(
            self.collisions,
            self.block_channel,
            self.state_channel,
            |channel| Some(voxels.get(channel, voxel)),
        )
    }

    fn surface_of_brick(&mut self, brick: BrickCoordinate) -> Option<Surface> {
        surface_of_a_brick(
            self.collisions,
            self.block_channel,
            self.state_channel,
            self.voxels.brick(brick)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use block_models::{BlockDefinition, Shape};
    use voxel_grid::{ChannelDefinition, GridLayout};
    use voxel_space::FaceDirection;

    use super::*;

    const AIR: u32 = 0;
    const STONE: u32 = 1;
    /// A block that is not air and that nothing touches.
    const MIST: u32 = 2;

    /// A table with air, a stone that has four shapes (whole, the bottom half, the top half, the half on the +x side: no turn but none leaves all of them as
    /// they were) and a mist that has no shape.
    fn collisions() -> BlockCollisions {
        let air = BlockDefinition::air();
        let stone = BlockDefinition::cube([0.5; 3]).with_shapes(vec![
            Shape::full(),
            Shape::half(FaceDirection::NegativeY),
            Shape::half(FaceDirection::PositiveY),
            Shape::half(FaceDirection::PositiveX),
        ]);
        let mist = BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::empty()]);
        BlockCollisions::new(
            BlockTable::from_definitions(&[Some(&air), Some(&stone), Some(&mist)]),
            None,
        )
    }

    /// The channels of a source: the block, the state and the orientation.
    fn channels() -> (ChannelIndex, ChannelIndex, ChannelIndex) {
        let layout = GridLayout::new(vec![
            ChannelDefinition::number("test:block".parse().unwrap(), AIR),
            ChannelDefinition::number("test:state".parse().unwrap(), 0),
            ChannelDefinition::number("test:orientation".parse().unwrap(), 0),
        ])
        .unwrap();
        let mut indices = layout.channel_indices();
        (
            indices.next().unwrap(),
            indices.next().unwrap(),
            indices.next().unwrap(),
        )
    }

    /// Answers from these values, and notes which channels were asked about.
    fn answering<'a>(
        values: &'a [(ChannelIndex, u32)],
        asked: &'a RefCell<Vec<ChannelIndex>>,
    ) -> impl FnMut(ChannelIndex) -> Option<u32> + 'a {
        move |channel| {
            asked.borrow_mut().push(channel);
            values
                .iter()
                .find(|(known, _)| *known == channel)
                .map(|(_, value)| *value)
        }
    }

    /// A grid with a whole stone at (3, 4, 5), a bottom half at (6, 4, 5) and a top half at (9, 4, 5).
    fn grid() -> (Grid, ChannelIndex, ChannelIndex) {
        let layout = Arc::new(
            GridLayout::new(vec![
                ChannelDefinition::number("test:block".parse().unwrap(), AIR),
                ChannelDefinition::number("test:state".parse().unwrap(), 0),
            ])
            .unwrap(),
        );
        let mut voxels = Grid::new(layout);
        let mut channels = voxels.layout().channel_indices();
        let (block, state) = (channels.next().unwrap(), channels.next().unwrap());
        for (x, shape) in [(3, 0), (6, 1), (9, 2)] {
            let voxel = VoxelCoordinate::new(x, 4, 5);
            voxels.set(block, voxel, STONE);
            voxels.set(state, voxel, shape);
        }
        (voxels, block, state)
    }

    /// A table like that of [`collisions`] in which the stone is the one shape it has (whole), and the mist, which is nothing in that table, is a whole block here.
    fn table_with_a_solid_mist() -> BlockTable {
        let air = BlockDefinition::air();
        let stone = BlockDefinition::cube([0.5; 3])
            .with_shapes(vec![Shape::half(FaceDirection::NegativeY)]);
        let mist = BlockDefinition::cube([0.5; 3]);
        BlockTable::from_definitions(&[Some(&air), Some(&stone), Some(&mist)])
    }

    #[test]
    fn a_block_that_is_nothing_in_every_state_is_always_empty_and_one_that_is_something_in_any_state_is_not()
     {
        let collisions = collisions();
        assert!(collisions.is_always_empty(AIR));
        assert!(collisions.is_always_empty(MIST));
        assert!(!collisions.is_always_empty(STONE));
        // Not in one state of two is not always.
        let air = BlockDefinition::air();
        let flickering =
            BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::empty(), Shape::full()]);
        let ghost =
            BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::empty(), Shape::empty()]);
        let shared = SharedBlockTable::new(BlockTable::from_definitions(&[
            Some(&air),
            Some(&flickering),
            Some(&ghost),
        ]));
        let following = BlockCollisions::following(&shared, None);
        assert!(!following.is_always_empty(1));
        assert!(following.is_always_empty(2));
        // A block the table does not know is a whole cube.
        assert!(!following.is_always_empty(77));
        // And it follows the table when that is replaced: what was worked out is forgotten.
        shared
            .replace(BlockTable::from_definitions(&[
                Some(&air),
                Some(&ghost),
                Some(&flickering),
            ]))
            .unwrap();
        assert!(following.is_always_empty(1));
        assert!(!following.is_always_empty(2));
    }

    /// A brick with some blocks in it at places that the loops of x, y and z do not find in order: whole and part stones, mist, and air.
    fn scattered() -> (Grid, ChannelIndex, ChannelIndex, ChannelIndex) {
        let (block, state, orientation) = channels();
        let layout = Arc::new(
            GridLayout::new(vec![
                ChannelDefinition::number("test:block".parse().unwrap(), AIR),
                ChannelDefinition::number("test:state".parse().unwrap(), 0),
                ChannelDefinition::number("test:orientation".parse().unwrap(), 0),
            ])
            .unwrap(),
        );
        let mut voxels = Grid::new(layout);
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..600 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let at = VoxelCoordinate::new(
                (seed % 32) as i128,
                ((seed >> 8) % 32) as i128,
                ((seed >> 16) % 32) as i128,
            );
            voxels.set(block, at, [STONE, MIST, AIR][((seed >> 24) % 3) as usize]);
            voxels.set(state, at, ((seed >> 32) % 4) as u32);
            voxels.set(orientation, at, ((seed >> 40) % 24) as u32);
        }
        (voxels, block, state, orientation)
    }

    #[test]
    fn the_voxels_a_hull_lists_are_those_that_can_collide_in_the_order_the_bricks_are_made_in_and_all_of_them()
     {
        let collisions = collisions();
        let (voxels, block, state, orientation) = scattered();
        let mut hull = ShipHull {
            voxels: &voxels,
            block_channel: block,
            state_channel: state,
            orientation_channel: Some(orientation),
            collisions: &collisions,
        };
        let brick = BrickCoordinate::ORIGIN;
        assert_eq!(hull.brick_hint(brick), BrickHint::Unknown);
        let listed = hull
            .voxels_that_may_collide(brick)
            .expect("a hull says which voxels may collide");
        let order = |voxel: &VoxelCoordinate| (voxel.z(), voxel.y(), voxel.x());
        assert!(
            listed
                .windows(2)
                .all(|pair| order(&pair[0]) < order(&pair[1])),
            "in order of z, then y, then x, and none twice"
        );
        // Every voxel of the brick that is something to a body is listed: none that is not is the only way to be left out.
        let mut something = 0;
        for z in 0..32 {
            for y in 0..32 {
                for x in 0..32 {
                    let voxel = VoxelCoordinate::new(x, y, z);
                    if hull.collision_at(voxel) != Collision::Empty {
                        something += 1;
                        assert!(
                            listed.contains(&voxel),
                            "{voxel:?} collides and is not listed"
                        );
                    }
                }
            }
        }
        assert!(something > 50, "the brick has things in it: {something}");
        // Mist is not listed (nothing of it is ever anything to a body), so what is listed is the stone and no more.
        assert_eq!(listed.len(), something);
    }

    /// A hull that does not say which of its voxels may collide, so that every one is asked.
    struct Plain<'a, 'b>(&'a mut ShipHull<'b>);

    impl CollisionSource for Plain<'_, '_> {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            self.0.collision_at(voxel)
        }

        fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
            self.0.brick_hint(brick)
        }
    }

    #[test]
    fn a_body_made_from_the_voxels_a_hull_lists_is_the_body_made_from_all_of_them_to_the_bit() {
        use physics::{BodyId, BodyKind, BodySettings, BodyState, BodyWorld};
        use voxel_space::{Orientation, WorldPosition};

        let collisions = collisions();
        let (voxels, block, state, orientation) = scattered();
        let mut hull = ShipHull {
            voxels: &voxels,
            block_channel: block,
            state_channel: state,
            orientation_channel: Some(orientation),
            collisions: &collisions,
        };
        let mut body = |listed: bool| {
            let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
            let at = BodyState {
                position: WorldPosition::from_voxels([0.0, 40.0, 0.0]),
                orientation: Orientation::IDENTITY,
                linear_velocity: [0.0; 3],
                angular_velocity: [0.0; 3],
            };
            world.add_body(BodyId(1), at, BodyKind::Dynamic).unwrap();
            if listed {
                world
                    .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut hull)
                    .unwrap();
            } else {
                world
                    .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut Plain(&mut hull))
                    .unwrap();
            }
            world
        };
        let (mut listed, mut every) = (body(true), body(false));
        assert_eq!(listed.state_hash(), every.state_hash());
        for _ in 0..30 {
            listed.step();
            every.step();
        }
        assert_eq!(listed.state_hash(), every.state_hash());
    }

    #[test]
    fn a_block_with_a_squish_depth_gives_way_as_its_properties_say_and_one_without_does_not() {
        let air = BlockDefinition::air();
        let stone = BlockDefinition::cube([0.5; 3]);
        // Sag and damping without a depth say nothing.
        let firm = BlockDefinition::cube([0.5; 3])
            .with_property(&engine::SQUISH_SAG, 40)
            .with_property(&engine::SQUISH_DAMPING, 90);
        let plain = BlockDefinition::cube([0.5; 3]).with_property(&engine::SQUISH_DEPTH, 250);
        let own = BlockDefinition::cube([0.5; 3])
            .with_property(&engine::SQUISH_DEPTH, 500)
            .with_property(&engine::SQUISH_SAG, 200)
            .with_property(&engine::SQUISH_DAMPING, 80)
            .with_property(&engine::SQUISH_TILT_DAMPING, 50);
        let table = BlockTable::from_definitions(&[Some(&air), Some(&stone), Some(&firm)]);
        let collisions = BlockCollisions::new(table, None);
        assert!(!collisions.has_surfaces());
        assert_eq!(collisions.surface_of(2, 0), Surface::ORDINARY);

        let table =
            BlockTable::from_definitions(&[Some(&air), Some(&stone), Some(&plain), Some(&own)]);
        let collisions = BlockCollisions::new(table, None);
        assert!(collisions.has_surfaces());
        assert_eq!(collisions.surface_of(1, 0), Surface::ORDINARY);
        assert!(!collisions.has_a_surface(1) && collisions.has_a_surface(2));
        // What a block does not say is the property's default.
        assert_eq!(
            collisions.surface_of(2, 0).squish,
            Squish {
                depth: 250,
                sag: 130,
                damping: 500,
                tilt_damping: 0,
                ..Squish::NONE
            }
        );
        assert_eq!(
            collisions.surface_of(3, 0),
            Surface {
                squish: Squish {
                    depth: 500,
                    sag: 200,
                    damping: 80,
                    tilt_damping: 50,
                    ..Squish::NONE
                },
                ..Surface::ORDINARY
            }
        );
    }

    #[test]
    fn collisions_that_follow_a_table_answer_by_the_one_that_replaced_it_and_a_copy_does_not() {
        let air = BlockDefinition::air();
        let stone = BlockDefinition::cube([0.5; 3]);
        let mist = BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::empty()]);
        let shared = SharedBlockTable::new(BlockTable::from_definitions(&[
            Some(&air),
            Some(&stone),
            Some(&mist),
        ]));
        let following = BlockCollisions::following(&shared, None);
        let fixed = BlockCollisions::new(shared.current(), None);
        // (The answers are worked out and kept: the first asking is from the table there is.)
        assert_eq!(following.of(MIST, 0, 0), Collision::Empty);
        assert_eq!(following.of(STONE, 0, 0), Collision::Full);

        shared.replace(table_with_a_solid_mist()).unwrap();
        assert_eq!(
            following.of(MIST, 0, 0),
            Collision::Full,
            "what was kept of the mist is forgotten"
        );
        assert!(matches!(following.of(STONE, 0, 0), Collision::Partial(_)));
        assert_eq!(following.table().color(MIST), shared.current().color(MIST));
        assert!(
            Arc::ptr_eq(&following.table(), &shared.current()),
            "it holds the table that is current"
        );
        // A table that was given as it was is not the one that was replaced.
        assert_eq!(fixed.of(MIST, 0, 0), Collision::Empty);
        assert_eq!(fixed.of(STONE, 0, 0), Collision::Full);
    }

    #[test]
    fn the_last_brick_is_fetched_again_only_when_another_is_read_and_one_that_cannot_be_read_is_not_kept()
     {
        let (block, _, _) = channels();
        let layout = Arc::new(
            GridLayout::new(vec![ChannelDefinition::number(
                "test:block".parse().unwrap(),
                AIR,
            )])
            .unwrap(),
        );
        let filled = |value: u32| {
            let mut brick = Brick::new(&layout);
            brick.channel_mut(block).fill(value);
            Arc::new(brick)
        };
        let (first, second) = (BrickCoordinate::new(0, 0, 0), BrickCoordinate::new(1, 0, 0));
        let mut last = LastBrick::default();
        let mut fetches = 0;
        let mut read = |coordinate, answer: Option<u32>| {
            let voxel = VoxelCoordinate::new(0, 0, 0).split().1;
            last.get(coordinate, || {
                fetches += 1;
                answer.map(filled)
            })
            .map(|brick| brick.get(block, voxel))
        };
        assert_eq!(read(first, Some(STONE)), Some(STONE));
        // The same brick is not asked for again.
        assert_eq!(read(first, Some(MIST)), Some(STONE));
        assert_eq!(read(second, Some(MIST)), Some(MIST));
        // Back to the first, which cannot be read now: a wall, and not what was remembered of the second.
        assert_eq!(read(first, None), None);
        // And it is asked for again, not remembered as unreadable.
        assert_eq!(read(first, Some(AIR)), Some(AIR));
        assert_eq!(fetches, 4);
    }

    #[test]
    fn a_place_is_solid_inside_a_whole_block_and_inside_the_boxes_of_a_part_block_and_nowhere_else()
    {
        let collisions = collisions();
        let (voxels, block_channel, state_channel) = grid();
        let mut hull = ShipHull {
            voxels: &voxels,
            block_channel,
            state_channel,
            orientation_channel: None,
            collisions: &collisions,
        };
        // A whole block: all of it, its low faces, and not past the high ones.
        assert!(hull.solid_at([3.5, 4.5, 5.5]));
        assert!(hull.solid_at([3.0, 4.0, 5.0]));
        assert!(!hull.solid_at([4.0, 4.5, 5.5]));
        assert!(!hull.solid_at([3.5, 5.0, 5.5]));
        // The lowest corner of a box is in it: the boxes include their low faces.
        assert!(hull.solid_at([6.0, 4.0, 5.0]));
        // The bottom half: the lower half of the cell, and the top face of the box is not in it.
        assert!(hull.solid_at([6.5, 4.25, 5.5]));
        assert!(!hull.solid_at([6.5, 4.5, 5.5]));
        assert!(!hull.solid_at([6.5, 4.75, 5.5]));
        // The top half: the upper half.
        assert!(hull.solid_at([9.5, 4.75, 5.5]));
        assert!(hull.solid_at([9.5, 4.5, 5.5]));
        assert!(!hull.solid_at([9.5, 4.25, 5.5]));
        // Air, and places a long way from the ship, and negative ones.
        assert!(!hull.solid_at([0.5, 0.5, 0.5]));
        assert!(!hull.solid_at([-100.5, -3.5, 1.0e6]));
        // Sources made at once with one table share what it worked out.
        let mut other = ShipHull {
            voxels: &voxels,
            block_channel,
            state_channel,
            orientation_channel: None,
            collisions: &collisions,
        };
        assert!(other.solid_at([3.5, 4.5, 5.5]) && hull.solid_at([3.5, 4.5, 5.5]));
    }

    #[test]
    fn a_voxel_is_the_block_in_the_state_and_orientation_that_the_channels_hold_and_a_wall_where_one_cannot_be_read()
     {
        let collisions = collisions();
        let (block, state, orientation) = channels();
        let asked = RefCell::new(Vec::new());
        let collision = |values: &[(ChannelIndex, u32)], with_orientation: bool| {
            asked.borrow_mut().clear();
            collision_of_voxel(
                &collisions,
                block,
                state,
                with_orientation.then_some(orientation),
                answering(values, &asked),
            )
        };

        assert_eq!(
            collision(&[(block, STONE), (state, 0)], false),
            Collision::Full
        );
        assert_eq!(
            collision(&[(block, AIR), (state, 0)], false),
            Collision::Empty
        );
        assert_eq!(
            collision(&[(block, MIST), (state, 0)], false),
            Collision::Empty
        );
        // Without a channel for orientations none is asked about, and a block is as it is made.
        assert_eq!(*asked.borrow(), [block, state]);
        for shape in 0..4 {
            assert_eq!(
                collision(&[(block, STONE), (state, shape)], false),
                collisions.of(STONE, shape, 0),
                "{shape}"
            );
        }

        // A value that cannot be read is a wall, whichever it is (and air in the other channels is no reason to think otherwise).
        assert_eq!(collision(&[(state, 0)], false), Collision::Full);
        assert_eq!(collision(&[(block, AIR)], false), Collision::Full);
        assert_eq!(
            collision(&[(block, AIR), (state, 0)], true),
            Collision::Full
        );

        // The orientation is the one the channel holds: no turn but none leaves all the shapes of the stone as they were.
        for turn in 1..24 {
            let mut changed = 0;
            for shape in 0..4 {
                let values = [(block, STONE), (state, shape), (orientation, turn)];
                assert_eq!(
                    collision(&values, true),
                    collisions.of(STONE, shape, turn),
                    "shape {shape} turned {turn}"
                );
                changed += usize::from(collision(&values, true) != collisions.of(STONE, shape, 0));
            }
            assert!(changed > 0, "turn {turn} changes some shape");
            assert_eq!(*asked.borrow(), [block, state, orientation]);
        }
    }

    #[test]
    fn a_brick_is_known_to_be_empty_or_solid_when_all_of_it_is_one_block_that_says_so_and_unknown_otherwise()
     {
        let collisions = collisions();
        let (block, state, orientation) = channels();
        let asked = RefCell::new(Vec::new());
        let hint = |values: &[(ChannelIndex, u32)]| {
            asked.borrow_mut().clear();
            hint_of_brick(&collisions, AIR, block, state, answering(values, &asked))
        };

        // All air is empty, and nothing else is asked once that is known.
        assert_eq!(hint(&[(block, AIR)]), BrickHint::Empty);
        assert_eq!(*asked.borrow(), [block]);
        // All whole stone is solid; all of a block that is part of a cell is not known (however it is turned: the orientations are not asked about); all of a block
        // with no shape is empty.
        assert_eq!(hint(&[(block, STONE), (state, 0)]), BrickHint::Solid);
        assert_eq!(*asked.borrow(), [block, state]);
        for shape in 1..4 {
            assert_eq!(
                hint(&[(block, STONE), (state, shape), (orientation, 5)]),
                BrickHint::Unknown,
                "{shape}"
            );
        }
        assert_eq!(
            hint(&[(block, STONE), (state, 0), (orientation, 5)]),
            BrickHint::Solid
        );
        assert_eq!(hint(&[(block, MIST), (state, 0)]), BrickHint::Empty);
        // A brick whose voxels are not all the same block or not all in the same state is not known, whatever else is.
        assert_eq!(hint(&[(state, 0)]), BrickHint::Unknown);
        assert_eq!(hint(&[(block, STONE)]), BrickHint::Unknown);
        assert_eq!(hint(&[(block, MIST)]), BrickHint::Unknown);
    }
}
