//! Blocks that bounce (`engine:restitution`): ships and the ground bounce by the blocks they are made of, in a server that reads them from the package of its rules.

mod common;

use common::docking::{PLAIN, Placed, make, make_going};
use common::{FLOOR, Scene, changed_package, flat_floor, pose_at, ship_id};
use voxunami_cave::content::CaveContent;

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
