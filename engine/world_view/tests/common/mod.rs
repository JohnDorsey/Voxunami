//! What the tests of the views share: flat ground to look at.

// Each test file uses some of it.
#![allow(dead_code)]

use std::sync::Arc;

use block_models::{BlockDefinition, BlockTable, FacePictures, TileRef};
use region_octree::BrickCube;
use voxel_grid::{Brick, ChannelIndex, ChannelStorage};
use voxel_meshing::PackedBrickMesh;
use voxel_space::{BrickBox, BrickCoordinate, VoxelCoordinate};
use world_storage::WorldData;
use world_storage::test_support::{Game, Plugin, id};
use world_view::{BrickLight, BulkLight, ViewChannels, ViewSettings, WorldMesher};

/// A hook that lights one brick as bright as `brightness` and leaves the rest dark.
#[derive(Debug)]
pub struct LitBrick {
    pub lit: BrickCoordinate,
    pub brightness: u32,
}

impl BrickLight for LitBrick {
    fn brightness(&self, _brick: &Brick, coordinate: BrickCoordinate) -> Option<ChannelStorage> {
        Some(ChannelStorage::uniform(if coordinate == self.lit {
            self.brightness
        } else {
            0
        }))
    }
}

pub struct Scene {
    pub game: Game,
    pub world: WorldData,
    pub material: ChannelIndex,
    pub air: u32,
}

/// Flat ground: stone below, three layers of dirt, grass at height 10 (the top voxel is y = 9).
pub fn scene() -> Scene {
    scene_of(&[Plugin::BaseBlocks])
}

/// The same, in a game with the plugins given (`Plugin::FancyTerrain` adds a second generator, flat ground to 40).
pub fn scene_of(plugins: &[Plugin]) -> Scene {
    let game = Game::new(plugins);
    let world = game.new_world();
    let material = world
        .main()
        .overrides
        .layout()
        .channel_index(&id("core:block"))
        .unwrap();
    let air = game.raw_block("base_blocks:air");
    Scene {
        game,
        world,
        material,
        air,
    }
}

/// A table of sixteen cubes (air the see-through one), and the same with a block appended, number 16, that has a picture: what a server that makes
/// a block while it runs gives a client.
pub fn tables_without_and_with_a_pictured_block(air: u32) -> (Arc<BlockTable>, Arc<BlockTable>) {
    let cube = BlockDefinition::cube([0.5; 3]);
    let nothing = BlockDefinition::air();
    let tile = TileRef::new(0, 0).expect("a place among the pictures");
    let pictured = BlockDefinition::cube([0.2; 3])
        .with_texture(id("test:picture"))
        .with_pictures(FacePictures {
            top: tile,
            side: tile,
            bottom: tile,
        });
    let mut blocks: Vec<Option<&BlockDefinition>> = (0..16)
        .map(|number| Some(if number == air { &nothing } else { &cube }))
        .collect();
    let without = Arc::new(BlockTable::from_definitions(&blocks));
    blocks.push(Some(&pictured));
    (without, Arc::new(BlockTable::from_definitions(&blocks)))
}

/// The materials of the quads of a mesh.
pub fn materials_of(mesh: &PackedBrickMesh) -> Vec<u32> {
    mesh.quads
        .iter()
        .map(|quad| quad.unpack().material)
        .collect()
}

impl Scene {
    /// What the server does when a region is watched: gives its terrain a generator.
    pub fn assign_around(&mut self, center: BrickCoordinate, radius: u32) {
        let level = self.world.main().terrain.assignment_cube_level();
        for cube in BrickCube::covering(BrickBox::around(center, radius), level) {
            self.world
                .main_mut()
                .terrain
                .assign_unassigned(cube.origin());
        }
    }

    /// What a client does when the server answers a watch: it is told which generator made every cube that covers the region (the default, for what was not
    /// made yet), and takes the word. Unlike [`Scene::assign_around`] this is the word of another, and it comes again for the cubes the next watch shares.
    pub fn tell_assignments_around(&mut self, center: BrickCoordinate, radius: u32) {
        let terrain = &mut self.world.main_mut().terrain;
        let default = terrain.default_generator();
        for cube in BrickCube::covering(
            BrickBox::around(center, radius),
            terrain.assignment_cube_level(),
        ) {
            terrain.set_assignment(cube, Some(default));
        }
    }

    pub fn mesher(&self, radius: i128) -> WorldMesher {
        self.mesher_seeing(radius, ViewChannels::new(self.material, None, None))
    }

    pub fn mesher_seeing(&self, radius: i128, channels: ViewChannels) -> WorldMesher {
        self.mesher_of(radius, 3, channels)
    }

    /// A mesher with `workers` threads (`mesher` has three).
    pub fn mesher_with_workers(&self, radius: i128, workers: usize) -> WorldMesher {
        self.mesher_of(
            radius,
            workers,
            ViewChannels::new(self.material, None, None),
        )
    }

    fn mesher_of(&self, radius: i128, workers: usize, channels: ViewChannels) -> WorldMesher {
        // Air is see-through; every other block of the fixtures is an opaque cube.
        let mut opaque = vec![true; 16];
        opaque[self.air as usize] = false;
        WorldMesher::new(
            ViewSettings {
                view_radius_bricks: radius,
                worker_count: workers,
            },
            channels,
            Arc::new(BlockTable::of_cubes(&opaque)),
        )
    }

    /// What the view draws from when a game's hook says how bright `lit` is and everything else is dark.
    pub fn channels_lit_by<H: BrickLight + 'static>(&self, hook: &Arc<H>) -> ViewChannels {
        let mut channels = ViewChannels::new(self.material, None, None);
        channels.bulk_light = Some(BulkLight(Arc::clone(hook) as Arc<dyn BrickLight>));
        channels
    }

    pub fn edit(&mut self, at: [i128; 3], block: &str) -> BrickCoordinate {
        let coordinate = VoxelCoordinate::new(at[0], at[1], at[2]);
        let (brick_coordinate, local) = coordinate.split();
        if self
            .world
            .main()
            .overrides
            .brick(brick_coordinate)
            .is_none()
        {
            let world_storage::BrickSource::Generated(generated) =
                self.world.main().effective_brick(brick_coordinate)
            else {
                panic!("the region must be assigned first");
            };
            self.world
                .main_mut()
                .overrides
                .insert_brick(brick_coordinate, std::sync::Arc::new(generated))
                .unwrap();
        }
        self.world
            .main_mut()
            .overrides
            .brick_mut(brick_coordinate)
            .unwrap()
            .set(self.material, local, self.game.raw_block(block));
        brick_coordinate
    }
}
