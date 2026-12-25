//! The materials planets have in their ground, as a world holds them while it runs: which blocks each planet places, and the record of those that are taken
//! (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 5).

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};

use namespaced_id::NamespacedId;
use secret_derivation::WorldSecret;
use terrain::TerrainGenerator;
use voxel_grid::{Brick, ChannelIndex, Grid, GridLayout};
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LevelIndex, LocalVoxelIndex, Orientation,
    VoxelCoordinate, WorldPosition,
};
use world_storage::far_nodes::FarFiles;
use world_storage::test_support::{ALL_PLUGINS, Game, id};
use world_storage::{
    GeneratorVersion, GridTerrain, MaterialGenerator, MaterialOrigin, MemoryShipFiles, MovingGrid,
    PilotLogout, PlanetWithSlots, PrivateFile, ShipFileName, ShipFiles, WorldData,
};

const SECRET: [u8; 32] = [7; 32];

/// A planet generator with two slots, which places their blocks in the first two voxels of every brick.
#[derive(Clone, Debug)]
struct Slotted {
    channel: ChannelIndex,
    blocks: Option<[u32; 2]>,
}

impl TerrainGenerator for Slotted {
    fn generate_brick(&self, layout: &GridLayout, _: BrickCoordinate) -> Brick {
        let mut brick = Brick::new(layout);
        if let Some(blocks) = self.blocks {
            for (x, block) in blocks.into_iter().enumerate() {
                brick.set(self.channel, LocalVoxelIndex::new(x as u8, 0, 0), block);
            }
        }
        brick
    }

    fn material_slots(&self) -> u32 {
        2
    }

    fn with_materials(&self, blocks: &[u32]) -> Option<Arc<dyn TerrainGenerator>> {
        Some(Arc::new(Self {
            blocks: Some(blocks.try_into().ok()?),
            ..self.clone()
        }))
    }
}

fn planet_name() -> NamespacedId {
    id("rocks:planet")
}

fn generator() -> MaterialGenerator {
    MaterialGenerator {
        name: id("rocks:granites"),
        version: GeneratorVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
    }
}

/// A game, a world with one planet of two slots (ship 0), the block channel, and the planet's material ids as its secret makes them, registered as blocks.
struct Setup {
    game: Game,
    world: WorldData,
    channel: ChannelIndex,
    planet: PlanetWithSlots,
    /// The ship that is the planet's ground.
    ground: GridId,
    materials: Vec<(NamespacedId, u32)>,
}

fn setup() -> Setup {
    let mut game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    let layout = Arc::clone(world.main().overrides.layout());
    let channel = layout.channel_index(&id("core:block")).unwrap();
    let number = world
        .main_mut()
        .terrain
        .register_generator(
            planet_name(),
            Arc::new(Slotted {
                channel,
                blocks: None,
            }),
        )
        .unwrap();
    let grid = world.grids_mut().create(planet_ship(&layout, number));

    let private = world
        .private_world_or_start(|| WorldSecret::from_bytes(SECRET))
        .unwrap();
    private.pin_generator(&planet_name(), &generator());
    let ids: Vec<NamespacedId> = (0..2)
        .map(|slot| private.material(&origin(slot)).unwrap().0)
        .collect();
    let materials: Vec<(NamespacedId, u32)> = ids
        .into_iter()
        .map(|material| {
            game.blocks.register(material.clone(), ()).unwrap();
            let number = game.raw_block(material.as_str());
            (material, number)
        })
        .collect();
    let planet = PlanetWithSlots {
        planet: planet_name(),
        slots: 2,
    };
    Setup {
        game,
        world,
        channel,
        planet,
        ground: grid,
        materials,
    }
}

fn origin(slot: u32) -> MaterialOrigin {
    MaterialOrigin {
        planet: planet_name(),
        slot,
    }
}

fn planet_ship(layout: &Arc<GridLayout>, generator: terrain::GeneratorId) -> MovingGrid {
    MovingGrid {
        hull: None,
        level: LevelIndex::MAIN,
        pose: GridPose::new(
            WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
            Orientation::IDENTITY,
        ),
        linear_velocity: [0.0; 3],
        angular_velocity: [0.0; 3],
        mass: 1.0e9,
        centre_of_mass: [0.0; 3],
        held: true,
        frozen: false,
        on_pilot_logout: PilotLogout::Stay,
        voxels: Grid::new(Arc::clone(layout)),
        terrain: Some(GridTerrain {
            generator,
            extent: BrickBox::around(BrickCoordinate::ORIGIN, 4),
            mass: 1.0e9,
            atmosphere_radius: 0.0,
        }),
        rail: None,
        sections: Vec::new(),
    }
}

impl Setup {
    fn place(&mut self) {
        assert!(
            self.world
                .place_planet_materials(&self.planet, &self.materials, self.channel)
        );
    }

    /// Writes the block of a slot into a stored brick of a ship.
    fn put(&mut self, ship: GridId, slot: usize) {
        let block = self.materials[slot].1;
        let channel = self.channel;
        self.world.grids_mut().get_mut(ship).unwrap().voxels.set(
            channel,
            VoxelCoordinate::new(3, 4, 5),
            block,
        );
    }

    fn recorded(&self, slot: usize) -> bool {
        self.world
            .private_world()
            .unwrap()
            .record_of(&self.materials[slot].0)
            .is_some()
    }
}

#[test]
fn a_planet_with_slots_is_found_and_its_generator_is_told_the_blocks_of_its_materials() {
    let mut setup = setup();
    assert_eq!(
        setup.world.planets_with_material_slots(),
        [setup.planet.clone()]
    );
    assert!(setup.world.planet_materials().is_empty());
    setup.place();

    assert_eq!(
        setup.world.planet_materials()[&planet_name()],
        [setup.materials[0].0.clone(), setup.materials[1].0.clone()]
    );
    let table = setup.world.main().terrain.generators();
    let bound = table
        .entry(table.runtime_id(&planet_name()).unwrap())
        .unwrap()
        .content()
        .unwrap();
    let brick = bound.generate_brick(
        setup.world.main().overrides.layout(),
        BrickCoordinate::ORIGIN,
    );
    assert_eq!(
        brick.get(setup.channel, LocalVoxelIndex::new(1, 0, 0)),
        setup.materials[1].1
    );

    // A planet the world does not have, and the wrong number of blocks, change nothing.
    assert!(
        !setup
            .world
            .bind_planet_generator(&id("rocks:moon"), &[1, 2])
    );
    assert!(!setup.world.bind_planet_generator(&planet_name(), &[1]));
}

#[test]
fn placing_materials_records_none_of_them_and_a_save_records_those_in_stored_bricks() {
    let mut setup = setup();
    setup.place();
    let save = setup.game.save_with_ships(&mut setup.world);
    assert!(!setup.recorded(0) && !setup.recorded(1));
    assert!(save.private_file.is_some());

    // A brick of the planet that is stored (as one that was built in or dug is) holds the second material.
    setup.put(setup.ground, 1);
    setup.game.save_with_ships(&mut setup.world);
    assert!(!setup.recorded(0));
    assert!(setup.recorded(1));
    let record = setup
        .world
        .private_world()
        .unwrap()
        .record_of(&setup.materials[1].0)
        .unwrap();
    assert_eq!(record.origin, origin(1));
    assert_eq!(record.generator, generator());
    assert_eq!(record.terrain_traits, BTreeMap::new());
}

#[test]
fn a_material_in_the_terrain_of_a_level_is_recorded_at_a_save_too() {
    let mut setup = setup();
    setup.place();
    let (channel, block) = (setup.channel, setup.materials[0].1);
    setup
        .world
        .main_mut()
        .overrides
        .set(channel, VoxelCoordinate::new(1, 2, 3), block);
    setup.game.save_with_ships(&mut setup.world);
    assert!(setup.recorded(0));
    assert!(!setup.recorded(1));
}

#[test]
fn a_thing_taken_is_recorded_by_its_block_and_a_block_that_is_no_material_is_not() {
    let mut setup = setup();
    setup.place();
    setup
        .world
        .record_material_block(setup.game.raw_block("base_blocks:stone"));
    assert!(!setup.recorded(0) && !setup.recorded(1));
    setup.world.record_material_block(setup.materials[0].1);
    assert!(setup.recorded(0) && !setup.recorded(1));
}

#[test]
fn a_world_told_to_run_without_its_private_file_records_nothing() {
    let mut setup = setup();
    setup.place();
    setup.world.run_without_private_file();
    setup.world.record_material_block(setup.materials[0].1);
    assert!(setup.world.private_world().is_none());
}

/// Ship files that say in what order they were written to, and can be made to fail at the private file.
#[derive(Clone, Debug, Default)]
struct Ordered {
    files: MemoryShipFiles,
    written: Arc<Mutex<Vec<&'static str>>>,
    private_fails: bool,
}

impl ShipFiles for Ordered {
    fn read(&self, name: &ShipFileName) -> io::Result<Vec<u8>> {
        self.files.read(name)
    }

    fn write(&mut self, name: &ShipFileName, bytes: &[u8]) -> io::Result<()> {
        self.written.lock().unwrap().push("ship");
        self.files.write(name, bytes)
    }

    fn write_private(&mut self, file: &PrivateFile) -> io::Result<()> {
        if self.private_fails {
            return Err(io::Error::other("the disk is full"));
        }
        self.written.lock().unwrap().push("private");
        self.files.write_private(file)
    }

    fn remove(&mut self, name: &ShipFileName) -> io::Result<()> {
        self.files.remove(name)
    }

    fn names(&self) -> io::Result<Vec<ShipFileName>> {
        self.files.names()
    }

    fn far_files_mut(&mut self) -> &mut dyn FarFiles {
        self.files.far_files_mut()
    }
}

#[test]
fn a_ship_put_into_a_file_has_its_materials_recorded_and_the_private_file_written_before_it() {
    let mut setup = setup();
    setup.place();
    let ship = {
        let made = setup.game.sample_ship(&setup.world, 0);
        setup.world.grids_mut().create(made)
    };
    setup.put(ship, 1);
    let format = setup.game.ship_format(&setup.world);

    let mut full = Ordered {
        private_fails: true,
        ..Ordered::default()
    };
    assert!(
        setup
            .world
            .park_ship(ship, false, &mut full, &format)
            .is_err()
    );
    assert!(
        setup.world.grids().get(ship).is_some(),
        "it stays in memory"
    );
    assert!(full.written.lock().unwrap().is_empty());

    let mut files = Ordered::default();
    setup
        .world
        .park_ship(ship, false, &mut files, &format)
        .unwrap();
    assert_eq!(*files.written.lock().unwrap(), ["private", "ship"]);
    assert!(setup.recorded(1) && !setup.recorded(0));
    assert!(files.files.private_file().is_some());
}

#[test]
fn a_ship_put_into_a_file_in_a_world_with_no_secret_writes_no_private_file() {
    let mut game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    let made = game.sample_ship(&world, 0);
    let ship = world.grids_mut().create(made);
    let format = game.ship_format(&world);
    let mut files = Ordered::default();
    world.park_ship(ship, false, &mut files, &format).unwrap();
    assert_eq!(*files.written.lock().unwrap(), ["ship"]);
    let _ = &mut game;
}
