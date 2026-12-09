//! Ships of the lightest and the heaviest blocks a generated material can make (20 and 38,600 kilograms a voxel, `docs/specs/procedural-materials-spec.md`, section 10):
//! the bodies stay steady with them in one ship, on top of one another and joined.

mod common;

use common::docking::{PLAIN, Placed, make, stone};
use common::joints::{ball_end_toward, joint_block, until_coupled, world_of};
use common::{
    FLOOR, Scene, changed_package, flat_floor, length, minus, pose_at, ship_id, ship_voxels,
    tick_and_follow,
};
use voxel_space::{FaceDirection, GravitySettings};
use voxunami_cave::content::CaveContent;
use voxunami_cave::materials::properties::{HIGHEST_DENSITY, LOWEST_DENSITY};

fn dirt() -> u32 {
    CaveContent::new().blocks.dirt
}

/// Makes stone as heavy as the heaviest material and dirt as light as the lightest, in the package the server's rules read.
fn heavy_stone_and_light_dirt(scene: &mut Scene) {
    scene
        .package
        .replace(changed_package(|name, definition| {
            let density = match name {
                "base_blocks:stone" => HIGHEST_DENSITY,
                "base_blocks:dirt" => LOWEST_DENSITY,
                _ => return,
            };
            definition.set_property_value(
                "engine:density".parse().unwrap(),
                None,
                i64::from(density),
            );
        }))
        .unwrap();
}

/// The blocks of a box of voxels from `from` to under `to`.
fn filled(block: u32, from: [i128; 3], to: [i128; 3]) -> Vec<Placed> {
    let mut blocks = Vec::new();
    for x in from[0]..to[0] {
        for y in from[1]..to[1] {
            for z in from[2]..to[2] {
                blocks.push(([x, y, z], block, PLAIN));
            }
        }
    }
    blocks
}

fn mass(scene: &Scene, number: u64) -> f64 {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(number))
        .unwrap()
        .mass
}

/// How fast a ship goes and turns.
fn speeds(scene: &Scene, number: u64) -> (f64, f64) {
    let world = scene.rig.server.world();
    let ship = world.grids().get(ship_id(number)).unwrap();
    (length(ship.linear_velocity), length(ship.angular_velocity))
}

/// Ticks `ticks` times, checking at each that every one of `ships` is somewhere and goes no faster than `limit` voxels a second.
fn run_within(scene: &mut Scene, ticks: usize, ships: &[u64], limit: f64) {
    for tick in 0..ticks {
        scene.ticks(1);
        for &number in ships {
            let (speed, spin) = speeds(scene, number);
            let place = ship_voxels(scene, number);
            assert!(
                place.iter().all(|part| part.is_finite()) && speed <= limit && spin <= limit,
                "tick {tick}: ship {number} at {place:?}, going {speed}, turning {spin}"
            );
        }
    }
}

/// Checks that `ships` are at rest: hardly moving, and in a hundred ticks more no further than a hundredth of a voxel.
fn assert_at_rest(scene: &mut Scene, ships: &[u64]) {
    let before: Vec<[f64; 3]> = ships.iter().map(|&n| ship_voxels(scene, n)).collect();
    scene.ticks(100);
    for (&number, before) in ships.iter().zip(before) {
        let (speed, spin) = speeds(scene, number);
        let moved = length(minus(ship_voxels(scene, number), before));
        assert!(
            speed < 0.05 && spin < 0.05 && moved < 0.01,
            "ship {number}: going {speed}, turning {spin}, moved {moved}"
        );
    }
}

#[test]
fn a_ship_of_a_heavy_end_and_a_long_light_one_falls_and_comes_to_rest() {
    common::nothing_breaks();
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    heavy_stone_and_light_dirt(&mut scene);
    let mut blocks = filled(stone(), [0, 0, 0], [3, 3, 3]);
    blocks.extend(filled(dirt(), [3, 0, 1], [15, 1, 2]));
    make(&mut scene, pose_at(20.0, FLOOR + 4.0, 20.0), false, blocks);
    scene.ticks(1);
    assert_eq!(
        mass(&scene, 0),
        27.0 * f64::from(HIGHEST_DENSITY) + 12.0 * f64::from(LOWEST_DENSITY)
    );
    run_within(&mut scene, 400, &[0], 30.0);
    assert_at_rest(&mut scene, &[0]);
    let height = ship_voxels(&scene, 0)[1];
    assert!((FLOOR - 0.5..FLOOR + 0.5).contains(&height), "{height}");
}

#[test]
fn a_heavy_ship_that_falls_on_a_light_one_lying_on_the_ground_settles_without_throwing_it() {
    common::nothing_breaks();
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    heavy_stone_and_light_dirt(&mut scene);
    // A raft of the lightest, and a cube of the heaviest dropped on its middle: over 1,400 times the weight of the whole raft.
    make(
        &mut scene,
        pose_at(26.0, FLOOR + 0.1, 26.0),
        false,
        filled(dirt(), [0, 0, 0], [6, 1, 6]),
    );
    scene.ticks(60);
    make(
        &mut scene,
        pose_at(27.5, FLOOR + 6.0, 27.5),
        false,
        filled(stone(), [0, 0, 0], [3, 3, 3]),
    );
    run_within(&mut scene, 500, &[0, 1], 30.0);
    assert_at_rest(&mut scene, &[0, 1]);
    let (raft, cube) = (ship_voxels(&scene, 0), ship_voxels(&scene, 1));
    // So great a weight on so little presses in: measured, the raft 0.08 of a voxel into the floor and the cube 0.13 into the raft (both under 0.001 when the two are of
    // one density), and the raft pushed 0.3 aside. Bounded here at about twice that.
    let (pressed_into_the_floor, pressed_into_the_raft) =
        (FLOOR - raft[1], raft[1] + 1.0 - cube[1]);
    assert!((-0.01..0.16).contains(&pressed_into_the_floor), "{raft:?}");
    assert!(
        (-0.01..0.26).contains(&pressed_into_the_raft),
        "{raft:?} {cube:?}"
    );
    assert!(
        length(minus(raft, [26.0, raft[1], 26.0])) < 0.7,
        "the raft was thrown: {raft:?}"
    );
}

#[test]
fn a_car_of_the_lightest_joined_to_one_of_the_heaviest_stays_joined_while_it_swings() {
    let (mut scene, report) = Scene::reporting();
    flat_floor(&mut scene);
    let mut player = scene.rig.join([22.0, FLOOR + 5.0, 30.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    scene.run(|world| {
        world.set_gravity_settings(GravitySettings {
            base: [0.0; 3],
            ..GravitySettings::default()
        });
    });
    heavy_stone_and_light_dirt(&mut scene);
    let mut heavy = filled(stone(), [0, 0, 0], [3, 1, 1]);
    heavy.push((
        [3, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::PositiveX),
    ));
    let mut light = vec![(
        [0, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::NegativeX),
    )];
    light.extend(filled(dirt(), [1, 0, 0], [4, 1, 1]));
    make(&mut scene, pose_at(20.0, FLOOR + 10.0, 20.0), false, heavy);
    make(&mut scene, pose_at(27.0, FLOOR + 10.0, 20.0), false, light);
    let report: common::joints::Report = Box::new(report);
    until_coupled(&mut scene, &mut player, &report, 1, 600);
    tick_and_follow(&mut scene, &mut player, 20);
    assert!(mass(&scene, 0) > 100.0 * mass(&scene, 1));
    // The light car is set swinging hard, and the heavy one is given a shove.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(1), [0.0; 3], [0.0, 3.0, 2.0])
            .unwrap();
        world
            .set_grid_velocity(ship_id(0), [0.0, 0.0, 1.0], [0.0; 3])
            .unwrap();
    });
    let mut worst: f64 = 0.0;
    for _ in 0..300 {
        tick_and_follow(&mut scene, &mut player, 1);
        let gap = length(minus(
            world_of(&scene, ship_id(0), [4.0, 0.5, 0.5]),
            world_of(&scene, ship_id(1), [0.0, 0.5, 0.5]),
        ));
        worst = worst.max(gap);
        for number in [0, 1] {
            let (speed, spin) = speeds(&scene, number);
            assert!(
                speed < 20.0 && spin < 20.0,
                "ship {number}: going {speed}, turning {spin}"
            );
        }
    }
    assert!(worst < 0.1, "the ends came {worst} m apart");
}
