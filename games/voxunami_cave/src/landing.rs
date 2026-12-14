//! Where a player arrives on a planet: standing on the ground at its pole, where the first player of a new world starts.

use namespaced_id::NamespacedId;
use server::ServerWorld;
use voxel_grid::ChannelIndex;
use voxel_space::{
    BRICK_EDGE_LENGTH, BrickCoordinate, GridId, LevelIndex, VoxelCoordinate, WorldPosition,
};
use world_storage::MovingGrid;

/// How far over the ground, in voxels, the eyes of a player standing are (`physics::CharacterSettings::eye_height`), and a little more so that the body is not put
/// in the ground (the little was set for the rounding of an `f32` position at the surface of a planet; an `f64` rounds 10^8 times less and the margin is kept as it was).
pub const EYES_OVER_THE_GROUND: f64 = 1.62 + 0.02;

/// The body players arrive on in a level that has several, named as the body is (the name of its terrain generator in the world): the Earth, in the level of the solar system. A level that
/// has none named has its first planet.
pub fn arrival_body(level: &NamespacedId) -> Option<NamespacedId> {
    (*level == crate::content::cosmos_id()).then(|| {
        "voxunami_cave:cosmos_earth"
            .parse()
            .expect("a constant identifier is valid")
    })
}

/// The planet players arrive on in `level`: the one that [`arrival_body`] names, or the first planet (the first ship with terrain) if it names none, or if the world has no such body.
pub fn arrival_planet(world: &ServerWorld, level: LevelIndex) -> Option<(GridId, &MovingGrid)> {
    let data = world.data();
    let named = data
        .level_id(level)
        .and_then(arrival_body)
        .and_then(|name| data.main().terrain.generators().runtime_id(&name));
    let planets = || {
        data.grids()
            .iter()
            .filter(move |(_, ship)| ship.level == level && ship.terrain.is_some())
    };
    named
        .and_then(|wanted| {
            planets().find(|(_, ship)| ship.terrain.is_some_and(|t| t.generator == wanted))
        })
        .or_else(|| planets().next())
}

/// The place of the eyes of a player standing on the ground at the top of the planet that players arrive on in `level` (the first planet in it, or the one the game names:
/// [`arrival_planet`]), the highest of the voxels of the column of the planet's +y axis that are not air, with what has been dug or built there counted, in the world's axes; `None` if the
/// level has no planet, or its column is air all through, or cannot be read.
///
/// **The level must have its rails put where the clock says** (`ServerWorld::wake_level`): a level that nothing is in is not put in a tick, so the planet's place in it may be where it was when
/// the last of them left. What brings something to a level calls `wake_level` first; a debug build says so if it did not.
pub fn on_a_planet(
    world: &ServerWorld,
    level: LevelIndex,
    block_channel: ChannelIndex,
    air: u32,
) -> Option<WorldPosition> {
    debug_assert!(
        world.level_is_placed(level),
        "the rails of the level were not put where the clock says before a place on its planet was worked out; call `ServerWorld::wake_level` first"
    );
    on_a_planet_wherever_it_is(world, level, block_channel, air)
}

/// As [`on_a_planet`], for what does not depend on where the planet is in the world (the warming up of the bricks of its pole, which are in the planet's own coordinates).
fn on_a_planet_wherever_it_is(
    world: &ServerWorld,
    level: LevelIndex,
    block_channel: ChannelIndex,
    air: u32,
) -> Option<WorldPosition> {
    let (id, planet) = arrival_planet(world, level)?;
    on_the_planet(world, id, planet, block_channel, air)
}

/// The place of the eyes of a player standing on the ground at the pole (the top, along the planet's +y axis) of this planet.
fn on_the_planet(
    world: &ServerWorld,
    id: GridId,
    planet: &MovingGrid,
    block_channel: ChannelIndex,
    air: u32,
) -> Option<WorldPosition> {
    let extent = planet.terrain?.extent;
    let edge = BRICK_EDGE_LENGTH as i128;
    for brick_y in (extent.min().y()..=extent.max().y()).rev() {
        // A brick of air all through is passed in one look: the sky over a planet is most of the column.
        let brick = BrickCoordinate::new(0, brick_y, 0);
        match world.moving_uniform_value(id, block_channel, brick) {
            Ok(Some(block)) if block == air => continue,
            Ok(_) => {}
            Err(_) => return None,
        }
        for y in (brick_y * edge..(brick_y + 1) * edge).rev() {
            let voxel = VoxelCoordinate::try_new(0, y, 0).ok()?;
            match world.moving_voxel(id, block_channel, voxel) {
                Ok(block) if block != air => {
                    // The middle of the voxel column, and the eyes over its top.
                    let (above, local) = VoxelCoordinate::try_new(0, y + 1, 0).ok()?.split();
                    let eyes = WorldPosition::new(above, [0.5, f64::from(local.y()), 0.5])
                        .translated([0.0, EYES_OVER_THE_GROUND, 0.0]);
                    return planet.pose.local_to_world(eyes);
                }
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
    None
}

/// Where a player goes who chooses the world's spawn in `level`: the ground at the top of the planet that is in it, else where players start (which in a level with a
/// planet would be inside the rock of it).
pub fn spawn_in(
    world: &ServerWorld,
    level: LevelIndex,
    block_channel: ChannelIndex,
    air: u32,
) -> WorldPosition {
    on_a_planet(world, level, block_channel, air).unwrap_or_else(crate::plugins::world_spawn)
}

/// Asks the world to have the bricks round the pole of each planet made ahead (see `ServerWorld::prefetch_ship_bricks`): a player arrives there, and the first
/// contact with a planet costs a good part of a second if every brick of it is made when it is first met.
pub fn warm_up_the_poles(world: &ServerWorld, block_channel: ChannelIndex, air: u32) {
    // (One planet of each level: where players arrive. The rest of the planets of a level of many are not asked for; their poles are made when a ship or a player comes to them.)
    let planets: Vec<(GridId, LevelIndex)> = world
        .data()
        .levels()
        .filter_map(|(level, _, _)| arrival_planet(world, level).map(|(id, _)| (id, level)))
        .collect();
    for (id, level) in planets {
        let Some(pole) = on_a_planet_wherever_it_is(world, level, block_channel, air) else {
            continue;
        };
        let Some(there) = world
            .data()
            .grids()
            .get(id)
            .and_then(|planet| planet.pose.world_to_local(pole))
        else {
            continue;
        };
        let there = there.brick();
        world.prefetch_ship_bricks(
            id,
            (-2..=2).flat_map(|x| {
                (-2..=2).flat_map(move |y| {
                    (-2..=2).map(move |z| {
                        BrickCoordinate::new(there.x() + x, there.y() + y, there.z() + z)
                    })
                })
            }),
        );
    }
}
