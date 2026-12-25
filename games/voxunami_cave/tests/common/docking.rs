//! Ships with docking ports, for the tests of docking and of what docks where the world moves.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use game_shell::GameContent;
use grid_bodies::SHIP_BRICKS_PER_TICK;
use server::GridView;
use voxel_space::{
    BrickCoordinate, FaceDirection, GridId, GridPose, LevelIndex, LocalVoxelIndex, Orientation,
    VoxelCoordinate, WorldPosition,
};
use voxunami_cave::content::{CaveContent, dev_docking_port_id};
use voxunami_cave::placement::turn_carrying;

use super::Scene;

/// How a block is made in a ship: its state, and which way it is turned (the number of a turn of the lattice).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub state: u32,
    pub orientation: u32,
}

/// A block as it is made, not turned.
pub const PLAIN: Look = Look {
    state: 0,
    orientation: 0,
};

/// A dev docking port turned so that its yellow face (the east, as it is made) is this one.
pub fn facing(face: FaceDirection) -> Look {
    Look {
        state: 0,
        orientation: u32::from(turn_carrying(FaceDirection::PositiveX, face).index()),
    }
}

pub fn port_block() -> u32 {
    CaveContent::new().registries()[0]
        .1
        .raw_id_of(&dev_docking_port_id())
        .expect("Cave has the dev docking port")
}

pub fn stone() -> u32 {
    CaveContent::new().blocks.stone
}

/// A block of a ship: where it is in the ship, which block, and how it is made.
pub type Placed = ([i128; 3], u32, Look);

/// Every ship there is.
pub fn ships(scene: &Scene) -> Vec<GridId> {
    scene
        .rig
        .server
        .world()
        .grids()
        .iter()
        .map(|(id, _)| id)
        .collect()
}

/// Every block of a ship: where, which block, its state and its orientation.
pub fn blocks_of(scene: &Scene, id: GridId) -> BTreeMap<VoxelCoordinate, (u32, u32, u32)> {
    let content = CaveContent::new();
    let ship = scene.rig.server.world().grids().get(id).unwrap();
    let mut blocks = BTreeMap::new();
    for brick in ship.voxels.sorted_brick_coordinates() {
        let contents = ship.voxels.brick(brick).unwrap();
        for local in LocalVoxelIndex::all() {
            let block = contents.get(content.block_channel(), local);
            if block != content.blocks.air {
                blocks.insert(
                    brick.voxel_at(local),
                    (
                        block,
                        contents.get(content.state_channel(), local),
                        contents.get(content.orientation_channel(), local),
                    ),
                );
            }
        }
    }
    blocks
}

pub fn stones(from: i128, to: i128) -> Vec<Placed> {
    (from..to).map(|x| ([x, 0, 0], stone(), PLAIN)).collect()
}

/// Makes a ship of these blocks at this pose, held if asked.
pub fn make(scene: &mut Scene, at: GridPose, held: bool, blocks: Vec<Placed>) {
    let content = CaveContent::new();
    scene.run(move |world| {
        let grid = world.create_grid(LevelIndex::MAIN, at).unwrap();
        world.set_grid_held(grid, held).unwrap();
        let mut view = world.grid(grid).unwrap();
        for ([x, y, z], block, look) in blocks {
            let voxel = VoxelCoordinate::new(x, y, z);
            view.set(content.state_channel(), voxel, look.state)
                .unwrap();
            view.set(content.orientation_channel(), voxel, look.orientation)
                .unwrap();
            view.set(content.block_channel(), voxel, block).unwrap();
        }
    });
}

/// Makes a ship of these blocks that goes at `velocity` from the tick it is made in (it is set going in the same tick that makes it, or the ships it is near would act on it at
/// rest first).
pub fn make_going(scene: &mut Scene, at: GridPose, blocks: Vec<Placed>, velocity: [f64; 3]) {
    make_all_going(scene, vec![(at, blocks)], velocity);
}

/// How many bricks (of 32 voxels a side) blocks fill.
fn bricks_filled(blocks: &[Placed]) -> usize {
    blocks
        .iter()
        .map(|([x, y, z], _, _)| [x, y, z].map(|part| part.div_euclid(32)))
        .collect::<BTreeSet<_>>()
        .len()
}

/// Makes several ships in one tick, each going at `velocity` from it: ships that go as fast as this one goes would be far apart after the ticks that made them one by one.
///
/// **A tick makes only `SHIP_BRICKS_PER_TICK` bricks of ships, all the ships together** (the rest are held where they are until a later tick makes them), so a batch of more bricks than
/// that would have its first ships going and the rest not yet there: the cars of a chain would be a tick of their speed apart before their joint ends could meet. A batch that
/// size is made held, at rest, and **let go together, each at `velocity`, once the last is made** (in the tick after it is: the scene must report, `Scene::reporting*`, to be
/// asked). A batch that fits is made going, as it always was.
pub fn make_all_going(scene: &mut Scene, ships: Vec<(GridPose, Vec<Placed>)>, velocity: [f64; 3]) {
    let content = CaveContent::new();
    let bricks: usize = ships.iter().map(|(_, blocks)| bricks_filled(blocks)).sum();
    let over_the_budget = bricks > SHIP_BRICKS_PER_TICK;
    let made: Arc<Mutex<Vec<GridId>>> = Arc::default();
    let record = Arc::clone(&made);
    scene.run(move |world| {
        for (at, blocks) in ships {
            let grid = world.create_grid(LevelIndex::MAIN, at).unwrap();
            {
                let mut view = world.grid(grid).unwrap();
                for ([x, y, z], block, look) in blocks {
                    let voxel = VoxelCoordinate::new(x, y, z);
                    view.set(content.state_channel(), voxel, look.state)
                        .unwrap();
                    view.set(content.orientation_channel(), voxel, look.orientation)
                        .unwrap();
                    view.set(content.block_channel(), voxel, block).unwrap();
                }
            }
            if over_the_budget {
                world.set_grid_held(grid, true).unwrap();
            } else {
                world.set_grid_velocity(grid, velocity, [0.0; 3]).unwrap();
            }
            record.lock().unwrap().push(grid);
        }
    });
    if !over_the_budget {
        return;
    }
    // (A count of ticks and not a time: what a tick makes is a count of bricks.)
    let mut waited = 0;
    while scene
        .ships_being_made()
        .expect("a batch of more bricks than a tick makes is let go once it is made, and only a scene that reports can say so")
        > 0
    {
        scene.ticks(1);
        waited += 1;
        assert!(waited < 10_000, "the ships were not made in {waited} ticks");
    }
    let made = std::mem::take(&mut *made.lock().unwrap());
    scene.run(move |world| {
        for grid in made {
            world.set_grid_held(grid, false).unwrap();
            world.set_grid_velocity(grid, velocity, [0.0; 3]).unwrap();
        }
    });
}

/// A ship with a port on its east face at the end of a row of stone, and one with a port on its west face at the start: 4 and 3 blocks.
pub fn a_pair() -> (Vec<Placed>, Vec<Placed>) {
    let mut first = stones(0, 3);
    first.push(([3, 0, 0], port_block(), facing(FaceDirection::PositiveX)));
    let mut second = vec![([0, 0, 0], port_block(), facing(FaceDirection::NegativeX))];
    second.extend(stones(1, 3));
    (first, second)
}

/// The planet of Cave's small-planet generator in the overworld, with the overworld's pull taken away so that its own is all there is, put so that the
/// top of the ground of the patch at x 0 to 3 and z 5 to 8 (flat there, top voxel 63,679) is at height 399. Returns the height of the planet's centre.
pub fn a_planet_under_the_patch(scene: &mut Scene) -> f64 {
    let centre = 399.0 - 63_680.0;
    scene.run(move |world| {
        world.set_level_gravity(LevelIndex::MAIN, [0.0; 3]);
        let generator = world
            .data()
            .main()
            .terrain
            .generators()
            .runtime_id(&voxunami_cave::generators::small_planet_generator_identifier())
            .expect("the world has the planet's generator");
        let planet = world
            .create_grid(
                LevelIndex::MAIN,
                GridPose::new(
                    WorldPosition::new(BrickCoordinate::ORIGIN, [0.0, centre, 0.0]),
                    Orientation::IDENTITY,
                ),
            )
            .unwrap();
        world
            .set_grid_terrain(
                planet,
                world_storage::GridTerrain {
                    generator,
                    extent: voxel_space::BrickBox::around(BrickCoordinate::ORIGIN, 2000),
                    mass: (10.0 * 63_710.0f64 * 63_710.0 / 6.674e-11),
                    atmosphere_radius: 0.0,
                },
            )
            .unwrap();
    });
    centre
}
