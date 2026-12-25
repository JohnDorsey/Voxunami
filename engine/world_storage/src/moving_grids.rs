use std::collections::{BTreeMap, BTreeSet};

use terrain::GeneratorId;
use voxel_grid::Grid;
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LatticeTransform, LevelIndex, WorldPosition,
};

use crate::container::Section;
use crate::hull::HullBox;
#[cfg(any(test, feature = "test-support"))]
use crate::rail::Centre;
use crate::rail::Rail;
use crate::ship_files::ShipFileName;

/// What happens to a ship when its pilot logs out (a ship's own wish; a server setting can override it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PilotLogout {
    /// It stays where it is, in the world, as any ship does.
    #[default]
    Stay,
    /// It is saved and put away with the pilot, and comes back, where it was, when they do.
    Vanish,
}

/// What makes the bricks of a ship that nobody has stored: a planet is a ship with terrain. The bricks of the ship inside `extent` are those the generator makes
/// unless the ship's voxels have the brick (an edit, which wins); outside it there is nothing but what is stored. The clients make the same bricks from the same
/// generator, so they are not sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridTerrain {
    /// The version of the terrain generator that makes the bricks, a number of the world's table of generators like a level's (a file names it).
    pub generator: GeneratorId,
    /// The bricks it makes, in the ship's own coordinates.
    pub extent: BrickBox,
    /// What the ship weighs in kilograms, declared: a ship whose bricks are not stored has no blocks to add up. The centre of mass is the ship's field of that name.
    pub mass: f64,
    /// How far from the middle of the planet its air reaches, in voxels, or nothing (0) for a planet with none. **In the air a ship is on no rail**, and above it one may
    /// be, however low (`docs/specs/time-warp-spec.md`). A planet with no air has the ground's reach and a margin in its place.
    pub atmosphere_radius: f64,
}

/// A grid of voxels that is not the terrain of a level: a ship. Its voxels are in its own coordinates, and its pose says where
/// those coordinates are in its level.
#[derive(Clone, Debug, PartialEq)]
pub struct MovingGrid {
    /// The level this grid is in.
    pub level: LevelIndex,
    pub pose: GridPose,
    /// How fast the origin of the ship moves, in voxels a second, and how fast it turns (an axis scaled by radians a second). Bodies
    /// write them as they move the ship; a ship made anew has none.
    pub linear_velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
    /// How much the ship weighs in kilograms and where its centre of mass is in its own coordinates, as the bodies work it out from its blocks
    /// (zero where nothing has). A ship of enough mass pulls things toward its centre of mass (see `voxel_space::gravity_at`).
    pub mass: f64,
    pub centre_of_mass: [f64; 3],
    /// The box that the blocks of the ship fill, in its own coordinates, as the bodies work it out where they weigh it (`None` where nothing has: a ship that has not been
    /// weighed yet, one with no blocks, a planet, whose blocks are mostly not stored). It is not saved: it is worked out again when the ship is next weighed.
    pub hull: Option<HullBox>,
    /// A held ship does not move: gravity, forces and collisions leave it where it is, and everything else collides with it.
    pub held: bool,
    /// A frozen ship is held, and its rules wait, because no player is near it (see `server::ShipSettings`). It is not saved: a ship that
    /// comes out of its file is awake.
    pub frozen: bool,
    /// What its pilot's logout does to it.
    pub on_pilot_logout: PilotLogout,
    /// The voxels that are stored: all of them for a ship someone built, the edits for a ship with terrain. An absent brick is every channel at its default, or
    /// what the terrain generates there.
    pub voxels: Grid,
    /// What generates the bricks nobody has stored, for a planet; `None` for a ship someone built (nothing generates it).
    pub terrain: Option<GridTerrain>,
    /// How the ship moves if it is on rails: its place and turn are a function of the time of the world, put there at the start of each tick (see
    /// `crate::rail`); `None` for a ship that is moved by forces or by hand.
    pub rail: Option<Rail>,
    /// Sections of plugins that the ship's file had and nobody here reads, kept as they were so that a ship saved again loses nothing.
    pub sections: Vec<Section>,
}

impl MovingGrid {
    /// Where the centre of mass of the ship is in the world; `None` where the world cannot hold it.
    pub fn middle(&self) -> Option<WorldPosition> {
        self.pose.local_to_world(WorldPosition::new(
            BrickCoordinate::ORIGIN,
            self.centre_of_mass,
        ))
    }

    /// The box of the bricks that have anything in them or that its terrain makes, in the ship's own coordinates ([`MovingGrid::brick_extent`] as a box). `None` for a
    /// ship with no bricks.
    pub fn own_brick_box(&self) -> Option<BrickBox> {
        let (low, high) = self.brick_extent()?;
        BrickBox::new(low, high)
    }

    /// The lowest and the highest brick that has anything in it or that its terrain makes, along each axis, in the ship's own coordinates. `None` for a ship with
    /// no bricks.
    pub fn brick_extent(&self) -> Option<(BrickCoordinate, BrickCoordinate)> {
        let mut bounds: Option<(BrickCoordinate, BrickCoordinate)> = self
            .terrain
            .map(|terrain| (terrain.extent.min(), terrain.extent.max()));
        for (brick, _) in self.voxels.bricks() {
            bounds = Some(match bounds {
                None => (brick, brick),
                Some((low, high)) => (
                    BrickCoordinate::new(
                        low.x().min(brick.x()),
                        low.y().min(brick.y()),
                        low.z().min(brick.z()),
                    ),
                    BrickCoordinate::new(
                        high.x().max(brick.x()),
                        high.y().max(brick.y()),
                        high.z().max(brick.z()),
                    ),
                ),
            });
        }
        bounds
    }

    /// How fast a place in the world moves because the ship carries it, in voxels a second in the world's axes: the speed of the ship's centre
    /// of mass, and what its turning adds, which is the turn (an axis scaled by radians a second) crossed with the vector from the
    /// centre of mass to the place. It is the speed on record: a ship that is held has none until whoever moves it says how fast.
    pub fn velocity_at(&self, place: WorldPosition) -> [f64; 3] {
        let centre = WorldPosition::new(BrickCoordinate::ORIGIN, self.centre_of_mass);
        let Some(centre) = self.pose.local_to_world(centre) else {
            return self.linear_velocity;
        };
        let arm = place.relative_to(centre).map(f64::from);
        let turn = self.angular_velocity.map(f64::from);
        let carried = [
            turn[1] * arm[2] - turn[2] * arm[1],
            turn[2] * arm[0] - turn[0] * arm[2],
            turn[0] * arm[1] - turn[1] * arm[0],
        ];
        [0, 1, 2].map(|axis| self.linear_velocity[axis] + carried[axis])
    }

    /// The bricks of the level (its root grid's, in the level's coordinates) that the ship's bricks are in or touch, as a box: the box
    /// around the turned box of its bricks. `None` for a ship with no bricks, or one whose bricks are outside the supported range in
    /// the world. It is a bound, not a fit: a ship turned half way across the diagonal is covered by a box larger than it.
    pub fn world_brick_bounds(&self) -> Option<BrickBox> {
        let (low, high) = self.brick_extent()?;
        // The corners of the box of voxels, in the ship's own coordinates: from the first voxel of the lowest brick to the voxel
        // after the last of the highest.
        let mut corners = Vec::with_capacity(8);
        for x in [low.x(), high.x() + 1] {
            for y in [low.y(), high.y() + 1] {
                for z in [low.z(), high.z() + 1] {
                    let corner = BrickCoordinate::try_new(x, y, z).ok()?;
                    corners.push(
                        self.pose
                            .local_to_world(WorldPosition::new(corner, [0.0; 3]))?,
                    );
                }
            }
        }
        // The bricks the box touches run from the brick of its lowest corner to the brick of its highest, where a highest corner exactly
        // on the boundary between two bricks touches only the one below.
        let mut min = corners[0].brick();
        let mut max = min;
        for corner in &corners {
            let brick = corner.brick();
            let offset = corner.offset();
            let upper = |value: i128, offset: f64| if offset != 0.0 { value } else { value - 1 };
            min = BrickCoordinate::new(
                min.x().min(brick.x()),
                min.y().min(brick.y()),
                min.z().min(brick.z()),
            );
            max = BrickCoordinate::new(
                max.x().max(upper(brick.x(), offset[0])),
                max.y().max(upper(brick.y(), offset[1])),
                max.z().max(upper(brick.z(), offset[2])),
            );
        }
        BrickBox::new(min, max)
    }
}

/// A ship that is not in memory: its voxels are in a file, and this is what the world knows of it without reading the file, which is enough
/// to say where it is in the world, how near a player is to it, and where what was aboard it is.
#[derive(Clone, Debug, PartialEq)]
pub struct ParkedGrid {
    pub level: LevelIndex,
    /// Where it was when it was put away.
    pub pose: GridPose,
    /// The bricks of the level it touched then (`None` for a ship with no bricks).
    pub bounds: Option<BrickBox>,
    /// The box of the bricks it has, in its own coordinates (`None` for a ship with no bricks, and for one put away by a program from before this was kept): what a client
    /// is told a far ship has, which is told without reading its file ([`MovingGrid::own_brick_box`]).
    pub extent: Option<BrickBox>,
    /// Its file, and the checksum the file had when it was written.
    pub file: ShipFileName,
    pub checksum: u32,
    /// It went away with its pilot and comes back with whoever is aboard it, not when a player comes near.
    pub waits_for_those_aboard: bool,
    /// It has terrain: it is a planet, which a client draws from as far as there is anything to see of it, so it is not put in a file for good and is brought back
    /// whatever the distance.
    pub has_terrain: bool,
    /// It was on a rail when it was put away. Its place is a function of the world's clock (`crate::rail`), so `pose` is where it was and not where it is, and nothing can
    /// say how near a player is to it without its rail: it is brought back whatever the distance, as a planet is, and a ship on a rail is not put away by distance.
    pub on_a_rail: bool,
}

/// Where the centre of mass of a group of ships is, how fast it goes, and what the group weighs (see [`GridStore::group_centre`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupCentre {
    pub position: WorldPosition,
    pub velocity: [f64; 3],
    /// In kilograms; nothing if no ship of the group has been weighed.
    pub mass: f64,
}

/// The grids that are not the root grids of levels, and the ids they had before they were split or merged.
///
/// Ids come from a counter that only goes up, starting at [`GridId::FIRST_ALLOCATED`], so an id is never given twice in a world and a
/// recording and a reload agree about which grid it names. A grid that is split or merged has its id retired: it leaves a tombstone naming
/// the grids that took its place and the transform from its voxels to theirs, so a saved reference to it still resolves
/// ([`GridStore::resolve`]).
#[derive(Clone, Debug, PartialEq)]
pub struct GridStore {
    next: u64,
    /// The number the next file of a ship will have (see [`ShipFileName`]).
    next_serial: u64,
    grids: BTreeMap<GridId, MovingGrid>,
    /// The ships that are in files and not in memory.
    parked: BTreeMap<GridId, ParkedGrid>,
    tombstones: BTreeMap<GridId, Vec<(GridId, LatticeTransform)>>,
    /// The pairs of ships that are coupled by their joint ends, the lower identifier first: both of a pair are ships of the store, in memory or in files.
    coupled: BTreeSet<(GridId, GridId)>,
    /// The pairs of `coupled` that were made rigid at the turn they had (`/joint immobilize`), the lower identifier first: a subset of the coupled pairs, let go of with them.
    immobilized: BTreeSet<(GridId, GridId)>,
    /// The same, by ship: the ships each one is coupled to (so that a group is found by walking it, and a ship that is alone is found to be so at once).
    partners: BTreeMap<GridId, BTreeSet<GridId>>,
}

impl Default for GridStore {
    fn default() -> Self {
        Self::new()
    }
}

impl GridStore {
    pub fn new() -> Self {
        Self {
            next: GridId::FIRST_ALLOCATED,
            next_serial: 0,
            grids: BTreeMap::new(),
            parked: BTreeMap::new(),
            tombstones: BTreeMap::new(),
            coupled: BTreeSet::new(),
            immobilized: BTreeSet::new(),
            partners: BTreeMap::new(),
        }
    }

    /// The store a saved world had: no ship in memory, these in files, this counter and these retired ids. The caller has checked that the
    /// ids are below the counter, that no id is both a ship and retired, and that the coupled pairs name ships that are in `parked`, the lower id first.
    pub(crate) fn from_saved(
        next: u64,
        next_serial: u64,
        parked: Vec<(GridId, ParkedGrid)>,
        tombstones: Vec<(GridId, Vec<(GridId, LatticeTransform)>)>,
        coupled: Vec<(GridId, GridId)>,
        immobilized: Vec<(GridId, GridId)>,
    ) -> Self {
        let mut partners: BTreeMap<GridId, BTreeSet<GridId>> = BTreeMap::new();
        for &(first, second) in &coupled {
            partners.entry(first).or_default().insert(second);
            partners.entry(second).or_default().insert(first);
        }
        Self {
            next: next.max(GridId::FIRST_ALLOCATED),
            next_serial,
            grids: BTreeMap::new(),
            parked: parked.into_iter().collect(),
            tombstones: tombstones.into_iter().collect(),
            coupled: coupled.into_iter().collect(),
            immobilized: immobilized.into_iter().collect(),
            partners,
        }
    }

    /// The pairs of ships that are coupled by their joint ends, the lower identifier first, in order. The bodies keep this true to their joints; it is saved with the
    /// world, so that a group that was coupled is kept together by whoever keeps ships by how near the players are, and its joint is made again, after a restart.
    pub fn coupled(&self) -> &BTreeSet<(GridId, GridId)> {
        &self.coupled
    }

    /// The coupled pairs that were made rigid at the turn they had, the lower identifier first, in order. Saved with the pairs, so that a mechanism that was made stiff is still
    /// stiff when it is brought back from files or the world is loaded; a pair that is let go of is not in it.
    pub fn immobilized(&self) -> &BTreeSet<(GridId, GridId)> {
        &self.immobilized
    }

    /// Records that a coupled pair is rigid, or is not (in either order). Nothing is recorded of a pair that is not coupled. Whether it changed.
    pub fn set_immobilized(&mut self, first: GridId, second: GridId, immobilized: bool) -> bool {
        let pair = (first.min(second), first.max(second));
        if immobilized == self.immobilized.contains(&pair)
            || (immobilized && !self.coupled.contains(&pair))
        {
            return false;
        }
        if immobilized {
            self.immobilized.insert(pair);
        } else {
            self.immobilized.remove(&pair);
        }
        true
    }

    /// Records that two ships are coupled, or that they are not (in either order). Nothing is recorded of a ship the store does not know, or of a ship with itself.
    ///
    /// **A change in who is in a group takes the coasting rails from the ships of the groups it touches** (see [`GridStore::group_of`], [`Rail::is_coasting`]): the rail of a group
    /// is the orbit of the centre of mass of the ships it had when the rail was made, and with another set of ships it is the orbit of nothing. (A pair that was there, or one
    /// that joins ships that were one group already, changes no one's group.) Whether the pairs changed.
    pub fn set_coupled(&mut self, first: GridId, second: GridId, coupled: bool) -> bool {
        let pair = (first.min(second), first.max(second));
        if coupled == self.coupled.contains(&pair) {
            return false;
        }
        if coupled && (first == second || !self.knows(first) || !self.knows(second)) {
            return false;
        }
        let before = (self.group_of(first), self.group_of(second));
        if coupled {
            self.coupled.insert(pair);
            self.partners.entry(first).or_default().insert(second);
            self.partners.entry(second).or_default().insert(first);
        } else {
            self.coupled.remove(&pair);
            self.immobilized.remove(&pair);
            self.unlink(first, second);
        }
        let after = (self.group_of(first), self.group_of(second));
        if before != after {
            let touched: BTreeSet<GridId> = before
                .0
                .into_iter()
                .chain(before.1)
                .chain(after.0)
                .chain(after.1)
                .collect();
            self.clear_group_rails(touched);
        }
        true
    }

    /// Whether this ship is coupled to another (so a ship that is alone is found so without building its group).
    pub fn has_partners(&self, id: GridId) -> bool {
        self.partners.contains_key(&id)
    }

    /// The ships that are coupled to this one, directly or through others, with the ship itself, the lowest identifier first (which is the *anchor* of the group: the one that
    /// holds its rail); just the ship if it is coupled to none. Ships in files are in groups as those in memory are.
    pub fn group_of(&self, id: GridId) -> Vec<GridId> {
        let mut found: BTreeSet<GridId> = BTreeSet::from([id]);
        let mut queue = vec![id];
        while let Some(next) = queue.pop() {
            for &partner in self.partners.get(&next).into_iter().flatten() {
                if found.insert(partner) {
                    queue.push(partner);
                }
            }
        }
        found.into_iter().collect()
    }

    /// Where the centre of mass of these ships is and how fast it goes: the centres of mass of the ships and their speeds, weighed by their masses (equally if none has been
    /// weighed). `None` if one of them is not in memory or its place cannot be held. Nothing but the ships' own data is looked at, so it is the same bits on every machine.
    pub fn group_centre(&self, members: &[GridId]) -> Option<GroupCentre> {
        let ships: Vec<&MovingGrid> = members
            .iter()
            .map(|id| self.grids.get(id))
            .collect::<Option<_>>()?;
        let reference = ships.first()?.middle()?;
        let mass: f64 = ships.iter().map(|ship| ship.mass).sum();
        let weighed = mass > 0.0;
        let total = if weighed { mass } else { ships.len() as f64 };
        let (mut apart, mut velocity) = ([0.0f64; 3], [0.0f64; 3]);
        for ship in &ships {
            let weight = if weighed { ship.mass } else { 1.0 };
            let from_the_first = ship.middle()?.relative_to(reference);
            for axis in 0..3 {
                apart[axis] += weight * from_the_first[axis];
                velocity[axis] += weight * ship.linear_velocity[axis];
            }
        }
        Some(GroupCentre {
            position: reference.translated_by_voxels(apart.map(|part| part / total))?,
            velocity: velocity.map(|part| part / total),
            mass: if weighed { mass } else { 0.0 },
        })
    }

    /// Takes the coasting rail from each of these ships that is in memory and has one.
    fn clear_group_rails(&mut self, members: impl IntoIterator<Item = GridId>) {
        for id in members {
            if let Some(ship) = self.grids.get_mut(&id)
                && ship.terrain.is_none()
                && ship.rail.as_ref().is_some_and(Rail::is_coasting)
            {
                ship.rail = None;
            }
        }
    }

    fn unlink(&mut self, first: GridId, second: GridId) {
        for (one, other) in [(first, second), (second, first)] {
            if let Some(partners) = self.partners.get_mut(&one) {
                partners.remove(&other);
                if partners.is_empty() {
                    self.partners.remove(&one);
                }
            }
        }
    }

    /// Forgets every pair that names this ship: it is gone, or something else is in its place and has to be coupled again by its own ends. The ships that were in its group lose
    /// their coasting rails (see [`GridStore::set_coupled`]).
    fn forget_couplings_of(&mut self, id: GridId) {
        let group = self.group_of(id);
        if group.len() < 2 {
            return;
        }
        self.clear_group_rails(group.into_iter().filter(|member| *member != id));
        for partner in self.partners.remove(&id).unwrap_or_default() {
            self.coupled.remove(&(id.min(partner), id.max(partner)));
            self.immobilized.remove(&(id.min(partner), id.max(partner)));
            self.unlink(partner, id);
        }
    }

    /// The id the next ship will get: what a save keeps, so that an id is never given twice.
    pub fn next_id(&self) -> u64 {
        self.next
    }

    /// The number the next file of a ship will have: what a save keeps, so that a file is never given the name of an earlier one.
    pub fn next_serial(&self) -> u64 {
        self.next_serial
    }

    /// The number for a file that is about to be written, which is not given again.
    pub fn take_serial(&mut self) -> u64 {
        let serial = self.next_serial;
        self.next_serial += 1;
        serial
    }

    /// Whether anything about this store is worth saving: a ship, a retired id, or ids given out.
    pub fn is_worth_saving(&self) -> bool {
        self.next != GridId::FIRST_ALLOCATED
            || self.next_serial != 0
            || !self.grids.is_empty()
            || !self.parked.is_empty()
            || !self.tombstones.is_empty()
    }

    /// The retired ids and what took their places, in order of id.
    pub fn tombstones(
        &self,
    ) -> impl ExactSizeIterator<Item = (GridId, &[(GridId, LatticeTransform)])> {
        self.tombstones
            .iter()
            .map(|(id, successors)| (*id, successors.as_slice()))
    }

    /// The ships that are in files, in order of id.
    pub fn parked(&self) -> impl ExactSizeIterator<Item = (GridId, &ParkedGrid)> {
        self.parked.iter().map(|(id, parked)| (*id, parked))
    }

    pub fn get_parked(&self, id: GridId) -> Option<&ParkedGrid> {
        self.parked.get(&id)
    }

    pub fn get_parked_mut(&mut self, id: GridId) -> Option<&mut ParkedGrid> {
        self.parked.get_mut(&id)
    }

    /// Whether this is a ship of the world, in memory or in a file.
    pub fn knows(&self, id: GridId) -> bool {
        self.grids.contains_key(&id) || self.parked.contains_key(&id)
    }

    /// The level a ship is in and where it is there, whether it is in memory or in a file.
    pub fn frame_of(&self, id: GridId) -> Option<(LevelIndex, GridPose)> {
        match (self.grids.get(&id), self.parked.get(&id)) {
            (Some(ship), _) => Some((ship.level, ship.pose)),
            (None, Some(parked)) => Some((parked.level, parked.pose)),
            (None, None) => None,
        }
    }

    /// The box of the bricks a ship has, in its own coordinates, whether it is in memory or in a file (`None` for a ship that has no bricks, one that is not known, and one in a
    /// file whose world file did not say: see [`ParkedGrid::extent`]).
    pub fn own_brick_box_of(&self, id: GridId) -> Option<BrickBox> {
        match (self.grids.get(&id), self.parked.get(&id)) {
            (Some(ship), _) => ship.own_brick_box(),
            (None, Some(parked)) => parked.extent,
            (None, None) => None,
        }
    }

    /// Puts a ship in a file: it leaves memory, and `parked` says where it went. Returns the ship, or `None`, changing nothing, if it is
    /// not in memory.
    pub fn park(&mut self, id: GridId, parked: ParkedGrid) -> Option<MovingGrid> {
        let ship = self.grids.remove(&id)?;
        self.parked.insert(id, parked);
        Some(ship)
    }

    /// Brings a parked ship into memory under its own id. Returns what the world knew of it, or `None`, changing nothing, if no ship of
    /// that id is parked (or one is already in memory).
    pub fn unpark(&mut self, id: GridId, ship: MovingGrid) -> Option<ParkedGrid> {
        if self.grids.contains_key(&id) {
            return None;
        }
        let parked = self.parked.remove(&id)?;
        self.grids.insert(id, ship);
        Some(parked)
    }

    /// Forgets a ship that is in a file (its file is the caller's to remove), leaving no tombstone.
    pub fn remove_parked(&mut self, id: GridId) -> Option<ParkedGrid> {
        let removed = self.parked.remove(&id);
        if removed.is_some() {
            self.forget_couplings_of(id);
        }
        removed
    }

    fn allocate(&mut self) -> GridId {
        let id = GridId::new(self.next);
        self.next += 1;
        id
    }

    /// Adds a grid under a new id.
    pub fn create(&mut self, grid: MovingGrid) -> GridId {
        let id = self.allocate();
        self.grids.insert(id, grid);
        id
    }

    pub fn get(&self, id: GridId) -> Option<&MovingGrid> {
        self.grids.get(&id)
    }

    pub fn get_mut(&mut self, id: GridId) -> Option<&mut MovingGrid> {
        self.grids.get_mut(&id)
    }

    /// The grids, in order of id.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (GridId, &MovingGrid)> {
        self.grids.iter().map(|(id, grid)| (*id, grid))
    }

    pub fn len(&self) -> usize {
        self.grids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.grids.is_empty()
    }

    /// Removes a grid for good (a ship that was destroyed), leaving no tombstone: nothing took its place.
    pub fn remove(&mut self, id: GridId) -> Option<MovingGrid> {
        let removed = self.grids.remove(&id);
        if removed.is_some() {
            self.forget_couplings_of(id);
        }
        removed
    }

    /// Replaces a grid by others, as a split or a merge does: each of `parts` is added under a new id (so none keeps the id of
    /// the grid, and every one is greater than it), the grid is removed, and its id leaves a tombstone naming the parts with the
    /// transform from the old grid's voxels to each. Returns the old grid and the new ids in order, or `None`, changing nothing, if
    /// there is no such grid.
    pub fn retire(
        &mut self,
        id: GridId,
        parts: Vec<(MovingGrid, LatticeTransform)>,
    ) -> Option<(MovingGrid, Vec<GridId>)> {
        let old = self.grids.remove(&id)?;
        self.forget_couplings_of(id);
        let mut successors = Vec::with_capacity(parts.len());
        for (grid, transform) in parts {
            successors.push((self.create(grid), transform));
        }
        let ids = successors.iter().map(|(id, _)| *id).collect();
        self.tombstones.insert(id, successors);
        Some((old, ids))
    }

    /// Replaces several grids by one, as a merge does: `merged` is added under a new id (so it keeps none of theirs, and the id is
    /// greater than all of them), the grids are removed, and each id leaves a tombstone naming the merged grid with the transform from
    /// that grid's voxels to its. Returns the old grids in the order given and the new id, or `None`, changing nothing, if an id is
    /// not a grid or is named twice.
    pub fn merge(
        &mut self,
        grids: &[(GridId, LatticeTransform)],
        merged: MovingGrid,
    ) -> Option<(Vec<MovingGrid>, GridId)> {
        let distinct = grids
            .iter()
            .enumerate()
            .all(|(index, (id, _))| !grids[..index].iter().any(|(earlier, _)| earlier == id));
        if !distinct || !grids.iter().all(|(id, _)| self.grids.contains_key(id)) {
            return None;
        }
        let old = grids
            .iter()
            .map(|(id, _)| self.grids.remove(id).expect("the grid exists"))
            .collect();
        for &(id, _) in grids {
            self.forget_couplings_of(id);
        }
        let merged_id = self.create(merged);
        for &(id, transform) in grids {
            self.tombstones.insert(id, vec![(merged_id, transform)]);
        }
        Some((old, merged_id))
    }

    /// Removes a grid whose blocks were written into another, which keeps its own id: the removed id leaves a tombstone naming `into` with the transform from
    /// its voxels to the other's. Returns the removed grid, or `None`, changing nothing, if either is not a grid or they are one.
    pub fn absorb(
        &mut self,
        id: GridId,
        into: GridId,
        transform: LatticeTransform,
    ) -> Option<MovingGrid> {
        if id == into || !self.grids.contains_key(&into) {
            return None;
        }
        let old = self.grids.remove(&id)?;
        self.forget_couplings_of(id);
        self.tombstones.insert(id, vec![(into, transform)]);
        Some(old)
    }

    /// Gives a ship in memory a new id and changes nothing else about it: the ship moves to the next id, the old id leaves a tombstone naming it with no transform, and the
    /// pairs it was in are the new id's. A planet is not renumbered (its identifier is kept), nor a ship that is in a file, nor one that another ship goes round (a rail names a ship
    /// with a lower number than the body that goes round it, and this ship now has the highest). The coasting rails of its group are taken if the ship was the anchor of the group
    /// (the lowest id, which holds the rail), since another ship is the anchor now. Only for tests that look for what keeps a ship's old id after a restructuring.
    #[cfg(any(test, feature = "test-support"))]
    pub fn renumber(&mut self, id: GridId) -> Result<GridId, RenumberError> {
        let ship = self.grids.get(&id).ok_or(RenumberError::NotInMemory)?;
        if ship.terrain.is_some() {
            return Err(RenumberError::HasTerrain);
        }
        let orbiter = self.grids.iter().find_map(|(other, ship)| {
            let around = ship.rail.as_ref()?.orbit.as_ref()?.around;
            (around == Centre::Grid(id)).then_some(*other)
        });
        if let Some(orbiter) = orbiter {
            return Err(RenumberError::GoneRound(orbiter));
        }
        let group = self.group_of(id);
        let ship = self.grids.remove(&id).expect("the ship is in memory");
        let new = self.allocate();
        self.grids.insert(new, ship);
        self.tombstones
            .insert(id, vec![(new, LatticeTransform::IDENTITY)]);
        for partner in self.partners.remove(&id).unwrap_or_default() {
            self.coupled.remove(&(id.min(partner), id.max(partner)));
            self.coupled.insert((new.min(partner), new.max(partner)));
            if self.immobilized.remove(&(id.min(partner), id.max(partner))) {
                self.immobilized
                    .insert((new.min(partner), new.max(partner)));
            }
            if let Some(partners) = self.partners.get_mut(&partner) {
                partners.remove(&id);
                partners.insert(new);
            }
            self.partners.entry(new).or_default().insert(partner);
        }
        if group.len() > 1 && group[0] == id {
            let regrouped = self.group_of(new);
            self.clear_group_rails(regrouped);
        }
        Ok(new)
    }

    /// The grids that now hold what the grid with this id held, each with the transform from the old id's voxels to its own: the
    /// grid itself (with no transform) if it still exists, the parts it was split into or the grid it was merged into (following
    /// further splits and merges), or nothing if the grid is gone.
    pub fn resolve(&self, id: GridId) -> Vec<(GridId, LatticeTransform)> {
        if self.knows(id) {
            return vec![(id, LatticeTransform::IDENTITY)];
        }
        let Some(successors) = self.tombstones.get(&id) else {
            return Vec::new();
        };
        successors
            .iter()
            .flat_map(|&(successor, first)| {
                self.resolve(successor)
                    .into_iter()
                    .filter_map(move |(grid, next)| Some((grid, first.then(next)?)))
            })
            .collect()
    }
}

/// Why a ship was not renumbered (see [`GridStore::renumber`]).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RenumberError {
    #[error("the ship is not in memory")]
    NotInMemory,
    #[error("a planet keeps its identifier")]
    HasTerrain,
    #[error(
        "{0:?} goes round the ship, and a rail names a ship with a lower number than the body that goes round it"
    )]
    GoneRound(GridId),
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use voxel_grid::{ChannelDefinition, GridLayout};
    use voxel_space::{LatticeRotation, Orientation, VoxelCoordinate};

    use super::*;

    fn grid(marker: u32) -> MovingGrid {
        let layout = Arc::new(
            GridLayout::new(vec![ChannelDefinition::number(
                "test:marker".parse().unwrap(),
                0,
            )])
            .unwrap(),
        );
        let mut voxels = Grid::new(layout);
        let channel = voxels.layout().channel_indices().next().unwrap();
        voxels.set(channel, VoxelCoordinate::new(1, 2, 3), marker);
        MovingGrid {
            hull: None,
            level: LevelIndex::MAIN,
            pose: GridPose::identity(),
            linear_velocity: [0.0; 3],
            angular_velocity: [0.0; 3],
            mass: 0.0,
            centre_of_mass: [0.0; 3],
            held: false,
            frozen: false,
            on_pilot_logout: PilotLogout::Stay,
            voxels,
            terrain: None,
            rail: None,
            sections: Vec::new(),
        }
    }

    #[test]
    fn a_place_on_a_ship_moves_with_the_ship_and_a_turning_ship_carries_places_around_its_centre_of_mass()
     {
        let mut ship = grid(1);
        ship.pose = GridPose::new(
            WorldPosition::new(BrickCoordinate::new(2, 0, 0), [1.0, 2.0, 3.0]),
            // Turned a quarter about the vertical axis: its x is the world's -z.
            Orientation::from_yaw_pitch(std::f64::consts::FRAC_PI_2, 0.0),
        );
        ship.centre_of_mass = [4.0, 1.0, 4.0];
        ship.linear_velocity = [1.0, 2.0, 3.0];
        let there =
            |x: f64, y: f64, z: f64| WorldPosition::new(BrickCoordinate::new(2, 0, 0), [x, y, z]);
        // Not turning: every place moves at the ship's speed.
        assert_eq!(ship.velocity_at(there(7.0, 2.0, 9.0)), [1.0, 2.0, 3.0]);
        // Turning at 2 radians a second about the vertical axis. The centre of mass is the ship's (4, 1, 4) turned: from the origin
        // at (1, 2, 3), 4 along the ship's x is 4 along the world's -z and 4 along its z is 4 along the world's x, so it is at
        // (5, 3, -1) from the brick's corner. A place 3 along the world's +x from it goes round: omega x r = (0, 2, 0) x (3, 0, 0) =
        // (0, 0, -6).
        ship.angular_velocity = [0.0, 2.0, 0.0];
        let centre = there(5.0, 3.0, -1.0);
        // (At the centre of mass itself: the speed of the ship, to the rounding of the place, 2e-15 here. When the speeds were `f32` the rounding of the answer hid that, and the test said "exactly".)
        let at_the_centre = ship.velocity_at(centre);
        assert!(
            (0..3).all(|axis| (at_the_centre[axis] - [1.0, 2.0, 3.0][axis]).abs() < 1e-12),
            "{at_the_centre:?}"
        );
        let moved = ship.velocity_at(there(8.0, 3.0, -1.0));
        assert!(
            (moved[0] - 1.0).abs() < 1e-5
                && (moved[1] - 2.0).abs() < 1e-5
                && (moved[2] - (3.0 - 6.0)).abs() < 1e-5,
            "{moved:?}"
        );
        // A place above it, 2 up, with the turn about the world's x axis (1 radian a second): (1, 0, 0) x (0, 2, 0) = (0, 0, 2).
        ship.angular_velocity = [1.0, 0.0, 0.0];
        let above = ship.velocity_at(there(5.0, 5.0, -1.0));
        assert!(
            (above[0] - 1.0).abs() < 1e-5
                && (above[1] - 2.0).abs() < 1e-5
                && (above[2] - 5.0).abs() < 1e-5,
            "{above:?}"
        );
        // A ship is as fast as is on record, held or not: a held ship that something moves goes at the speed it was told.
        ship.held = true;
        assert_eq!(ship.velocity_at(there(5.0, 5.0, -1.0)), above);
    }

    #[test]
    fn a_ship_turning_about_no_particular_axis_carries_a_place_by_the_cross_product_in_all_three_components()
     {
        // Turning (1, 2, 3) radians a second, 4 along x, 5 up and 6 along z from the centre of mass, which is the origin of an unturned ship:
        // (1, 2, 3) x (4, 5, 6) = (2 * 6 - 3 * 5, 3 * 4 - 1 * 6, 1 * 5 - 2 * 4) = (-3, 6, -3). Every term of every component is not zero.
        let mut ship = grid(1);
        ship.angular_velocity = [1.0, 2.0, 3.0];
        let place = WorldPosition::new(BrickCoordinate::ORIGIN, [4.0, 5.0, 6.0]);
        assert_eq!(ship.velocity_at(place), [-3.0, 6.0, -3.0]);
        // With the ship's own speed added.
        ship.linear_velocity = [10.0, 20.0, 30.0];
        assert_eq!(ship.velocity_at(place), [7.0, 26.0, 27.0]);
    }

    fn shift(x: i128) -> LatticeTransform {
        LatticeTransform {
            offset: [x, 0, 0],
            ..LatticeTransform::IDENTITY
        }
    }

    /// A ship with a brick at each of these places and this pose.
    fn ship_with_bricks(bricks: &[[i128; 3]], pose: GridPose) -> MovingGrid {
        let mut ship = grid(1);
        ship.voxels = Grid::new(Arc::clone(ship.voxels.layout()));
        let channel = ship.voxels.layout().channel_indices().next().unwrap();
        for brick in bricks {
            let voxel = BrickCoordinate::new(brick[0], brick[1], brick[2]).origin();
            ship.voxels.set(channel, voxel, 1);
        }
        ship.pose = pose;
        ship
    }

    fn bounds(ship: &MovingGrid) -> Option<([i128; 3], [i128; 3])> {
        ship.world_brick_bounds().map(|bounds| {
            let (min, max) = (bounds.min(), bounds.max());
            ([min.x(), min.y(), min.z()], [max.x(), max.y(), max.z()])
        })
    }

    #[test]
    fn the_extent_of_a_ship_with_terrain_is_the_terrains_and_whatever_is_stored_beyond_it() {
        let terrain = |low: [i128; 3], high: [i128; 3]| GridTerrain {
            generator: terrain::GeneratorId::from_raw(3),
            extent: BrickBox::new(
                BrickCoordinate::new(low[0], low[1], low[2]),
                BrickCoordinate::new(high[0], high[1], high[2]),
            )
            .unwrap(),
            mass: 1.0e20,
            atmosphere_radius: 0.0,
        };
        let extent = |ship: &MovingGrid| {
            ship.brick_extent()
                .map(|(low, high)| ([low.x(), low.y(), low.z()], [high.x(), high.y(), high.z()]))
        };
        // A planet whose edits are not stored is all its terrain, and its bounds in the world are that.
        let mut planet = ship_with_bricks(&[], GridPose::identity());
        planet.terrain = Some(terrain([-20, -20, -20], [19, 19, 19]));
        assert_eq!(extent(&planet), Some(([-20; 3], [19; 3])));
        assert_eq!(bounds(&planet), Some(([-20; 3], [19; 3])));
        // A brick stored inside it changes nothing; one beyond it (a block built in the sky over the planet) widens it.
        let mut edited = ship_with_bricks(&[[0, 5, 0]], GridPose::identity());
        edited.terrain = planet.terrain;
        assert_eq!(extent(&edited), Some(([-20; 3], [19; 3])));
        let mut built = ship_with_bricks(&[[0, 25, 0]], GridPose::identity());
        built.terrain = planet.terrain;
        assert_eq!(extent(&built), Some(([-20; 3], [19, 25, 19])));
    }

    #[test]
    fn the_bricks_a_ship_touches_in_the_world_are_found_for_a_move_a_turn_and_a_ship_with_none() {
        let at = |x: i128, offset: [f64; 3]| {
            GridPose::new(
                WorldPosition::new(BrickCoordinate::new(x, 0, 0), offset),
                voxel_space::Orientation::IDENTITY,
            )
        };
        let bricks = [[0, 0, 0], [2, 1, 0]];
        assert_eq!(bounds(&ship_with_bricks(&[], at(0, [0.0; 3]))), None);
        // Where the bricks of the ship are is where the bricks of the world are, on the lattice ...
        assert_eq!(
            bounds(&ship_with_bricks(&bricks, at(0, [0.0; 3]))),
            Some(([0, 0, 0], [2, 1, 0]))
        );
        assert_eq!(
            bounds(&ship_with_bricks(&bricks, at(10, [0.0; 3]))),
            Some(([10, 0, 0], [12, 1, 0]))
        );
        // ... and half a brick off it, the ship reaches into one more brick.
        assert_eq!(
            bounds(&ship_with_bricks(&bricks, at(0, [16.0, 0.0, 0.0]))),
            Some(([0, 0, 0], [3, 1, 0]))
        );
        // A quarter turn about the vertical axis takes x onto -z and z onto x: bricks 0 to 1 along x become -2 to -1 along z.
        let quarter = LatticeRotation::all()
            .into_iter()
            .find(|rotation| {
                rotation.apply([1, 0, 0]) == [0, 0, -1] && rotation.apply([0, 1, 0]) == [0, 1, 0]
            })
            .unwrap();
        let turned = GridPose::new(
            WorldPosition::new(BrickCoordinate::new(0, 0, 0), [0.0; 3]),
            quarter.orientation(),
        );
        let (low, high) = bounds(&ship_with_bricks(&[[0, 0, 0], [1, 0, 0]], turned)).unwrap();
        // (The quaternion of a quarter turn is not exact in 32 bits, so a face that should be on a boundary may be a hair over it: the
        // bound may be a brick wider, never narrower.)
        assert!(
            (-1..=0).contains(&low[0]) && (0..=1).contains(&high[0]),
            "{low:?} {high:?}"
        );
        assert!(
            (-1..=0).contains(&low[1]) && (0..=1).contains(&high[1]),
            "{low:?} {high:?}"
        );
        assert!(
            (-3..=-2).contains(&low[2]) && (-1..=0).contains(&high[2]),
            "{low:?} {high:?}"
        );
        // At an angle the box of the world is larger than the ship.
        let slanted = GridPose::new(
            WorldPosition::new(BrickCoordinate::new(0, 0, 0), [0.0; 3]),
            voxel_space::Orientation::from_yaw_pitch(std::f64::consts::FRAC_PI_4, 0.0),
        );
        let (low, high) = bounds(&ship_with_bricks(&[[0, 0, 0]], slanted)).unwrap();
        assert!(low[0] <= 0 && high[0] >= 1 && low[2] <= -1 && high[2] >= 0);
    }

    #[test]
    fn ids_start_after_the_root_grids_and_are_never_given_twice() {
        let mut store = GridStore::new();
        let first = store.create(grid(1));
        let second = store.create(grid(2));
        assert_eq!(first.get(), GridId::FIRST_ALLOCATED);
        assert_eq!(second.get(), GridId::FIRST_ALLOCATED + 1);
        assert_eq!(first.root_level(), None);
        // A removed grid's id is not reused.
        assert!(store.remove(first).is_some());
        assert_eq!(store.create(grid(3)).get(), GridId::FIRST_ALLOCATED + 2);
        assert_eq!(store.len(), 2);
        assert_eq!(
            store.iter().map(|(id, _)| id.get()).collect::<Vec<_>>(),
            [GridId::FIRST_ALLOCATED + 1, GridId::FIRST_ALLOCATED + 2]
        );
    }

    #[test]
    fn a_removed_grid_is_gone_and_resolves_to_nothing() {
        let mut store = GridStore::new();
        let id = store.create(grid(1));
        assert_eq!(store.resolve(id), [(id, LatticeTransform::IDENTITY)]);
        assert_eq!(store.remove(id), Some(grid(1)));
        assert_eq!(store.remove(id), None);
        assert_eq!(store.get(id), None);
        assert_eq!(store.resolve(id), []);
        assert_eq!(store.resolve(GridId::MAIN), []);
    }

    #[test]
    fn splitting_gives_every_part_a_new_id_and_the_old_one_resolves_to_all_of_them() {
        let mut store = GridStore::new();
        let ship = store.create(grid(1));
        let (old, parts) = store
            .retire(
                ship,
                vec![
                    (grid(2), shift(0)),
                    (grid(3), shift(5)),
                    (grid(4), shift(9)),
                ],
            )
            .unwrap();
        assert_eq!(old, grid(1));
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|part| *part > ship));
        assert!(!parts.contains(&ship));
        assert_eq!(store.get(ship), None);
        assert_eq!(
            store.resolve(ship),
            [
                (parts[0], shift(0)),
                (parts[1], shift(5)),
                (parts[2], shift(9))
            ]
        );
        // An id that was never a grid still resolves to nothing, and retiring a missing grid changes nothing.
        assert_eq!(store.retire(ship, vec![(grid(9), shift(0))]), None);
        assert_eq!(store.len(), 3);
    }

    #[test]
    fn a_merge_gives_the_result_a_new_id_and_both_old_ids_resolve_to_it() {
        let mut store = GridStore::new();
        let (left, right) = (store.create(grid(1)), store.create(grid(2)));
        let (old, merged) = store
            .merge(&[(left, shift(0)), (right, shift(7))], grid(3))
            .unwrap();
        assert_eq!(old, [grid(1), grid(2)]);
        assert!(merged > left && merged > right);
        assert_eq!(store.len(), 1);
        assert_eq!(store.resolve(left), [(merged, shift(0))]);
        assert_eq!(store.resolve(right), [(merged, shift(7))]);
        // The merged grid is split later: both old ids now lead to the parts, with the transforms of both steps.
        let (_, parts) = store
            .retire(merged, vec![(grid(5), shift(100)), (grid(6), shift(200))])
            .unwrap();
        assert_eq!(
            store.resolve(left),
            [(parts[0], shift(100)), (parts[1], shift(200))]
        );
        let voxel = VoxelCoordinate::new(1, 2, 3);
        let (found, transform) = store.resolve(right)[1];
        assert_eq!(found, parts[1]);
        assert_eq!(
            transform.apply(voxel),
            Some(VoxelCoordinate::new(208, 2, 3))
        );
    }

    #[test]
    fn a_grid_absorbed_into_another_leaves_a_tombstone_naming_the_other_which_keeps_its_id() {
        let mut store = GridStore::new();
        let (planet, ship) = (store.create(grid(1)), store.create(grid(2)));
        let before = store.clone();
        let missing = GridId::new(GridId::FIRST_ALLOCATED + 50);
        // Into itself, from a grid that is not there, into one that is not there: nothing changes.
        assert_eq!(store.absorb(ship, ship, shift(0)), None);
        assert_eq!(store.absorb(missing, planet, shift(0)), None);
        assert_eq!(store.absorb(ship, missing, shift(0)), None);
        assert_eq!(store, before);
        // The ship is written into the planet, which is the lower id: the planet is still there, and the ship's id leads to it.
        assert_eq!(store.absorb(ship, planet, shift(7)), Some(grid(2)));
        assert_eq!(store.len(), 1);
        assert_eq!(store.get(planet), Some(&grid(1)));
        assert_eq!(store.resolve(ship), [(planet, shift(7))]);
        assert_eq!(
            store.resolve(planet),
            [(planet, LatticeTransform::IDENTITY)]
        );
        // It cannot be absorbed twice.
        assert_eq!(store.absorb(ship, planet, shift(0)), None);
    }

    #[test]
    fn a_merge_that_names_a_missing_grid_or_the_same_grid_twice_changes_nothing() {
        let mut store = GridStore::new();
        let (left, right) = (store.create(grid(1)), store.create(grid(2)));
        let before = store.clone();
        let missing = GridId::new(GridId::FIRST_ALLOCATED + 50);
        assert_eq!(
            store.merge(&[(left, shift(0)), (missing, shift(0))], grid(3)),
            None
        );
        assert_eq!(
            store.merge(&[(left, shift(0)), (left, shift(1))], grid(3)),
            None
        );
        assert_eq!(store, before);
        assert!(store.merge(&[(right, shift(0))], grid(3)).is_some());
    }

    fn parked_like(store: &mut GridStore, id: GridId) {
        let parked = ParkedGrid {
            level: LevelIndex::MAIN,
            pose: GridPose::identity(),
            bounds: None,
            extent: None,
            file: ShipFileName::new(id, 0),
            checksum: 0,
            waits_for_those_aboard: false,
            has_terrain: false,
            on_a_rail: false,
        };
        store.park(id, parked).unwrap();
    }

    #[test]
    fn a_renumbered_ship_is_the_same_ship_under_the_next_id_and_the_old_id_names_it() {
        let mut store = GridStore::new();
        let first = store.create(grid(1));
        let second = store.create(grid(2));
        let before = store.get(first).unwrap().clone();
        let renumbered = store.renumber(first).unwrap();
        assert_eq!(
            renumbered.get(),
            second.get() + 1,
            "the next id the store gives"
        );
        assert!(store.get(first).is_none() && !store.knows(first));
        assert_eq!(store.get(renumbered), Some(&before));
        assert_eq!(
            store.resolve(first),
            [(renumbered, LatticeTransform::IDENTITY)]
        );
        // The other ship is untouched, and the next ship made has the id after.
        assert_eq!(store.get(second), Some(&grid(2)));
        assert_eq!(store.create(grid(3)).get(), renumbered.get() + 1);
    }

    #[test]
    fn a_renumbered_ship_is_coupled_to_the_same_ships_and_a_group_loses_its_rail_only_if_its_anchor_changed()
     {
        let planet = GridId::new(5);
        let make = || {
            let mut store = GridStore::new();
            let ids: [GridId; 3] =
                std::array::from_fn(|index| store.create(grid(index as u32 + 1)));
            store.set_coupled(ids[0], ids[1], true);
            store.set_coupled(ids[1], ids[2], true);
            store.get_mut(ids[0]).unwrap().rail = Some(coasting_rail(planet));
            (store, ids)
        };
        // The middle ship: the pairs it was in are the pairs its new id is in, the group is the same ships, and the anchor (the lowest id) is still the first, which keeps its rail.
        let (mut store, [a, b, c]) = make();
        let renumbered = store.renumber(b).unwrap();
        assert_eq!(
            store.coupled().iter().copied().collect::<Vec<_>>(),
            [(a, renumbered), (c, renumbered)]
        );
        assert_eq!(store.group_of(c), [a, c, renumbered]);
        assert_eq!(store.group_of(renumbered), [a, c, renumbered]);
        assert!(!store.has_partners(b));
        assert!(store.get(a).unwrap().rail.is_some());
        // The anchor: its group is the same ships, but the lowest id is another, which holds no rail: the rail is taken, as a change of who is in a group takes it.
        let (mut store, [a, b, c]) = make();
        let renumbered = store.renumber(a).unwrap();
        assert_eq!(store.group_of(b), [b, c, renumbered]);
        assert!(store.get(renumbered).unwrap().rail.is_none());
    }

    #[test]
    fn a_ship_that_is_not_in_memory_a_planet_or_a_ship_that_others_go_round_is_not_renumbered() {
        let mut store = GridStore::new();
        let [lone, centre, moon, planet, parked, gone] =
            [1, 2, 3, 4, 5, 6].map(|marker| store.create(grid(marker)));
        store.get_mut(moon).unwrap().rail = Some(coasting_rail(centre));
        store.get_mut(planet).unwrap().terrain = Some(GridTerrain {
            generator: terrain::GeneratorId::from_raw(3),
            extent: BrickBox::around(BrickCoordinate::ORIGIN, 1),
            mass: 1.0e20,
            atmosphere_radius: 0.0,
        });
        parked_like(&mut store, parked);
        store.remove(gone);
        // (A rail names a ship with a lower number than the body that goes round it; a renumbered ship has the highest number.)
        assert_eq!(store.renumber(centre), Err(RenumberError::GoneRound(moon)));
        assert_eq!(store.renumber(planet), Err(RenumberError::HasTerrain));
        assert_eq!(store.renumber(parked), Err(RenumberError::NotInMemory));
        assert_eq!(store.renumber(gone), Err(RenumberError::NotInMemory));
        // Nothing changed (no tombstone was left), and a ship that nothing goes round is renumbered.
        assert!(store.knows(centre) && store.knows(planet) && store.knows(parked));
        assert_eq!(store.tombstones().count(), 0);
        assert!(store.renumber(lone).is_ok());
        assert_eq!(store.tombstones().count(), 1);
    }

    #[test]
    fn a_coupled_ship_whose_partner_is_in_a_file_is_coupled_to_it_after_the_renumbering() {
        let mut store = GridStore::new();
        let first = store.create(grid(1));
        let second = store.create(grid(2));
        store.set_coupled(first, second, true);
        parked_like(&mut store, second);
        let renumbered = store.renumber(first).unwrap();
        assert_eq!(store.group_of(second), [second, renumbered]);
    }

    #[test]
    fn a_coupled_pair_is_kept_with_the_lower_id_first_in_either_order_and_only_for_ships_the_store_knows()
     {
        let mut store = GridStore::new();
        let (first, second, third) = (
            store.create(grid(1)),
            store.create(grid(2)),
            store.create(grid(3)),
        );
        store.set_coupled(second, first, true);
        store.set_coupled(first, second, true);
        assert_eq!(
            store.coupled().iter().copied().collect::<Vec<_>>(),
            [(first, second)]
        );
        // Not with itself, and not with a ship that is not there.
        store.set_coupled(third, third, true);
        store.set_coupled(third, GridId::new(GridId::FIRST_ALLOCATED + 50), true);
        assert_eq!(store.coupled().len(), 1);
        store.set_coupled(second, third, true);
        assert_eq!(store.coupled().len(), 2);
        // Let go in either order; one that was never coupled is not an error.
        store.set_coupled(third, second, false);
        store.set_coupled(first, third, false);
        assert_eq!(
            store.coupled().iter().copied().collect::<Vec<_>>(),
            [(first, second)]
        );
    }

    #[test]
    fn a_pair_is_immobilized_only_while_it_is_coupled_and_is_let_go_of_with_the_coupling_the_ship_or_a_renumbering()
     {
        let mut store = GridStore::new();
        let (first, second, third) = (
            store.create(grid(1)),
            store.create(grid(2)),
            store.create(grid(3)),
        );
        // A pair that is not coupled is not immobilized, and nothing says it is.
        assert!(!store.set_immobilized(first, second, true));
        assert!(store.immobilized().is_empty());
        store.set_coupled(first, second, true);
        store.set_coupled(second, third, true);
        // In either order, once, and saying so again says nothing changed.
        assert!(store.set_immobilized(second, first, true));
        assert!(!store.set_immobilized(first, second, true));
        assert_eq!(
            store.immobilized().iter().copied().collect::<Vec<_>>(),
            [(first, second)]
        );
        // Mobile again.
        assert!(store.set_immobilized(first, second, false));
        assert!(!store.set_immobilized(first, second, false));
        assert!(store.immobilized().is_empty());
        // Let go of with the coupling.
        store.set_immobilized(first, second, true);
        store.set_coupled(first, second, false);
        assert!(store.immobilized().is_empty());
        // Coupled again, it is mobile: a pair that was let go of does not come back stiff.
        store.set_coupled(first, second, true);
        assert!(store.immobilized().is_empty());
        // Let go of with a ship that is gone.
        store.set_immobilized(second, third, true);
        store.remove(third);
        assert!(store.immobilized().is_empty());
        // And carried to the new id of a ship that is renumbered.
        store.set_immobilized(first, second, true);
        let renumbered = store.renumber(first).unwrap();
        assert_eq!(
            store.immobilized().iter().copied().collect::<Vec<_>>(),
            [(second, renumbered)]
        );
        assert_eq!(
            store.coupled().iter().copied().collect::<Vec<_>>(),
            [(second, renumbered)]
        );
    }

    #[test]
    fn setting_a_pair_says_whether_the_pairs_changed() {
        let mut store = GridStore::new();
        let (first, second) = (store.create(grid(1)), store.create(grid(2)));
        assert!(store.set_coupled(second, first, true), "a pair is made");
        assert!(!store.set_coupled(first, second, true), "and said again");
        assert!(!store.set_coupled(first, first, true), "a ship with itself");
        assert!(!store.set_coupled(first, GridId::new(GridId::FIRST_ALLOCATED + 90), true));
        assert!(store.set_coupled(first, second, false), "a pair is let go");
        assert!(!store.set_coupled(first, second, false), "and said again");
    }

    #[test]
    fn a_coupled_pair_stays_while_a_ship_of_it_is_put_in_a_file() {
        let mut store = GridStore::new();
        let (first, second) = (store.create(grid(1)), store.create(grid(2)));
        store.set_coupled(first, second, true);
        parked_like(&mut store, first);
        assert_eq!(
            store.coupled().len(),
            1,
            "a ship in a file is a ship of the store"
        );
        // The pair can be recorded between a ship in memory and one in a file.
        let third = store.create(grid(3));
        store.set_coupled(second, third, true);
        parked_like(&mut store, second);
        parked_like(&mut store, third);
        assert_eq!(store.coupled().len(), 2);
    }

    #[test]
    fn a_pair_is_forgotten_when_a_ship_of_it_is_removed_in_memory_or_in_a_file_or_split_merged_or_absorbed()
     {
        let pair_of = |store: &GridStore| store.coupled().iter().copied().collect::<Vec<_>>();
        let make = || {
            let mut store = GridStore::new();
            let ids = [
                store.create(grid(1)),
                store.create(grid(2)),
                store.create(grid(3)),
            ];
            store.set_coupled(ids[0], ids[1], true);
            store.set_coupled(ids[1], ids[2], true);
            (store, ids)
        };
        // Removed: its pairs go, the other pair stays.
        let (mut store, [a, b, c]) = make();
        store.remove(a);
        assert_eq!(pair_of(&store), [(b, c)]);
        // Removed from a file.
        let (mut store, [a, b, c]) = make();
        parked_like(&mut store, c);
        store.remove_parked(c);
        assert_eq!(pair_of(&store), [(a, b)]);
        // A ship that is not there takes nothing.
        let (mut store, _) = make();
        let before = store.clone();
        store.remove(GridId::new(GridId::FIRST_ALLOCATED + 50));
        assert_eq!(store, before);
        // Split: the pairs of the old id go; the parts are coupled by their own ends when the bodies find them.
        let (mut store, [a, b, c]) = make();
        store
            .retire(b, vec![(grid(4), shift(0)), (grid(5), shift(3))])
            .unwrap();
        assert!(
            pair_of(&store).is_empty(),
            "{a} and {c} were coupled to {b} only"
        );
        // Merged: both ships that were coupled to each other, and the ships they were coupled to, lose the pairs.
        let (mut store, [a, b, c]) = make();
        store
            .merge(&[(a, shift(0)), (b, shift(4))], grid(4))
            .unwrap();
        assert!(pair_of(&store).is_empty(), "{c}");
        // Absorbed into a ship that keeps its id: the absorbed ship's pairs go, the other's stay.
        let (mut store, [a, b, c]) = make();
        store.absorb(a, c, shift(1)).unwrap();
        assert_eq!(pair_of(&store), [(b, c)]);
        // A merge or a retirement that is refused changes nothing.
        let (mut store, [a, ..]) = make();
        let before = store.clone();
        assert!(
            store
                .merge(&[(a, shift(0)), (a, shift(1))], grid(9))
                .is_none()
        );
        assert_eq!(store, before);
    }

    /// A ship of this mass whose centre of mass is `middle` in its own coordinates, with its origin at `place` and going at `velocity`.
    fn weighed_ship(
        mass: f64,
        middle: [f64; 3],
        place: [f64; 3],
        velocity: [f64; 3],
    ) -> MovingGrid {
        let mut ship = grid(1);
        ship.mass = mass;
        ship.centre_of_mass = middle;
        ship.pose = GridPose::new(
            WorldPosition::from_voxels(place),
            voxel_space::Orientation::IDENTITY,
        );
        ship.linear_velocity = velocity;
        ship
    }

    /// A rail of the kind a ship that coasts has, round the grid `around`.
    fn coasting_rail(around: GridId) -> Rail {
        Rail {
            spin: None,
            orbit: Some(
                crate::rail::Orbit::new(
                    crate::rail::Centre::Grid(around),
                    [0.0, 1.0, 0.0],
                    1.0e5,
                    3600.0,
                    0.0,
                )
                .unwrap(),
            ),
        }
    }

    #[test]
    fn a_group_is_the_ships_coupled_to_a_ship_through_others_lowest_first_and_a_ship_alone_is_its_own()
     {
        let mut store = GridStore::new();
        let ids: Vec<GridId> = (1..=6).map(|marker| store.create(grid(marker))).collect();
        store.set_coupled(ids[3], ids[1], true);
        store.set_coupled(ids[1], ids[4], true);
        store.set_coupled(ids[0], ids[5], true);
        for ship in [ids[1], ids[3], ids[4]] {
            assert_eq!(store.group_of(ship), [ids[1], ids[3], ids[4]], "{ship}");
        }
        assert_eq!(store.group_of(ids[5]), [ids[0], ids[5]]);
        assert_eq!(store.group_of(ids[2]), [ids[2]]);
        // A ship the store does not know is a group of itself.
        let unknown = GridId::new(GridId::FIRST_ALLOCATED + 90);
        assert_eq!(store.group_of(unknown), [unknown]);
        // Let go of the middle, the group is two groups, found as they are by walking the pairs that are left.
        store.set_coupled(ids[1], ids[4], false);
        assert_eq!(store.group_of(ids[4]), [ids[4]]);
        assert_eq!(store.group_of(ids[3]), [ids[1], ids[3]]);
        // A store made from a saved world finds the same groups.
        let saved = GridStore::from_saved(
            store.next_id(),
            0,
            Vec::new(),
            Vec::new(),
            vec![(ids[0], ids[5])],
            Vec::new(),
        );
        assert_eq!(saved.group_of(ids[5]), [ids[0], ids[5]]);
    }

    #[test]
    fn the_centre_of_a_group_is_the_centres_of_mass_and_the_speeds_weighed_by_the_masses() {
        let mut store = GridStore::new();
        // Three ships: 1,000 kg with its centre of mass 2 along x of its origin, which is at x = 100; 3,000 kg with its centre of mass at its origin, at x = 200, going on
        // 4 m/s; and 4,000 kg with the centre of mass 1 up, whose origin is at x = 300, y = 10, going on -2.
        let first = store.create(weighed_ship(
            1000.0,
            [2.0, 0.0, 0.0],
            [100.0, 0.0, 0.0],
            [0.0; 3],
        ));
        let second = store.create(weighed_ship(
            3000.0,
            [0.0; 3],
            [200.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
        ));
        let third = store.create(weighed_ship(
            4000.0,
            [0.0, 1.0, 0.0],
            [300.0, 10.0, 0.0],
            [-2.0, 0.0, 0.0],
        ));
        let centre = store.group_centre(&[first, second, third]).unwrap();
        // Places: 102, 200 and 300 (and 11 up) weighed 1, 3 and 4 of 8: (102 + 600 + 1200) / 8 = 237.75, and 44 / 8 = 5.5 up.
        let place = centre.position.in_voxels();
        assert!(
            (place[0] - 237.75).abs() < 1e-12
                && (place[1] - 5.5).abs() < 1e-12
                && place[2].abs() < 1e-12,
            "{place:?}"
        );
        // Speeds: (0 + 12 - 8) / 8.
        assert!(
            (centre.velocity[0] - 0.5).abs() < 1e-12 && centre.velocity[1] == 0.0,
            "{:?}",
            centre.velocity
        );
        assert_eq!(centre.mass, 8000.0);
        // A group of one is the ship's own centre of mass.
        let alone = store.group_centre(&[first]).unwrap();
        assert!((alone.position.in_voxels()[0] - 102.0).abs() < 1e-12);
        assert_eq!(alone.mass, 1000.0);
        // Ships that have not been weighed count the same, and the group weighs nothing yet.
        let a = store.create(weighed_ship(
            0.0,
            [0.0; 3],
            [10.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
        ));
        let b = store.create(weighed_ship(
            0.0,
            [0.0; 3],
            [30.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
        ));
        let unweighed = store.group_centre(&[a, b]).unwrap();
        assert!((unweighed.position.in_voxels()[0] - 20.0).abs() < 1e-12);
        assert!((unweighed.velocity[0] - 3.0).abs() < 1e-12);
        assert_eq!(unweighed.mass, 0.0);
        // A ship that is not in memory, or that is not there, gives no centre: the group is not whole.
        parked_like(&mut store, b);
        assert_eq!(store.group_centre(&[a, b]), None);
        assert_eq!(
            store.group_centre(&[a, GridId::new(GridId::FIRST_ALLOCATED + 90)]),
            None
        );
        assert_eq!(store.group_centre(&[]), None);
    }

    #[test]
    fn the_centre_of_a_group_is_exact_however_far_from_the_origin_it_is() {
        // Ships 10^12 voxels out: the arithmetic is on the distances between them, which are exact, and not on places.
        let mut store = GridStore::new();
        let far = 1.0e12;
        let first = store.create(weighed_ship(1.0, [0.0; 3], [far, 0.0, 0.0], [0.0; 3]));
        let second = store.create(weighed_ship(1.0, [0.0; 3], [far + 8.0, 0.0, 0.0], [0.0; 3]));
        let centre = store.group_centre(&[first, second]).unwrap();
        let from_the_first = centre
            .position
            .relative_to(store.get(first).unwrap().middle().unwrap());
        assert_eq!(from_the_first, [4.0, 0.0, 0.0]);
    }

    #[test]
    fn a_change_in_who_is_in_a_group_takes_the_coasting_rails_of_the_ships_it_touches_and_nothing_else_does()
     {
        let planet = GridId::new(5);
        let make = || {
            let mut store = GridStore::new();
            let ids: [GridId; 4] =
                std::array::from_fn(|index| store.create(grid(index as u32 + 1)));
            store.set_coupled(ids[0], ids[1], true);
            store.set_coupled(ids[1], ids[2], true);
            // The group of the first three has a rail on its anchor; the fourth is alone with one of its own; and the second has a rail that turns, which is not a coasting rail.
            store.get_mut(ids[0]).unwrap().rail = Some(coasting_rail(planet));
            store.get_mut(ids[3]).unwrap().rail = Some(coasting_rail(planet));
            (store, ids)
        };
        let has_rail = |store: &GridStore, id: GridId| store.get(id).unwrap().rail.is_some();
        // A pair that was there already, and one that joins ships of one group, change no one's group.
        let (mut store, [a, b, c, d]) = make();
        store.set_coupled(a, b, true);
        store.set_coupled(c, a, true);
        assert!(has_rail(&store, a) && has_rail(&store, d), "a loop closed");
        store.set_coupled(c, a, false);
        assert!(
            has_rail(&store, a),
            "and opened again: the group is the same ships"
        );
        // A pair of the group let go: the group is two, and the rail is of neither.
        store.set_coupled(b, c, false);
        assert!(!has_rail(&store, a));
        assert!(
            has_rail(&store, d),
            "a ship of another group keeps its rail"
        );
        // A ship joined to the group.
        let (mut store, [a, _, _, d]) = make();
        store.set_coupled(d, a, true);
        assert!(
            !has_rail(&store, a) && !has_rail(&store, d),
            "the group has another ship"
        );
        // A ship taken out of the group in memory, in a file, split or merged: the rest of the group has no rail.
        let (mut store, [a, _, c, d]) = make();
        store.remove(c);
        assert!(!has_rail(&store, a) && has_rail(&store, d));
        let (mut store, [a, _, c, d]) = make();
        store.retire(c, vec![(grid(9), shift(0))]).unwrap();
        assert!(!has_rail(&store, a) && has_rail(&store, d));
        let (mut store, [a, b, c, d]) = make();
        store
            .merge(&[(b, shift(0)), (d, shift(1))], grid(9))
            .unwrap();
        assert!(
            !has_rail(&store, a),
            "a ship of the group went into a ship that was not"
        );
        let _ = c;
        let (mut store, [a, _, c, d]) = make();
        store.absorb(c, d, shift(0)).unwrap();
        assert!(!has_rail(&store, a));
        let (mut store, [a, _, c, _]) = make();
        parked_like(&mut store, c);
        store.remove_parked(c);
        assert!(!has_rail(&store, a));
        // A ship put in a file and brought back is in its group still, and its rail with it.
        let (mut store, [a, b, c, _]) = make();
        parked_like(&mut store, b);
        assert!(has_rail(&store, a) && store.group_of(a) == [a, b, c]);
        // A rail that is not a coasting rail is nobody's to take (a planet's turns).
        let (mut store, [a, b, ..]) = make();
        store.get_mut(b).unwrap().rail = Some(Rail {
            spin: Some(crate::rail::Spin::new([0.0, 1.0, 0.0], 86_400.0, 0.0).unwrap()),
            orbit: None,
        });
        store.set_coupled(a, b, false);
        assert!(store.get(b).unwrap().rail.is_some() && !has_rail(&store, a));
        // A pair for a ship the store does not know changes nothing (and so takes no rail).
        let (mut store, [a, ..]) = make();
        store.set_coupled(a, GridId::new(GridId::FIRST_ALLOCATED + 90), true);
        assert!(has_rail(&store, a));
    }

    #[test]
    fn turns_along_a_chain_compose_in_order() {
        let mut store = GridStore::new();
        let first = store.create(grid(1));
        // A turn that moves the x axis, so that the order of the two steps shows.
        let turn = LatticeRotation::all()
            .into_iter()
            .find(|rotation| rotation.apply([1, 0, 0]) != [1, 0, 0])
            .unwrap();
        let there = LatticeTransform {
            rotation: turn,
            offset: [10, 0, 0],
        };
        let (_, second) = store.retire(first, vec![(grid(2), there)]).unwrap();
        let (_, third) = store
            .retire(second[0], vec![(grid(3), shift(1000))])
            .unwrap();
        let (found, transform) = store.resolve(first)[0];
        assert_eq!(found, third[0]);
        let voxel = VoxelCoordinate::new(4, 5, 6);
        let expected = shift(1000).apply(there.apply(voxel).unwrap());
        assert_eq!(transform.apply(voxel), expected);
    }
}
