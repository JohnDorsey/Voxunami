//! Blocks that grip differently (`engine:friction`): ships and the ground rub by the blocks they are made of, in a server that reads them from the package of its rules.

mod common;

use common::docking::{PLAIN, Placed, a_planet_under_the_patch, make, make_going};
use common::{FLOOR, Scene, changed_package, flat_floor, length, minus, pose_at, ship_voxels};
use voxunami_cave::content::CaveContent;

const SPEED: f64 = 5.0;
const GRAVITY: f64 = 5.0;
/// Inside one brick of the floor, with room along x to slide in it.
const START: [f64; 3] = [34.0, FLOOR, 40.0];

fn dirt() -> u32 {
    CaveContent::new().blocks.dirt
}

/// Gives the named blocks a friction, in thousandths, in the package the server's rules read.
fn grips(scene: &mut Scene, of: &'static [(&'static str, u16)]) {
    scene
        .package
        .replace(changed_package(move |name, definition| {
            if let Some(&(_, friction)) = of.iter().find(|(known, _)| *known == name) {
                definition.set_property_value(
                    "engine:friction".parse().unwrap(),
                    None,
                    i64::from(friction),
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

/// Sets a ship of `blocks` sliding on the floor and returns how far it goes before it stops.
fn slide(scene: &mut Scene, blocks: Vec<Placed>) -> f64 {
    make_going(
        scene,
        pose_at(START[0], START[1], START[2]),
        blocks,
        [SPEED, 0.0, 0.0],
    );
    scene.ticks(300);
    let rest = ship_voxels(scene, 0);
    scene.ticks(20);
    assert!(
        length(minus(ship_voxels(scene, 0), rest)) < 0.01,
        "still going"
    );
    rest[0] - START[0]
}

#[track_caller]
fn assert_slid(distance: f64, coefficient: f64) {
    let wanted = SPEED * SPEED / (2.0 * coefficient * GRAVITY);
    // (A ship is set going a little above where it comes to lie and its blocks are made over ticks: a looser bound than the physics' own tests.)
    assert!(
        (distance - wanted).abs() < 0.08 * wanted,
        "slid {distance}, where a coefficient of {coefficient} gives {wanted}"
    );
}

#[test]
fn a_ship_of_ordinary_blocks_slides_as_it_always_did() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    assert_slid(slide(&mut scene, plate()), 0.55);
}

#[test]
fn a_ship_of_blocks_that_grip_little_slides_far() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    grips(&mut scene, &[("base_blocks:dirt", 100)]);
    assert_slid(slide(&mut scene, plate()), (0.1_f64 * 0.5).sqrt());
}

#[test]
fn a_ground_of_blocks_that_grip_little_lets_an_ordinary_ship_slide_far() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    grips(&mut scene, &[("base_blocks:stone", 100)]);
    assert_slid(slide(&mut scene, plate()), (0.6_f64 * 0.1).sqrt());
}

#[test]
fn the_blocks_of_one_ship_that_grip_differently_each_count() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    grips(
        &mut scene,
        &[("base_blocks:dirt", 100), ("base_blocks:stone", 1500)],
    );
    // The floor is stone too, so the halves of the bottom rub on it with the square roots of 0.1 and 1.5 times 1.5.
    let stone = CaveContent::new().blocks.stone;
    let halves = plate()
        .into_iter()
        .map(|(place, block, look)| (place, if place[2] < 2 { block } else { stone }, look))
        .collect();
    assert_slid(
        slide(&mut scene, halves),
        ((0.1_f64 * 1.5).sqrt() + 1.5) / 2.0,
    );
}

#[test]
fn a_package_that_changes_how_a_block_grips_changes_a_ship_that_is_there() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    make_going(
        &mut scene,
        pose_at(START[0], START[1], START[2]),
        plate(),
        [0.0; 3],
    );
    scene.ticks(100);
    grips(&mut scene, &[("base_blocks:dirt", 100)]);
    scene.ticks(5);
    scene.run(|world| {
        world
            .set_grid_velocity(common::ship_id(0), [SPEED, 0.0, 0.0], [0.0; 3])
            .unwrap();
    });
    scene.ticks(300);
    let at = ship_voxels(&scene, 0);
    assert_slid(at[0] - START[0], (0.1_f64 * 0.5).sqrt());
}

/// How fast along x a ship of stone that lies on the ground of a planet goes a quarter of a second after it is set going at 3, with the ground's blocks as `of` says.
fn speed_on_a_planet(of: &'static [(&'static str, u16)]) -> f64 {
    let mut scene = Scene::new();
    a_planet_under_the_patch(&mut scene);
    grips(&mut scene, of);
    let stone = CaveContent::new().blocks.stone;
    make(
        &mut scene,
        pose_at(0.0, 399.05, 5.0),
        false,
        (0..3)
            .flat_map(|x| (0..3).map(move |z| ([x, 0, z], stone, PLAIN)))
            .collect(),
    );
    scene.ticks(100);
    scene.run(|world| {
        world
            .set_grid_velocity(common::ship_id(1), [3.0, 0.0, 0.0], [0.0; 3])
            .unwrap();
    });
    // (Five ticks in all with the one that sets it going.)
    scene.ticks(4);
    let ship = scene
        .rig
        .server
        .world()
        .grids()
        .get(common::ship_id(1))
        .unwrap();
    ship.linear_velocity[0]
}

#[test]
fn the_blocks_of_a_planets_ground_grip_as_they_say_too() {
    // The pull is 10: a quarter of a second takes 2.5 times the coefficient off the speed.
    let ordinary = speed_on_a_planet(&[]);
    let slippery = speed_on_a_planet(&[("base_blocks:grass", 50), ("base_blocks:dirt", 50)]);
    assert!((ordinary - (3.0 - 2.5 * 0.6)).abs() < 0.1, "{ordinary}");
    assert!(
        (slippery - (3.0 - 2.5 * (0.6_f64 * 0.05).sqrt())).abs() < 0.1,
        "{slippery}"
    );
}
