//! **Rails in low orbit, and coming down into the air** (`docs/specs/time-warp-spec.md`, phase 3), with the physics: a ship may ride a rail inside what a planet carries,
//! a ship flying there meets it, and a rail that drops into the air hands the ship back to the physics where it is.

mod common;

use common::moving_planet::{WANDERER, orbit_of_the_home_planet, scene_with, wanderer_pack};
use common::{
    Player, Scene, circular_speed, eyes_in_their_frame, greatest_kink, length, make_ship, minus,
    player_pose, pose_at, put_aboard, ship_id, ship_over, ship_voxels, tick_and_follow,
};

fn the_wanderer_with_air(radius: u32) -> Scene {
    let motion = orbit_of_the_home_planet(None);
    let motion = format!(r#"{motion}, "atmosphere_radius": {radius}"#);
    let mut scene = scene_with(&wanderer_pack(&motion, 340, 8.0));
    scene.ticks(1);
    scene
}

/// Sets a held ship of the wanderer free, going at `along` voxels a second along x against the planet.
fn set_going(scene: &mut Scene, ships: Vec<(u64, f64)>) {
    scene.run(move |world| {
        let planet = world
            .data()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .linear_velocity;
        for (ship, along) in ships {
            world.set_grid_held(ship_id(ship), false).unwrap();
            world
                .set_grid_velocity(
                    ship_id(ship),
                    [planet[0] + along, planet[1], planet[2]],
                    [0.0; 3],
                )
                .unwrap();
        }
    });
}

fn on_a_rail(scene: &Scene, ship: u64) -> bool {
    let grids = scene.rig.server.world().grids();
    grids
        .get(ship_id(ship))
        .is_some_and(|ship| ship.rail.is_some())
}

fn from_the_wanderer(scene: &Scene, ship: u64) -> [f64; 3] {
    minus(ship_voxels(scene, ship), ship_voxels(scene, WANDERER))
}

fn carrier(scene: &mut Scene, ship: u64) -> bool {
    let found = std::sync::Arc::new(std::sync::Mutex::new(false));
    let slot = std::sync::Arc::clone(&found);
    scene.run(move |world| {
        *slot.lock().unwrap() = world.carrier_of(ship_id(ship)).is_some();
    });
    *found.lock().unwrap()
}

/// A closed cabin with a walker in it, `distance` over the pole of the wanderer (+y), held.
fn a_walker_in_a_cabin_at(scene: &mut Scene, distance: f64) -> (Player, u64) {
    let planet = ship_voxels(scene, WANDERER);
    let mut player = scene.rig.join_walking(
        [
            planet[0] + 0.5,
            planet[1] + distance + 40.0,
            planet[2] + 0.5,
        ],
        0.0,
        0.0,
    );
    for _ in 0..200 {
        if scene.rig.server.world().entities().iter().next().is_some() {
            break;
        }
        tick_and_follow(scene, &mut player, 1);
    }
    let cabin = scene.rig.server.world().grids().iter().count() as u64;
    let planet = ship_voxels(scene, WANDERER);
    make_ship(
        scene,
        pose_at(planet[0], planet[1] + distance, planet[2]),
        true,
        [9, 9, 9],
        |at| at.iter().any(|&part| part == 0 || part == 8),
    );
    put_aboard(scene, cabin, [4.5, 4.5, 4.5]);
    tick_and_follow(scene, &mut player, 20);
    (player, cabin)
}

#[test]
fn a_cabin_on_a_low_rail_comes_down_into_the_air_and_the_physics_takes_it_on_with_its_walker() {
    const HIGH: f64 = 14_000.0;
    const AIR: f64 = 13_000.0;
    let mut scene = the_wanderer_with_air(AIR as u32);
    let (mut player, cabin) = a_walker_in_a_cabin_at(&mut scene, HIGH);
    // Four fifths of the speed of a circle there: a path whose nearest point is in the ground.
    let along = 0.8 * circular_speed(&scene, WANDERER, HIGH);
    let buckled = common::say(&mut scene, &mut player, "/ship buckle");
    assert!(buckled.contains("you are buckled"), "{buckled}");
    set_going(&mut scene, vec![(cabin, along)]);
    let unbuckled = common::say(&mut scene, &mut player, "/ship unbuckle");
    assert!(unbuckled.starts_with("you are let go"), "{unbuckled}");
    tick_and_follow(&mut scene, &mut player, 40);
    assert!(on_a_rail(&scene, cabin), "a rail above the air");
    let mut path = Vec::new();
    let mut came_down = None;
    for tick in 0..2_000 {
        tick_and_follow(&mut scene, &mut player, 1);
        path.push(from_the_wanderer(&scene, cabin));
        if came_down.is_none() && !on_a_rail(&scene, cabin) {
            came_down = Some(tick);
        }
        if came_down.is_some_and(|down| tick > down + 60) {
            break;
        }
    }
    let down = came_down.expect("it came down into the air");
    let height = length(path[down]);
    assert!((height - AIR).abs() < 20.0, "{height} at tick {down}");
    assert!(!on_a_rail(&scene, cabin), "and is on no rail in it");
    assert!(carrier(&mut scene, cabin), "the planet carries it");
    // No jolt: the path goes on as it was going, and falls.
    let kink = greatest_kink(&path);
    assert!(kink < 0.5, "a kink of {kink} voxels a tick");
    assert!(length(*path.last().unwrap()) < height - 100.0);
    assert_eq!(
        player_pose(&scene, 1).grid,
        ship_id(cabin),
        "the walker is aboard"
    );
    let eyes = eyes_in_their_frame(&scene, 1);
    assert!(
        eyes.iter().all(|&part| part > 0.0 && part < 9.0),
        "inside: {eyes:?}"
    );
}

/// A ship flown into a station that rides a rail: in low orbit, inside what the planet carries, the two are moved by different parts of the physics, and must meet as
/// they do far out, where the planet carries neither.
#[test]
fn a_ship_flown_into_a_station_on_a_low_rail_does_not_pass_through_it() {
    for distance in [14_000.0, 30_000.0] {
        let mut scene = the_wanderer_with_air(11_000);
        let station = ship_over(
            &mut scene,
            WANDERER,
            [0.0, distance, 0.0],
            true,
            [0.0; 3],
            [6, 6, 6],
        );
        let ship = ship_over(
            &mut scene,
            WANDERER,
            [-400.0, distance, 0.0],
            true,
            [0.0; 3],
            [6, 6, 6],
        );
        let along = circular_speed(&scene, WANDERER, distance);
        set_going(&mut scene, vec![(station, along)]);
        scene.ticks(100);
        assert!(
            on_a_rail(&scene, station),
            "{distance}: the station rides a rail"
        );
        // The ship is put 60 voxels behind the station as it is now, closing on it at 30 voxels a second, and flown from there.
        scene.run(move |world| {
            let station = world.data().grids().get(ship_id(station)).unwrap();
            let (mut pose, speed) = (station.pose, station.linear_velocity);
            pose.position = pose.position.translated([-60.0, 0.0, 0.0]);
            world.set_grid_held(ship_id(ship), false).unwrap();
            world.set_grid_pose(ship_id(ship), pose).unwrap();
            world
                .set_grid_velocity(
                    ship_id(ship),
                    [speed[0] + 30.0, speed[1], speed[2]],
                    [0.0; 3],
                )
                .unwrap();
        });
        let mut closest = f64::INFINITY;
        for _ in 0..100 {
            // A push too small to change its path to speak of, every tick: a ship that is flown is never left alone long enough to go on a rail.
            scene.run(move |world| {
                if world
                    .data()
                    .grids()
                    .get(ship_id(ship))
                    .is_some_and(|ship| ship.rail.is_none())
                {
                    world
                        .apply_grid_force(ship_id(ship), [1.0e-6, 0.0, 0.0], None)
                        .unwrap();
                }
            });
            let apart = minus(ship_voxels(&scene, station), ship_voxels(&scene, ship));
            closest = closest.min(length(apart));
            assert!(
                apart[0] > 0.0 || apart[1].abs() + apart[2].abs() > 5.0,
                "{distance}: the ship is through the station: {apart:?}"
            );
        }
        assert!(closest < 9.0, "{distance}: they never met, {closest}");
    }
}
