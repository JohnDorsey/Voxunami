//! A ship made at the middle of the planet used to stop the server.
//!
//! Found 2026-12-08 while a ship (30 by 1 by 30 voxels of stone) was made at (14, 116, 14) in the world a new game starts in, which is 117 voxels from the middle of the home planet: the
//! first tick after it never finished in 60 seconds and the process grew to 6 GB. Nothing to do with blocks that break (it happened with them off), and not the ship being inside rock (a ship
//! 40 voxels under the surface was said to be fine; not run here).
//!
//! **The cause (ran, release build):** a planet pulled as a point mass with a softening of one voxel *all the way in*, so at 117 voxels from its middle the pull was 2.9 million voxels a
//! second a second (the surface's is 10), and the ship was going 102,000 voxels a second after its first tick (it would have gone 280,000 at the middle: calculated). The ground a ship needs is the tube it
//! goes through in the next two ticks, so the tick asked for 49,782 bricks of the planet, each real ground (the whole inside of the planet is sheets of caves, so hardly one is all one block):
//! about 4 ms to make the colliders of each, minutes for the tick, and more bricks every tick as the ship went faster. A planet is now pulled as a ball of even weight inside its solid core
//! (`voxel_space::MassPull::core_radius`): the pull falls in a straight line to nothing at the middle, as it does inside a real planet, so the speed that a body can fall to inside it is
//! about that of a circle at the surface (800 voxels a second) and not 280,000.

mod common;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Scene, length, make_ship, pose_at, ship_id};
use voxel_space::{GravitySettings, LevelIndex, MassPull, gravity_at};

/// The planet is the first grid of the world a new game starts in.
const PLANET: u64 = 0;

/// How long the ticks of these tests may take between them, however slow the machine. They take a fraction of a second; before the pull inside the core was a ball's the first never ended.
const PATIENCE: Duration = Duration::from_secs(60);

/// The pull of the world, in voxels a second a second, at a place that is `distance` voxels from the middle of the planet along `axis` (0, 1 or 2), asked in a tick; and what the pull would
/// be there if the planet were a point at its middle.
fn pulls_at(scene: &mut Scene, axis: usize, distance: f64) -> ([f64; 3], [f64; 3]) {
    let found = Arc::new(Mutex::new(([0.0; 3], [0.0; 3])));
    let slot = Arc::clone(&found);
    scene.run(move |world| {
        let planet = world
            .data()
            .grids()
            .get(ship_id(PLANET))
            .expect("the planet is in the world");
        let middle = planet.middle().expect("the planet has a middle");
        let mut offset = [0.0; 3];
        offset[axis] = distance;
        let place = middle.translated(offset);
        let point = MassPull {
            position: middle,
            mass: planet.mass,
            core_radius: 0.0,
        };
        // (The main level of this world is space, which has no pull of its own: only the planet pulls.)
        let in_space = GravitySettings {
            base: [0.0; 3],
            ..*world.gravity_settings()
        };
        *slot.lock().unwrap() = (
            world.gravity_at(LevelIndex::MAIN, place),
            gravity_at(&in_space, [point], place),
        );
    });
    *found.lock().unwrap()
}

/// The radius of the planet's solid core, as its generator says (the ball that is ground all through, caves apart).
fn core_radius(scene: &mut Scene) -> f64 {
    let found = Arc::new(Mutex::new(0.0));
    let slot = Arc::clone(&found);
    scene.run(move |world| {
        let terrain = world
            .data()
            .grids()
            .get(ship_id(PLANET))
            .and_then(|planet| planet.terrain)
            .expect("the planet has terrain");
        *slot.lock().unwrap() = world
            .data()
            .main()
            .terrain
            .generators()
            .entry(terrain.generator)
            .and_then(|entry| entry.content())
            .and_then(|generator| generator.solid_core())
            .map_or(0.0, |ball| ball.radius);
    });
    *found.lock().unwrap()
}

#[test]
fn inside_its_core_the_planet_pulls_as_a_ball_of_even_weight() {
    let (mut scene, _report) = Scene::reporting_in_a_new_world();
    scene.ticks(2);
    let core = core_radius(&mut scene);
    assert!(
        (60_000.0..63_710.0).contains(&core),
        "the core of the home planet is {core} voxels"
    );
    // The pull is as much as `G M r / R^3` inside the core: a straight line from nothing at the middle to the pull of a point at the edge of the core, which is about the 10 of the surface.
    let (at_the_edge, _) = pulls_at(&mut scene, 1, core);
    let at_the_edge = length(at_the_edge);
    assert!(
        (8.0..12.0).contains(&at_the_edge),
        "the pull at the edge of the core is {at_the_edge}"
    );
    for distance in [117.0, 1_000.0, 30_000.0, 62_000.0] {
        let (pull, point) = pulls_at(&mut scene, 1, distance);
        let (pull, point) = (length(pull), length(point));
        let ball = at_the_edge * distance / core;
        assert!(
            (pull / ball - 1.0).abs() < 1e-6,
            "{distance} voxels from the middle the pull is {pull}, a ball's is {ball}"
        );
        // (A point's, which it was, was more all the way in, and 150 million times as much at 117 voxels from the middle.)
        assert!(point > pull, "{distance}: {point} and {pull}");
    }
    // It is toward the middle, from either side of it.
    let (above, _) = pulls_at(&mut scene, 0, 5_000.0);
    let (below, _) = pulls_at(&mut scene, 0, -5_000.0);
    assert!(above[0] < 0.0 && below[0] > 0.0, "{above:?} {below:?}");
    assert!(above[1] == 0.0 && above[2] == 0.0, "{above:?}");
    // And there is none at the middle itself.
    let (middle, _) = pulls_at(&mut scene, 2, 0.0);
    assert!(
        length(middle) < 1e-6,
        "the pull at the middle is {middle:?}"
    );
}

#[test]
fn outside_its_core_the_planet_pulls_as_a_point_to_the_bit() {
    let (mut scene, _report) = Scene::reporting_in_a_new_world();
    scene.ticks(2);
    let core = core_radius(&mut scene);
    // (The surface of the planet is 560 voxels or so past the core, where a body stands, a ship flies and a player digs.)
    for distance in [
        core,
        core + 1.0,
        core + 130.0,
        core + 600.0,
        core + 16_000.0,
        3.0 * core,
    ] {
        for axis in 0..3 {
            let (pull, point) = pulls_at(&mut scene, axis, distance);
            assert_eq!(
                pull.map(f64::to_bits),
                point.map(f64::to_bits),
                "{distance} voxels from the middle along axis {axis}"
            );
        }
    }
}

#[test]
fn a_ship_made_at_the_middle_of_the_planet_is_pulled_gently_and_the_server_goes_on() {
    let (done_sender, done) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut scene, report) = Scene::reporting_in_a_new_world();
        scene.ticks(2);
        make_ship(
            &mut scene,
            pose_at(14.0, 116.0, 14.0),
            false,
            [30, 1, 30],
            |_| true,
        );
        // (The tick the ship is made in has the ground it needs made too: before the pull was a ball's that tick made 5 bricks and the next, the first with the ship going, 49,782.)
        let mut fastest: f64 = 0.0;
        let mut most_bricks = report().terrain_bricks_made_last_tick;
        let started = Instant::now();
        for _ in 0..40 {
            scene.ticks(1);
            let speed = scene
                .rig
                .server
                .world()
                .grids()
                .get(ship_id(1))
                .map_or(f64::NAN, |ship| length(ship.linear_velocity));
            fastest = fastest.max(speed);
            most_bricks = most_bricks.max(report().terrain_bricks_made_last_tick);
        }
        let _ = done_sender.send((fastest, most_bricks, started.elapsed()));
    });
    let (fastest, most_bricks, took) = done.recv_timeout(PATIENCE).expect(
        "40 ticks after a ship was made at the middle of the planet did not end: the server is stopped",
    );
    // Two seconds at the pull of a ball 117 voxels from the middle (0.019 a second a second, 10 at the edge of the core) is 0.04 voxels a second. What the ship does is the rock round it, which
    // it was made inside of, working it out (ran: 7.5 voxels a second at the worst, and the ticks of 1.5 ms making a brick of ground at the most). Where the pull was a point's, the ship went
    // 102,000 voxels a second in its first tick.
    assert!(
        fastest < 50.0,
        "the ship went {fastest} voxels a second at its fastest"
    );
    assert!(
        most_bricks < 100,
        "{most_bricks} bricks of the ground were given colliders in one tick"
    );
    assert!(took < PATIENCE, "the ticks took {took:?}");
}
