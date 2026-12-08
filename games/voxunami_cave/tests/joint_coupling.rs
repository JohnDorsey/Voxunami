//! Coupling in Cave (step 3 of `docs/decisions/joints-and-cars.md`): ships with dev ball joints are drawn together by their joint ends, coupled when the ends are together, in
//! line and slow, held together by a ball joint, and let go when an end is gone. The group moving between frames (4a) and being kept by the lifecycle as one (4b: frozen, put in files and brought in together) is here too. What is not: rails,
//! docks and splits under joints, saving (steps 4c and 4d).

mod common;

use common::docking::{PLAIN, Placed, make, make_going, stones};
use common::joints::{ball_end_toward, joint_block};
use std::sync::{Arc, Mutex};

use common::{Scene, ship_id, tick_and_follow};
use server::{GridView, ShipSettings};
use voxel_space::{
    BrickCoordinate, FaceDirection, GravitySettings, GridId, GridPose, Orientation,
    VoxelCoordinate, WorldPosition,
};
use voxunami_cave::content::CaveContent;

type Vec3 = [f64; 3];

fn pose(x: f64, y: f64, z: f64) -> GridPose {
    GridPose::new(
        WorldPosition::new(BrickCoordinate::ORIGIN, [x, y, z]),
        Orientation::IDENTITY,
    )
}

/// No gravity: cars hang in the air where they are put, and the only forces are the joint ends'.
fn weightless(scene: &mut Scene) {
    scene.run(|world| {
        world.set_gravity_settings(GravitySettings {
            base: [0.0; 3],
            ..GravitySettings::default()
        });
    });
}

/// A car of `stones` stones in a row along x, with a dev ball joint after them whose ball end looks east. Its pivot is at x = `stones + 1`, in the middle of the face.
fn east_car(stones_count: i128) -> Vec<Placed> {
    let mut blocks = stones(0, stones_count);
    blocks.push((
        [stones_count, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::PositiveX),
    ));
    blocks
}

/// A car with a dev ball joint before `stones` stones in a row along x, whose ball end looks west. Its pivot is at x = 0.
fn west_car(stones_count: i128) -> Vec<Placed> {
    let mut blocks = vec![(
        [0, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::NegativeX),
    )];
    blocks.extend(stones(1, stones_count + 1));
    blocks
}

/// The place of the middle of a face of a car's voxel, in voxels from the world's origin, with the car where the world has it.
fn world_of(scene: &Scene, id: GridId, local: Vec3) -> Vec3 {
    let ship = scene.rig.server.world().grids().get(id).unwrap();
    let rotation = ship.pose.rotation_matrix();
    let origin = ship
        .pose
        .position
        .relative_to(WorldPosition::from_voxels([0.0; 3]));
    [0, 1, 2].map(|axis| {
        origin[axis]
            + (0..3)
                .map(|column| rotation[axis][column] * local[column])
                .sum::<f64>()
    })
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// How far apart the two pivots (a local place in each car) are, in metres.
fn pivot_gap(scene: &Scene, first: (GridId, Vec3), second: (GridId, Vec3)) -> f64 {
    length(minus(
        world_of(scene, first.0, first.1),
        world_of(scene, second.0, second.1),
    ))
}

/// The velocity of a place in a car (its centre of mass' velocity and what its turning adds), in metres a second.
fn velocity_at(scene: &Scene, id: GridId, local: Vec3) -> Vec3 {
    let ship = scene.rig.server.world().grids().get(id).unwrap();
    let centre = world_of(scene, id, ship.centre_of_mass);
    let arm = minus(world_of(scene, id, local), centre);
    let spun = cross(ship.angular_velocity, arm);
    [0, 1, 2].map(|axis| ship.linear_velocity[axis] + spun[axis])
}

/// The momentum of some cars, in kilogram metres a second.
fn momentum_of(scene: &Scene, ids: &[GridId]) -> Vec3 {
    let mut total = [0.0; 3];
    for id in ids {
        let ship = scene.rig.server.world().grids().get(*id).unwrap();
        for (sum, speed) in total.iter_mut().zip(ship.linear_velocity) {
            *sum += ship.mass * speed;
        }
    }
    total
}

/// Two cars on a line (an east car and a west car) with their pivots `distance` metres apart, the first at rest and the second going at `velocity`, in a world without weight.
/// Returns the scene, the report, and the two cars' pivots (each a local place) for measuring.
fn two_cars_going(
    distance: f64,
    east_stones: i128,
    west_stones: i128,
    velocity: Vec3,
) -> (
    Scene,
    impl Fn() -> grid_bodies::BodiesReport,
    (GridId, Vec3),
    (GridId, Vec3),
) {
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    make(
        &mut scene,
        pose(20.0, 230.0, 20.0),
        false,
        east_car(east_stones),
    );
    make_going(
        &mut scene,
        pose(20.0 + east_stones as f64 + 1.0 + distance, 230.0, 20.0),
        west_car(west_stones),
        velocity,
    );
    (
        scene,
        report,
        (ship_id(0), [east_stones as f64 + 1.0, 0.5, 0.5]),
        (ship_id(1), [0.0, 0.5, 0.5]),
    )
}

/// Two cars at rest (see [`two_cars_going`]).
fn two_cars(
    distance: f64,
    east_stones: i128,
    west_stones: i128,
) -> (
    Scene,
    impl Fn() -> grid_bodies::BodiesReport,
    (GridId, Vec3),
    (GridId, Vec3),
) {
    two_cars_going(distance, east_stones, west_stones, [0.0; 3])
}

/// Ticks until two cars are coupled (the report says so) or `limit` ticks have gone. How many ticks.
fn until_coupled(
    scene: &mut Scene,
    report: &impl Fn() -> grid_bodies::BodiesReport,
    limit: usize,
) -> usize {
    let mut ticks = 0;
    while report().couplings == 0 && ticks < limit {
        scene.ticks(1);
        ticks += 1;
    }
    ticks
}

#[test]
fn two_cars_with_joint_ends_facing_each_other_are_pulled_together_and_coupled_and_stay_so() {
    let (mut scene, report, first, second) = two_cars(3.0, 3, 3);
    let masses: Vec<f64> = [first.0, second.0]
        .iter()
        .map(|id| scene.rig.server.world().grids().get(*id).unwrap().mass)
        .collect();
    let ticks = until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1, "after {ticks} ticks");
    assert_eq!(report().couplings_made, 1);
    // Coupled slowly: the ends were this fast against each other when the joint was made (the speeds are those of the tick before, which the rule was given).
    let speed = length(minus(
        velocity_at(&scene, second.0, second.1),
        velocity_at(&scene, first.0, first.1),
    ));
    assert!(speed < 1.0, "{speed} m/s after {ticks} ticks");
    // The ends are together, and stay so: the joint is the thing holding them now.
    scene.ticks(200);
    assert_eq!(report().couplings, 1);
    assert_eq!(report().couplings_made, 1, "it was made once and kept");
    let gap = pivot_gap(&scene, first, second);
    assert!(gap < 0.005, "{gap} m");
    // The pull gave each car the same force the other way: the cars had no momentum, and have none, whatever they weigh.
    let momentum = momentum_of(&scene, &[first.0, second.0]);
    let scale = masses.iter().sum::<f64>();
    assert!(
        length(momentum) / scale < 1e-6,
        "{momentum:?} for {masses:?}"
    );
}

#[test]
fn a_car_ten_times_heavier_than_the_other_and_one_that_is_held_are_coupled_just_the_same() {
    for (east_stones, west_stones, held) in [(3, 30, false), (30, 3, false), (3, 3, true)] {
        let (mut scene, report) = Scene::reporting();
        weightless(&mut scene);
        make(
            &mut scene,
            pose(20.0, 230.0, 20.0),
            held,
            east_car(east_stones),
        );
        make(
            &mut scene,
            pose(20.0 + east_stones as f64 + 1.0 + 4.0, 230.0, 20.0),
            false,
            west_car(west_stones),
        );
        let first = (ship_id(0), [east_stones as f64 + 1.0, 0.5, 0.5]);
        let second = (ship_id(1), [0.0, 0.5, 0.5]);
        let before = world_of(&scene, first.0, first.1);
        let ticks = until_coupled(&mut scene, &report, 600);
        assert_eq!(
            report().couplings,
            1,
            "{east_stones} and {west_stones} stones, held {held}: {ticks} ticks"
        );
        scene.ticks(100);
        let gap = pivot_gap(&scene, first, second);
        assert!(gap < 0.005, "{east_stones} {west_stones}: {gap} m");
        if held {
            // A car that is held does not move: the other came to it.
            assert_eq!(world_of(&scene, first.0, first.1), before);
        }
    }
}

#[test]
fn ends_that_face_the_same_way_or_are_out_of_range_neither_pull_nor_couple() {
    // Out of range: 7 metres between the pivots, the range is 6.
    let (mut scene, report, first, second) = two_cars(7.0, 3, 3);
    scene.ticks(100);
    assert_eq!(report().couplings, 0);
    assert_eq!(pivot_gap(&scene, first, second), 7.0, "not pulled at all");

    // Facing the same way: two east cars in a row, the second's end looking away from the first's.
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    make(&mut scene, pose(20.0, 230.0, 20.0), false, east_car(3));
    make(&mut scene, pose(28.0, 230.0, 20.0), false, east_car(3));
    scene.ticks(100);
    assert_eq!(report().couplings, 0);
    for id in [ship_id(0), ship_id(1)] {
        let speed = length(
            scene
                .rig
                .server
                .world()
                .grids()
                .get(id)
                .unwrap()
                .linear_velocity,
        );
        assert_eq!(speed, 0.0, "nothing pulled {id:?}");
    }
}

#[test]
fn ends_are_never_coupled_while_they_go_past_each_other_faster_than_a_metre_a_second() {
    // At one place, and the second car going sideways at 3 metres a second against the first (too fast; the limit is one).
    let (mut scene, report, first, second) = two_cars_going(0.0, 3, 3, [0.0, 3.0, 0.0]);
    assert_eq!(
        report().couplings,
        0,
        "not in the tick they are made in, at 3 m/s"
    );
    // The pull takes the speed off (it slows the ends against each other as well as drawing them in), and they are coupled once they are slow enough: the speed they had
    // when the coupling was made, which is what the rule was given, is the one the world had at the start of that tick.
    let mut ticks = 0;
    loop {
        let before = length(minus(
            velocity_at(&scene, second.0, second.1),
            velocity_at(&scene, first.0, first.1),
        ));
        scene.ticks(1);
        ticks += 1;
        if report().couplings == 1 {
            assert!(
                before <= 1.0,
                "coupled going {before} m/s after {ticks} ticks"
            );
            break;
        }
        assert!(ticks < 300, "never coupled; going {before} m/s");
    }
    let gap = pivot_gap(&scene, first, second);
    assert!(gap < 0.3, "{gap} m");
}

#[test]
fn a_coupled_pair_swings_about_its_ball_and_keeps_its_momentum_and_its_ends_together() {
    let (mut scene, report, first, second) = two_cars(3.0, 3, 3);
    until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1);
    scene.ticks(60);
    let before = momentum_of(&scene, &[first.0, second.0]);
    // Push the second car sideways (a command: a velocity it did not have) and watch the pair swing for ten seconds.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(1), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    let mass_second = scene.rig.server.world().grids().get(second.0).unwrap().mass;
    let pushed = momentum_of(&scene, &[first.0, second.0]);
    let mut worst: f64 = 0.0;
    for _ in 0..200 {
        scene.ticks(1);
        worst = worst.max(pivot_gap(&scene, first, second));
    }
    assert_eq!(report().couplings, 1, "it is not broken by the swing");
    assert!(worst < 0.02, "the ends came {worst} m apart");
    // The command added mass x 2 to the momentum, and then nothing did: the joint conserves it to rounding.
    let after = momentum_of(&scene, &[first.0, second.0]);
    let change = minus(pushed, before);
    assert!((change[1] - mass_second * 2.0).abs() < 1e-3, "{change:?}");
    assert!(
        length(minus(after, pushed)) / mass_second < 1e-4,
        "{after:?} from {pushed:?}"
    );
}

#[test]
fn a_coupled_pair_drifting_slowly_does_not_fall_asleep_and_stop() {
    // A mechanism that stops because its cars fell asleep works differently from one that does not (`decisions/joints-and-cars.md`, "Promises", answer 10). A pair that is
    // not coupled and goes this slowly (5 centimetres a second) is put to sleep by the bodies after a couple of seconds, and stops dead; a coupled pair may not sleep.
    let (mut scene, report, first, second) = two_cars(3.0, 3, 3);
    until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1);
    scene.ticks(20);
    scene.run(|world| {
        for id in [ship_id(0), ship_id(1)] {
            world
                .set_grid_velocity(id, [0.0, 0.05, 0.0], [0.0; 3])
                .unwrap();
        }
    });
    let started = world_of(&scene, first.0, first.1)[1];
    scene.ticks(200);
    let travelled = world_of(&scene, first.0, first.1)[1] - started;
    assert!(
        (travelled - 0.05 * 10.0).abs() < 0.02,
        "went {travelled} m in ten seconds at 5 cm/s"
    );
    for id in [first.0, second.0] {
        let speed = length(
            scene
                .rig
                .server
                .world()
                .grids()
                .get(id)
                .unwrap()
                .linear_velocity,
        );
        assert!((speed - 0.05).abs() < 1e-3, "{id:?} went on at {speed} m/s");
    }
    // The same two cars, not coupled (the ends facing away), used to stop (Rapier put a car of stone going slower than 0.1 m/s to sleep, and took its speed); since the rule
    // that a body sleeps only while it touches something (2026-11-11) they go on too, and the coupling is no longer what keeps them awake in space.
    let (mut loose, _) = Scene::reporting();
    weightless(&mut loose);
    make(&mut loose, pose(20.0, 230.0, 20.0), false, stones(0, 3));
    loose.run(|world| {
        world
            .set_grid_velocity(ship_id(0), [0.0, 0.05, 0.0], [0.0; 3])
            .unwrap();
    });
    loose.ticks(200);
    let speed = length(
        loose
            .rig
            .server
            .world()
            .grids()
            .get(ship_id(0))
            .unwrap()
            .linear_velocity,
    );
    assert!(
        (speed - 0.05).abs() < 1e-3,
        "a car of stone on its own goes on at {speed} m/s, as it touches nothing"
    );
}

/// Moves cars by `by` voxels along x in one tick, as a command does (they are put there; nothing moves them there).
fn move_cars(scene: &mut Scene, ids: [GridId; 2], by: f64) {
    scene.run(move |world| {
        for id in ids {
            let mut moved = world.data().grids().get(id).unwrap().pose;
            moved.position = moved.position.translated([by, 0.0, 0.0]);
            world.set_grid_pose(id, moved).unwrap();
        }
    });
}

#[test]
fn a_coupled_pair_that_the_edge_of_a_frame_runs_between_goes_to_another_frame_whole_and_is_coupled_still()
 {
    // A frame is a place: a ship twice as far from its origin as a ship may be (32 kilometres) is taken out of it and put in another. A coupled car cannot be left behind by that,
    // or the joint dies with its body: the cars of a group are always in one frame, so the whole group goes.
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    // A ship that is held and stays: the frame of the place the pair starts in is its frame, and the origin of it.
    make(&mut scene, pose(20.0, 1000.0, 20.0), true, stones(0, 1));
    make(&mut scene, pose(100.0, 1000.0, 20.0), false, east_car(3));
    make(&mut scene, pose(107.0, 1000.0, 20.0), false, west_car(3));
    until_coupled(&mut scene, &report, 400);
    scene.ticks(20);
    assert_eq!(report().couplings, 1);
    // (Since step 4c-5-2 the pair is alone whatever is near it, so it has the frame of its own that a group that is alone has, and the held ship the other: the pair's frame is a
    // place too, and the edge of it runs between the cars in the same way. Before it, the held ship was near and the pair was in its frame.)
    assert_eq!(report().frames, 2, "the held ship's, and the pair's own");
    assert_eq!(
        report().couplings_moved,
        1,
        "the pair was coupled in the frame everything is in, and went whole to the frame of its own as it was alone"
    );
    // Put the pair so that the edge of the frame is between its two cars: the east one (the lower in x) just inside, the west one, four metres on, just outside. (A brick is 32
    // voxels, and a ship whose brick is more than 1,000 bricks from the origin of its frame is out of it.)
    let first = (ship_id(1), [4.0, 0.5, 0.5]);
    let second = (ship_id(2), [0.0, 0.5, 0.5]);
    let east_now = world_of(&scene, first.0, [0.0; 3])[0];
    // (The frame of the pair is made where the pair is, and its origin is the brick of the first car: brick 3. Its edge is a thousand bricks on, a brick later than the held
    // ship's was, which had the origin 0.)
    let by = 32_125.0 - east_now;
    move_cars(&mut scene, [first.0, second.0], by);
    scene.ticks(3);
    assert_eq!(report().couplings, 1, "still coupled");
    assert_eq!(
        report().couplings_made,
        1,
        "the joint was made again, not the coupling"
    );
    assert_eq!(report().couplings_moved, 2);
    assert_eq!(report().frames, 2, "the held ship's, and one for the pair");
    scene.ticks(60);
    assert_eq!(report().couplings, 1);
    let gap = pivot_gap(&scene, first, second);
    assert!(gap < 0.005, "{gap} m");
    // And it is a working joint in its new frame: pushed, the pair swings and keeps its ends together.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(2), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    let mut worst: f64 = 0.0;
    for _ in 0..100 {
        scene.ticks(1);
        worst = worst.max(pivot_gap(&scene, first, second));
    }
    assert!(worst < 0.02, "{worst} m");
    assert_eq!(report().couplings, 1);
}

#[test]
fn ends_that_are_near_enough_but_do_not_fit_are_not_coupled_as_a_second_joint() {
    // The first car has two ends 5 voxels apart. The second has two that are 5 along and 1 back from each other, 5.099 apart, and is made turned by atan(1/5) so that both of its ends are within the coupling distance of 0.3 of the first's:
    // either could be coupled, but the two together would strain the cars against each other for ever.
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    let stone = common::docking::stone();
    let mut first: Vec<_> = (0..6).map(|z| ([0, 0, z], stone, PLAIN)).collect();
    for z in [0, 5] {
        first.push((
            [1, 0, z],
            joint_block(),
            ball_end_toward(FaceDirection::PositiveX),
        ));
    }
    let mut second: Vec<_> = (0..5).map(|z| ([1, 0, z], stone, PLAIN)).collect();
    second.extend((0..6).map(|z| ([2, 0, z], stone, PLAIN)));
    for at in [[0, 0, 0], [1, 0, 5]] {
        second.push((at, joint_block(), ball_end_toward(FaceDirection::NegativeX)));
    }
    make(&mut scene, pose(20.0, 230.0, 20.0), false, first);
    let angle = -libm::atan(0.2);
    let turn =
        Orientation::from_components([0.0, libm::sin(angle / 2.0), 0.0, libm::cos(angle / 2.0)])
            .unwrap();
    // (Its first pivot, (0, 0.5, 0.5) in its own voxels, 0.15 voxels east of the first car's first, at (22, 230.5, 20.5).)
    let at = [
        22.15 - 0.5 * libm::sin(angle),
        230.0,
        20.5 - 0.5 * libm::cos(angle),
    ];
    make(
        &mut scene,
        GridPose::new(WorldPosition::new(BrickCoordinate::ORIGIN, at), turn),
        false,
        second,
    );
    let gaps = [
        ([2.0, 0.5, 0.5], [0.0, 0.5, 0.5]),
        ([2.0, 0.5, 5.5], [1.0, 0.5, 5.5]),
    ]
    .map(|(on_the_first, on_the_second)| {
        pivot_gap(
            &scene,
            (ship_id(0), on_the_first),
            (ship_id(1), on_the_second),
        )
    });
    assert!(
        gaps.iter().all(|gap| *gap < 0.3),
        "both are near enough to be coupled: {gaps:?}"
    );
    scene.ticks(40);
    assert_eq!((report().couplings, report().couplings_made), (1, 1));
}

#[test]
fn the_second_ends_of_two_free_cars_are_pulled_together_without_moving_the_two_as_a_whole() {
    // Two cars with ends 5 voxels apart that fit, the second made turned 15 degrees about its first end, which is on the first car's first: the second ends are 1.3 apart.
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    let stone = common::docking::stone();
    let car = |stones_at: i128, ends_at: i128, look: FaceDirection| -> Vec<Placed> {
        (0..6)
            .map(|z| ([stones_at, 0, z], stone, PLAIN))
            .chain([0, 5].map(|z| ([ends_at, 0, z], joint_block(), ball_end_toward(look))))
            .collect()
    };
    make(
        &mut scene,
        pose(20.0, 230.0, 20.0),
        false,
        car(0, 1, FaceDirection::PositiveX),
    );
    let angle = 15.0_f64.to_radians();
    let turn =
        Orientation::from_components([0.0, libm::sin(angle / 2.0), 0.0, libm::cos(angle / 2.0)])
            .unwrap();
    // (The second's first pivot, (0, 0.5, 0.5) in its own voxels, 0.15 voxels east of the first's, at (22, 230.5, 20.5), so that the corners of the end blocks clear each other.)
    let at = [
        22.15 - 0.5 * libm::sin(angle),
        230.0,
        20.5 - 0.5 * libm::cos(angle),
    ];
    make(
        &mut scene,
        GridPose::new(WorldPosition::new(BrickCoordinate::ORIGIN, at), turn),
        false,
        car(1, 0, FaceDirection::NegativeX),
    );
    let apart = |scene: &Scene| {
        pivot_gap(
            scene,
            (ship_id(0), [2.0, 0.5, 5.5]),
            (ship_id(1), [0.0, 0.5, 5.5]),
        )
    };
    assert_eq!(report().couplings, 1);
    assert!(apart(&scene) > 1.0, "{}", apart(&scene));
    for _ in 0..600 {
        if report().couplings == 2 {
            break;
        }
        scene.ticks(1);
    }
    scene.ticks(20);
    assert_eq!(report().couplings, 2);
    assert!(apart(&scene) < 0.01, "{}", apart(&scene));
    // The two have the same mass, so what one gained of speed the other lost: a pull within a group is no push on it (nor on its rail).
    let velocity = |id| {
        scene
            .rig
            .server
            .world()
            .grids()
            .get(id)
            .unwrap()
            .linear_velocity
    };
    let (one, other) = (velocity(ship_id(0)), velocity(ship_id(1)));
    for axis in 0..3 {
        assert!(
            (one[axis] + other[axis]).abs() < 1e-6,
            "{one:?} and {other:?}"
        );
    }
}

#[test]
fn a_pair_held_by_two_joints_goes_to_another_frame_with_both() {
    // Two cars two voxels wide, each with two ends side by side that face the other's, and the pair of them put over the edge of its frame as above.
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    let car = |ends_at: i128, look: FaceDirection| {
        (0..4)
            .flat_map(|x| {
                (0..2).map(move |z| {
                    if x == ends_at {
                        ([x, 0, z], joint_block(), ball_end_toward(look))
                    } else {
                        ([x, 0, z], common::docking::stone(), PLAIN)
                    }
                })
            })
            .collect()
    };
    make(
        &mut scene,
        pose(100.0, 1000.0, 20.0),
        false,
        car(3, FaceDirection::PositiveX),
    );
    make(
        &mut scene,
        pose(107.0, 1000.0, 20.0),
        false,
        car(0, FaceDirection::NegativeX),
    );
    until_coupled(&mut scene, &report, 400);
    scene.ticks(20);
    assert_eq!((report().couplings, report().couplings_made), (2, 2));
    let moved_before = report().couplings_moved;
    let east_now = world_of(&scene, ship_id(0), [0.0; 3])[0];
    move_cars(&mut scene, [ship_id(0), ship_id(1)], 32_125.0 - east_now);
    scene.ticks(40);
    assert_eq!((report().couplings, report().couplings_made), (2, 2));
    assert_eq!(report().couplings_moved, moved_before + 2, "both joints");
    for row in [0.5, 1.5] {
        let gap = pivot_gap(
            &scene,
            (ship_id(0), [4.0, 0.5, row]),
            (ship_id(1), [0.0, 0.5, row]),
        );
        assert!(gap < 0.005, "{gap} m");
    }
}

#[test]
fn a_group_goes_to_the_frame_its_cars_are_both_put_in_even_when_one_of_them_is_near_another_frame_and_the_other_is_not()
 {
    // As above, with a second held ship 16 kilometres on, which has a frame of its own: the west car of the pair, put in the frame of the place it is in, would be near that
    // frame (500 bricks from its origin) and the east car, a brick short of it, would not. The two are put in one frame all the same, or the joint would be lost.
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    make(&mut scene, pose(20.0, 1000.0, 20.0), true, stones(0, 1));
    make(&mut scene, pose(48_060.0, 1000.0, 20.0), true, stones(0, 1));
    make(&mut scene, pose(100.0, 1000.0, 20.0), false, east_car(3));
    make(&mut scene, pose(107.0, 1000.0, 20.0), false, west_car(3));
    until_coupled(&mut scene, &report, 400);
    scene.ticks(20);
    assert_eq!(
        (report().couplings, report().frames),
        (1, 3),
        "each held ship's, and the pair's own (alone whatever is near, since step 4c-5-2)"
    );
    let first = (ship_id(2), [4.0, 0.5, 0.5]);
    let second = (ship_id(3), [0.0, 0.5, 0.5]);
    // (The pair's own frame has the origin of its first car, brick 3: see above.)
    let by = 32_125.0 - world_of(&scene, first.0, [0.0; 3])[0];
    move_cars(&mut scene, [first.0, second.0], by);
    scene.ticks(3);
    assert_eq!(report().couplings, 1, "still coupled");
    assert_eq!(report().couplings_made, 1);
    assert_eq!(report().couplings_moved, 2);
    assert_eq!(report().frames, 3, "each held ship's, and one for the pair");
    scene.ticks(40);
    assert!(pivot_gap(&scene, first, second) < 0.005);
}

#[test]
fn taking_away_an_end_lets_the_pair_go_and_they_go_on_at_the_speeds_they_had() {
    let (mut scene, report, first, second) = two_cars(3.0, 3, 3);
    until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1);
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(1), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    scene.ticks(10);
    // The joint block of the second car is broken.
    let content = CaveContent::new();
    scene.run(move |world| {
        let mut view = world.grid(ship_id(1)).unwrap();
        view.set(
            content.block_channel(),
            VoxelCoordinate::new(0, 0, 0),
            content.blocks.air,
        )
        .unwrap();
    });
    scene.ticks(2);
    assert_eq!(report().couplings, 0);
    // They are apart for good: no pull (the end that pulled is gone), so the gap grows as they part.
    let early = pivot_gap(&scene, first, second);
    scene.ticks(60);
    assert_eq!(report().couplings, 0);
    assert_eq!(report().couplings_made, 1, "not made again");
    assert!(pivot_gap(&scene, first, second) > early);
}

#[test]
fn a_chain_of_three_cars_is_two_couplings_and_cars_that_do_not_face_are_not_coupled() {
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    // A, B, C along x: A's east end faces B's west end; B's east end faces C's west end. B has a joint at both ends.
    let mut middle = vec![(
        [0, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::NegativeX),
    )];
    middle.extend(stones(1, 4));
    middle.push((
        [4, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::PositiveX),
    ));
    make(&mut scene, pose(20.0, 230.0, 20.0), false, east_car(3)); // pivot at x = 24
    make(&mut scene, pose(27.0, 230.0, 20.0), false, middle); // pivots at 27 and 32
    make(&mut scene, pose(35.0, 230.0, 20.0), false, west_car(3)); // pivot at 35
    for _ in 0..600 {
        scene.ticks(1);
        if report().couplings == 2 {
            break;
        }
    }
    assert_eq!(report().couplings, 2);
    scene.ticks(100);
    assert_eq!(report().couplings, 2);
    assert_eq!(report().couplings_made, 2);
    // A and C never faced each other's ends: only the two couplings of the chain.
    let gaps = [
        pivot_gap(
            &scene,
            (ship_id(0), [4.0, 0.5, 0.5]),
            (ship_id(1), [0.0, 0.5, 0.5]),
        ),
        pivot_gap(
            &scene,
            (ship_id(1), [5.0, 0.5, 0.5]),
            (ship_id(2), [0.0, 0.5, 0.5]),
        ),
    ];
    for gap in gaps {
        assert!(gap < 0.01, "{gaps:?}");
    }
}

#[test]
fn two_cars_with_two_pairs_of_ends_that_fit_are_coupled_at_both() {
    // The first car has two joint ends on its east, side by side, and the second two that face them, as far apart: the two balls fit (the integer rule of the decision file), and both are made.
    // (Pairs that do not fit: `joints_two_pairs_on_rails.rs`.)
    let (mut scene, report) = Scene::reporting();
    weightless(&mut scene);
    let mut first = stones(0, 3);
    first.push((
        [3, 0, 0],
        joint_block(),
        ball_end_toward(FaceDirection::PositiveX),
    ));
    first.push((
        [3, 0, 1],
        joint_block(),
        ball_end_toward(FaceDirection::PositiveX),
    ));
    first.push(([0, 0, 1], common::docking::stone(), PLAIN));
    first.push(([1, 0, 1], common::docking::stone(), PLAIN));
    first.push(([2, 0, 1], common::docking::stone(), PLAIN));
    let mut second = vec![
        (
            [0, 0, 0],
            joint_block(),
            ball_end_toward(FaceDirection::NegativeX),
        ),
        (
            [0, 0, 1],
            joint_block(),
            ball_end_toward(FaceDirection::NegativeX),
        ),
    ];
    second.extend(stones(1, 4));
    second.extend((1..4).map(|x| ([x, 0, 1], common::docking::stone(), PLAIN)));
    make(&mut scene, pose(20.0, 230.0, 20.0), false, first);
    make(&mut scene, pose(27.0, 230.0, 20.4), false, second);
    until_coupled(&mut scene, &report, 600);
    scene.ticks(100);
    assert_eq!(report().couplings, 2);
    assert_eq!(report().couplings_made, 2);
    for row in [0.5, 1.5] {
        let gap = pivot_gap(
            &scene,
            (ship_id(0), [4.0, 0.5, row]),
            (ship_id(1), [0.0, 0.5, row]),
        );
        assert!(gap < 0.01, "the pivots of the row at {row} are {gap} apart");
    }
}

#[test]
fn the_server_world_records_which_ships_are_coupled_and_forgets_it_when_the_pair_is_let_go() {
    let (mut scene, report, ..) = two_cars(3.0, 3, 3);
    assert!(recorded_couplings(&mut scene).is_empty());
    until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1);
    assert_eq!(
        recorded_couplings(&mut scene),
        vec![(ship_id(0), ship_id(1))]
    );
    // An end is broken: the pair is let go, and the world does not remember it.
    let content = CaveContent::new();
    scene.run(move |world| {
        let mut view = world.grid(ship_id(1)).unwrap();
        view.set(
            content.block_channel(),
            VoxelCoordinate::new(0, 0, 0),
            content.blocks.air,
        )
        .unwrap();
    });
    scene.ticks(2);
    assert_eq!(report().couplings, 0);
    assert!(recorded_couplings(&mut scene).is_empty());
}

/// The pairs of ships that the server world says are coupled. (They are asked inside a tick, which this runs.)
fn recorded_couplings(scene: &mut Scene) -> Vec<(GridId, GridId)> {
    let found: Arc<Mutex<Vec<(GridId, GridId)>>> = Arc::default();
    let asked = Arc::clone(&found);
    scene.run(move |world| {
        *asked.lock().unwrap() = world.coupled_ships().iter().copied().collect();
    });
    let pairs = found.lock().unwrap();
    pairs.clone()
}

/// What the lifecycle asks of ships in a world with players: they stop moving 110 voxels from the nearest player and are put in files beyond 330.
fn kept_by_distance() -> ShipSettings {
    ShipSettings::new(100.0, 300.0).unwrap()
}

#[test]
fn a_coupled_pair_nobody_is_near_is_frozen_and_put_in_files_together_and_comes_back_coupled() {
    let (mut scene, report, first, second) = two_cars(3.0, 3, 3);
    until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1);
    // (The player joins first, with ships kept wherever they are: while they have no place yet every ship is far from them.)
    let mut player = scene.rig.join([20.0, 240.0, 20.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    scene.rig.server.set_ship_settings(kept_by_distance());
    tick_and_follow(&mut scene, &mut player, 5);
    assert_eq!(report().couplings, 1, "nobody has gone");

    // The player goes a long way off: the pair is frozen, and then in files, both at once. The world remembers that they are coupled, and the bodies have no joint.
    player.send_command("/tp 2000 240 20");
    tick_and_follow(&mut scene, &mut player, 3);
    for id in [first.0, second.0] {
        assert!(
            scene.rig.server.world().grids().get(id).is_none(),
            "{id} is in a file"
        );
        assert!(scene.rig.server.world().grids().get_parked(id).is_some());
    }
    assert_eq!(report().couplings, 0);
    assert_eq!(
        recorded_couplings(&mut scene),
        vec![(first.0, second.0)],
        "the pair is remembered while its ships are in files"
    );

    // The player comes back: both come in, and are coupled again (the joint is made again, as for a world that was loaded).
    player.send_command("/tp 20 240 20");
    tick_and_follow(&mut scene, &mut player, 6);
    for id in [first.0, second.0] {
        let ship = scene.rig.server.world().grids().get(id).unwrap();
        assert!(!ship.frozen);
    }
    assert_eq!(report().couplings, 1);
    assert_eq!(report().couplings_made, 2, "made again, not kept");
    assert_eq!(recorded_couplings(&mut scene), vec![(first.0, second.0)]);
    let gap = pivot_gap(&scene, first, second);
    assert!(gap < 0.005, "{gap} m");
    // It is a working joint: pushed, the pair swings and keeps its ends together.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(1), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    let mut worst: f64 = 0.0;
    for _ in 0..60 {
        tick_and_follow(&mut scene, &mut player, 1);
        worst = worst.max(pivot_gap(&scene, first, second));
    }
    assert!(worst < 0.02, "{worst} m");
}

#[test]
fn a_coupled_pair_that_stays_frozen_in_memory_keeps_its_joint_and_swings_when_let_go() {
    let (mut scene, report, first, second) = two_cars(3.0, 3, 3);
    until_coupled(&mut scene, &report, 400);
    assert_eq!(report().couplings, 1);
    let mut player = scene.rig.join([20.0, 240.0, 20.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    scene.rig.server.set_ship_settings(kept_by_distance());
    tick_and_follow(&mut scene, &mut player, 5);
    let made = report().couplings_made;

    // 320 voxels from the pair: beyond the 110 a ship stops at and short of the 330 it is put in a file at, so the two cars stay in memory as fixed bodies with a joint between.
    player.send_command("/tp -300 240 20");
    tick_and_follow(&mut scene, &mut player, 60);
    for id in [first.0, second.0] {
        let ship = scene.rig.server.world().grids().get(id).expect("in memory");
        assert!(ship.frozen, "{id}");
    }
    assert_eq!(report().couplings, 1);
    assert!(pivot_gap(&scene, first, second) < 0.005);

    // The player comes back: both are let go, with the joint they had (not made again), and it swings.
    player.send_command("/tp 20 240 20");
    tick_and_follow(&mut scene, &mut player, 3);
    for id in [first.0, second.0] {
        assert!(!scene.rig.server.world().grids().get(id).unwrap().frozen);
    }
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(1), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    let mut worst: f64 = 0.0;
    for _ in 0..60 {
        tick_and_follow(&mut scene, &mut player, 1);
        worst = worst.max(pivot_gap(&scene, first, second));
    }
    assert!(worst < 0.02, "{worst} m");
    assert_eq!(report().couplings, 1);
    assert_eq!(report().couplings_made, made, "the joint was kept");
}

#[test]
fn a_car_that_is_far_from_the_player_is_not_frozen_while_the_car_it_is_coupled_to_is_near() {
    // Two long cars, 61 voxels each, coupled end to end: a player 60 voxels before the east car is 124 from the west car, which would be frozen as a ship alone (beyond the
    // 110 a moving ship stops at), and would hold the east car by the joint, as a fixed body does.
    let (mut scene, report, first, second) = two_cars(3.0, 60, 60);
    until_coupled(&mut scene, &report, 600);
    assert_eq!(report().couplings, 1);
    let mut player = scene.rig.join([-60.0, 230.5, 20.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    scene.rig.server.set_ship_settings(kept_by_distance());
    tick_and_follow(&mut scene, &mut player, 10);
    for id in [first.0, second.0] {
        let ship = scene.rig.server.world().grids().get(id).unwrap();
        assert!(!ship.frozen, "{id} is part of a group that is near");
    }
    assert_eq!(report().couplings, 1);
    // Pushed, the west car moves with the east: it is not held.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(0), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 5);
    let speed = scene
        .rig
        .server
        .world()
        .grids()
        .get(second.0)
        .unwrap()
        .linear_velocity[1];
    assert!(speed > 0.2, "{speed} m/s");
}

/// How alike the turns of two ships are: the cosine of half the angle between them, 1 for the same turn and 0 for a half turn about some axis.
fn alike_in_turn(scene: &Scene, first: GridId, second: GridId) -> f64 {
    let components = |id| {
        scene
            .rig
            .server
            .world()
            .grids()
            .get(id)
            .unwrap()
            .pose
            .orientation
            .components()
    };
    let (first, second) = (components(first), components(second));
    (0..4)
        .map(|axis| first[axis] * second[axis])
        .sum::<f64>()
        .abs()
}

/// Two cars with their ends `distance` apart, coupled at once if they are close enough (see [`two_cars`]), and weightless.
fn coupled_cars(
    distance: f64,
    east_stones: i128,
    west_stones: i128,
) -> (
    Scene,
    impl Fn() -> grid_bodies::BodiesReport,
    (GridId, Vec3),
    (GridId, Vec3),
) {
    let (mut scene, report, first, second) = two_cars(distance, east_stones, west_stones);
    until_coupled(&mut scene, &report, 600);
    assert_eq!(report().couplings, 1);
    (scene, report, first, second)
}

#[test]
fn the_pair_of_coupled_cars_is_saved_with_the_world_and_is_there_before_a_tick_of_the_new_server_and_coupled_again_in_it()
 {
    let (scene, _report, first, second) = coupled_cars(3.0, 3, 3);
    let (mut scene, report) = scene.restarted_reporting();
    assert_eq!(
        recorded_couplings(&mut scene),
        vec![(first.0, second.0)],
        "the world file had the pair, with both ships in files"
    );
    scene.ticks(6);
    assert_eq!(report().couplings, 1);
    assert_eq!(recorded_couplings(&mut scene), vec![(first.0, second.0)]);
    // It is a working joint: pushed, the pair swings and keeps its ends together.
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(1), [0.0, 2.0, 0.0], [0.0; 3])
            .unwrap();
    });
    let mut worst: f64 = 0.0;
    for _ in 0..60 {
        scene.ticks(1);
        worst = worst.max(pivot_gap(&scene, first, second));
    }
    assert!(worst < 0.02, "{worst} m");
}

#[test]
fn a_pair_that_is_bent_when_the_world_is_saved_is_coupled_again_in_the_new_server_though_the_ends_are_not_in_line()
 {
    // A coupling is made only for ends that look against each other to within 45 degrees; a ball joint lets the cars fold past that, and a world saved then used to lose the
    // pair (found by the ship audit: ran, 60 degrees).
    let (mut scene, report, first, second) = coupled_cars(3.0, 3, 3);
    scene.run(|world| {
        world
            .set_grid_velocity(ship_id(0), [0.0; 3], [0.0, 0.0, 0.5])
            .unwrap();
        world
            .set_grid_velocity(ship_id(1), [0.0; 3], [0.0, 0.0, -0.5])
            .unwrap();
    });
    let mut ticks = 0;
    while alike_in_turn(&scene, first.0, second.0) > 0.82 && ticks < 60 {
        scene.ticks(1);
        ticks += 1;
    }
    // (0.82 is the cosine of half of 69 degrees; the rule is 45.)
    let bend = alike_in_turn(&scene, first.0, second.0);
    assert!(
        bend < 0.85,
        "the pair has folded: {bend} after {ticks} ticks"
    );
    assert_eq!(report().couplings, 1, "and is coupled still");

    let (mut scene, report) = scene.restarted_reporting();
    scene.ticks(6);
    assert_eq!(report().couplings, 1, "coupled again");
    assert_eq!(recorded_couplings(&mut scene), vec![(first.0, second.0)]);
    let mut worst: f64 = 0.0;
    for _ in 0..40 {
        scene.ticks(1);
        worst = worst.max(pivot_gap(&scene, first, second));
    }
    assert!(worst < 0.05, "the ends stay together: {worst} m");
    assert_eq!(report().couplings, 1);
}

#[test]
fn a_group_comes_in_together_after_a_restart_when_only_one_car_of_it_is_near_a_player() {
    // Two cars of 300 stones, coupled end to end: a player 60 voxels before the east car is 384 from the west one, which is beyond the 330 at which a ship alone is put in a file.
    // The restarted server has both in files and has to know they go together.
    let (scene, _report, first, second) = coupled_cars(0.2, 300, 300);
    let mut scene = scene.restarted();
    scene.rig.server.set_ship_settings(kept_by_distance());
    let mut player = scene.rig.join([-60.0, 230.5, 20.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(&mut scene, &mut player, 10);
    for id in [first.0, second.0] {
        assert!(
            scene.rig.server.world().grids().get(id).is_some(),
            "{id} is in memory: it is part of a group that is near"
        );
    }
    assert_eq!(recorded_couplings(&mut scene), vec![(first.0, second.0)]);

    // The control: two cars that were never coupled (no joint ends) leave the far one in its file.
    let (mut control, _) = Scene::reporting();
    weightless(&mut control);
    make(&mut control, pose(20.0, 230.0, 20.0), false, stones(0, 300));
    make(
        &mut control,
        pose(321.2, 230.0, 20.0),
        false,
        stones(0, 300),
    );
    let mut control = control.restarted();
    control.rig.server.set_ship_settings(kept_by_distance());
    let mut watcher = control.rig.join([-60.0, 230.5, 20.5], 0.0, 0.0);
    control.rig.settle(&mut [&mut watcher]);
    tick_and_follow(&mut control, &mut watcher, 10);
    assert!(control.rig.server.world().grids().get(ship_id(0)).is_some());
    assert!(
        control.rig.server.world().grids().get(ship_id(1)).is_none(),
        "the far car stays in its file"
    );
}

#[test]
fn a_saved_pair_whose_ends_are_not_together_when_both_ships_are_in_memory_is_dropped() {
    // Two cars 36 metres apart and a world file that says they are coupled (a car was moved, or the file was edited): there is no joint to make, and the pair is let go once
    // both cars are in the bodies and nothing could couple them. (The pair is put while the cars are in files, where it is kept, and saved so.)
    let (mut scene, _report) = Scene::reporting();
    weightless(&mut scene);
    make(&mut scene, pose(20.0, 230.0, 20.0), false, east_car(3));
    make(&mut scene, pose(60.0, 230.0, 20.0), false, west_car(3));
    let mut player = scene.rig.join([2000.0, 240.0, 20.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    scene.rig.server.set_ship_settings(kept_by_distance());
    tick_and_follow(&mut scene, &mut player, 5);
    for id in [ship_id(0), ship_id(1)] {
        assert!(scene.rig.server.world().grids().get_parked(id).is_some());
    }
    scene.run(|world| world.set_ships_coupled(ship_id(0), ship_id(1), true));
    drop(player);
    let (mut scene, report) = scene.restarted_reporting();
    assert_eq!(
        scene.rig.server.world().grids().coupled().len(),
        1,
        "the world file had the pair"
    );
    assert!(scene.rig.server.load_parked_ships().is_empty());
    scene.ticks(6);
    assert_eq!(report().couplings, 0);
    assert!(
        scene.rig.server.world().grids().coupled().is_empty(),
        "dropped: the ends are 36 metres apart"
    );
    // Nothing pulled them while they waited to be dropped: weightless, they have not moved.
    for (id, x) in [(ship_id(0), 20.0), (ship_id(1), 60.0)] {
        let at = scene
            .rig
            .server
            .world()
            .grids()
            .get(id)
            .unwrap()
            .pose
            .position;
        assert!(
            ((at.brick().x() * 32) as f64 + at.offset()[0] - x).abs() < 1e-6,
            "{id} is at {at:?}"
        );
    }
}
