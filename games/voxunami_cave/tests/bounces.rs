//! Blocks that bounce (`engine:restitution`): ships and the ground bounce by the blocks they are made of, in a server that reads them from the package of its rules.

mod common;

use std::collections::BTreeMap;

use game_shell::GameContent;
use namespaced_id::NamespacedId;
use secret_derivation::WorldSecret;
use server::GridView;

use common::docking::{PLAIN, Placed, make, make_going};
use common::{FLOOR, SEED, Scene, changed_package, flat_floor, pose_at, ship_id};
use voxunami_cave::content::CaveContent;
use voxunami_cave::materials::properties::MaterialProperties;
use world_storage::MaterialOrigin;

fn dirt() -> u32 {
    CaveContent::new().blocks.dirt
}

/// Gives the named blocks a restitution, in thousandths, in the package the server's rules read.
fn bounces(scene: &mut Scene, of: &'static [(&'static str, u16)]) {
    scene
        .package
        .replace(changed_package(move |name, definition| {
            if let Some(&(_, restitution)) = of.iter().find(|(known, _)| *known == name) {
                definition.set_property_value(
                    "engine:restitution".parse().unwrap(),
                    None,
                    i64::from(restitution),
                );
            }
        }))
        .unwrap();
}

/// A flat ship of dirt, 4 by 1 by 4.
fn plate() -> Vec<Placed> {
    (0..4)
        .flat_map(|x| (0..4).map(move |z| ([x, 0, z], dirt(), PLAIN)))
        .collect()
}

/// Sets a ship of dirt going down at 20 a little above the floor, and returns how much of that speed it has going up at the most in the next second.
fn rebound(scene: &mut Scene) -> f64 {
    make_going(
        scene,
        pose_at(34.0, FLOOR + 0.3, 40.0),
        plate(),
        [0.0, -20.0, 0.0],
    );
    let mut highest: f64 = 0.0;
    for _ in 0..20 {
        scene.ticks(1);
        let speed = scene
            .rig
            .server
            .world()
            .grids()
            .get(ship_id(0))
            .unwrap()
            .linear_velocity[1];
        highest = highest.max(speed);
    }
    highest / 20.3
}

#[test]
fn a_ship_of_ordinary_blocks_does_not_bounce() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    assert!(rebound(&mut scene) < 0.02);
}

#[test]
fn a_ship_of_blocks_that_bounce_bounces_on_stone() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    bounces(&mut scene, &[("base_blocks:dirt", 600)]);
    let ratio = rebound(&mut scene);
    assert!((0.55..=0.62).contains(&ratio), "{ratio}");
}

#[test]
fn a_floor_of_blocks_that_bounce_bounces_an_ordinary_ship() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    bounces(&mut scene, &[("base_blocks:stone", 800)]);
    let ratio = rebound(&mut scene);
    assert!((0.75..=0.82).contains(&ratio), "{ratio}");
}

#[test]
fn a_package_that_makes_a_block_bounce_changes_a_ship_that_is_there() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    make(&mut scene, pose_at(34.0, FLOOR + 0.3, 40.0), false, plate());
    scene.ticks(60);
    bounces(&mut scene, &[("base_blocks:dirt", 900)]);
    scene.ticks(5);
    // Driven into the floor it lies on.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(0), [0.0, -20.0, 0.0], [0.0; 3])
            .unwrap();
    });
    let mut highest: f64 = 0.0;
    for _ in 0..20 {
        scene.ticks(1);
        highest = highest.max(
            scene
                .rig
                .server
                .world()
                .grids()
                .get(ship_id(0))
                .unwrap()
                .linear_velocity[1],
        );
    }
    assert!((15.0..=19.0).contains(&highest), "{highest}");
}

/// A server whose world holds the record of a planet's material that its secret draws a rebound of 0.8 or more for (as if a player had mined it), and the number of its
/// block. (The rebound is one only the server has, as for every material: nothing here is set by hand.)
fn scene_with_a_lively_material() -> (Scene, u32) {
    let mut content = CaveContent::new();
    let planet: NamespacedId = "voxunami_cave:planet".parse().unwrap();
    let generator = voxunami_cave::materials::generator();
    // The first of a row of secrets that makes the planet's first material lively.
    let secret = (0_u32..)
        .map(|number| {
            let mut bytes = [77; 32];
            bytes[..4].copy_from_slice(&number.to_le_bytes());
            bytes
        })
        .find(|&bytes| {
            let keys = WorldSecret::from_bytes(bytes).material_keys();
            let material = keys.material_id(&generator.name, &planet, 0);
            MaterialProperties::drawn(&keys.material_draws(&material)).restitution >= 800
        })
        .unwrap();
    let mut world = content.new_overworld_world(SEED);
    let private = world
        .private_world_or_start(|| WorldSecret::from_bytes(secret))
        .unwrap();
    private.pin_generator(&planet, &generator);
    let origin = MaterialOrigin { planet, slot: 0 };
    let material = private.record(&origin, &BTreeMap::new()).unwrap();
    game_shell::place_planet_materials(&mut content, &mut world).unwrap();
    let number = content.package_data().raw_of(&material).unwrap();
    let mut scene = Scene::in_this_world(content, world);
    flat_floor(&mut scene);
    (scene, number)
}

/// The fastest a ship goes down and then the fastest it goes up afterwards, over `ticks` ticks.
fn fall_and_rise(scene: &mut Scene, ship: voxel_space::GridId, ticks: usize) -> (f64, f64) {
    let (mut down, mut up): (f64, f64) = (0.0, 0.0);
    for _ in 0..ticks {
        scene.ticks(1);
        let speed = scene
            .rig
            .server
            .world()
            .grids()
            .get(ship)
            .unwrap()
            .linear_velocity[1];
        down = down.max(-speed);
        if down > 5.0 {
            up = up.max(speed);
        }
    }
    (down, up)
}

#[test]
fn a_ship_of_a_material_that_rebounds_bounces_in_a_running_server() {
    let (mut scene, number) = scene_with_a_lively_material();
    let blocks = (0..4)
        .flat_map(|x| (0..4).map(move |z| ([x, 0, z], number, PLAIN)))
        .collect();
    make(&mut scene, pose_at(34.0, FLOOR + 20.0, 40.0), false, blocks);
    let (down, up) = fall_and_rise(&mut scene, ship_id(0), 80);
    assert!(up > 0.85 * down, "down {down}, up {up}");
}

#[test]
fn a_piece_broken_off_a_ship_of_a_material_that_rebounds_bounces() {
    let (mut scene, number) = scene_with_a_lively_material();
    // Two plates joined by one block, held in the air.
    let blocks = (0..9)
        .flat_map(|x| (0..4).map(move |z| ([x, 0, z], number, PLAIN)))
        .filter(|([x, _, z], _, _)| *x != 4 || *z == 0)
        .collect();
    make(&mut scene, pose_at(30.0, FLOOR + 20.0, 40.0), true, blocks);
    scene.ticks(5);
    let channel = CaveContent::new().block_channel();
    scene.run(move |world| {
        let mut view = world.grid(ship_id(0)).unwrap();
        view.set(channel, voxel_space::VoxelCoordinate::new(4, 0, 0), 0)
            .unwrap();
    });
    scene.ticks(3);
    let ships: Vec<_> = scene
        .rig
        .server
        .world()
        .grids()
        .iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ships.len(), 2, "the ship is in two: {ships:?}");
    scene.run(move |world| {
        for id in ships {
            world.set_grid_held(id, false).unwrap();
        }
    });
    let (down, up) = fall_and_rise(&mut scene, ship_id(1), 80);
    assert!(up > 0.85 * down, "down {down}, up {up}");
}
