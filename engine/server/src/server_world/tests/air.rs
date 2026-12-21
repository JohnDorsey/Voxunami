//! The air of a planet (`docs/specs/time-warp-spec.md`, phase 3): a ship above it may be on a rail however low, a rail that drops into it ends where it does, and where
//! that is does not depend on how time went by.

use super::coasting_ships::{
    PULL, TICKS, distance_between, rail_of, refused, server_tick, ship_at, space,
};
use super::*;
use crate::server_world::{NotCoasting, PredictionEnd};
use voxel_space::Orientation;
use world_storage::rail::{RailTime, Spin};

const MASS: f64 = 1.0e22;
/// A planet light enough that what falls round it goes some hundred voxels a second, so that a tick is a few voxels.
const LIGHT: f64 = 1.0e18;
/// The ground of the planet of `space` reaches 3,200 voxels, and with no air said, the margin of 64 stands for it.
const GROUND_AND_MARGIN: f64 = 3_264.0;

fn give_air(world: &mut ServerWorld, planet: GridId, radius: f64) {
    let grid = world.data_mut().grids_mut().get_mut(planet).unwrap();
    grid.terrain.as_mut().unwrap().atmosphere_radius = radius;
}

/// A ship at the far end, 10,000 voxels along +x, of an ellipse whose near end is 2,000 voxels out: it comes down through 6,000 voxels (and through the ground's margin).
fn falling_ship(world: &mut ServerWorld) -> GridId {
    falling_ship_round(world, MASS)
}

fn falling_ship_round(world: &mut ServerWorld, mass: f64) -> GridId {
    let mu = PULL * mass;
    let speed = libm::sqrt(mu * (2.0 / 10_000.0 - 1.0 / 6_000.0));
    ship_at(world, [10_000.0, 0.0, 0.0], [0.0, 0.0, speed])
}

fn from_the_planet(world: &ServerWorld, planet: GridId, ship: GridId) -> f64 {
    let place = |grid| world.data().grids().get(grid).unwrap().pose.position;
    distance_between(place(planet), place(ship))
}

/// Ticks until the ship is off its rail: the tick at which it was, and its distance from the planet at the last tick before.
fn until_it_comes_down(
    world: &mut ServerWorld,
    planet: GridId,
    ship: GridId,
    from: u64,
) -> (u64, f64) {
    let mut last = from_the_planet(world, planet, ship);
    for tick in from..from + 20_000 {
        server_tick(world, tick);
        if rail_of(world, ship).is_none() {
            return (tick, last);
        }
        last = from_the_planet(world, planet, ship);
    }
    panic!("it did not come down");
}

#[test]
fn a_planet_with_air_keeps_ships_off_rails_as_far_out_as_its_air_and_carries_what_is_in_it() {
    let (mut world, planet) = space();
    let speed = libm::sqrt(PULL * MASS / 5_000.0);
    let ship = ship_at(&mut world, [5_000.0, 0.0, 0.0], [0.0, 0.0, speed]);
    // With no air it is well clear of the ground.
    assert!(
        world
            .coasting_rail(ship, RailTime::of_tick(0, TICKS))
            .is_ok()
    );
    give_air(&mut world, planet, 6_000.0);
    match refused(&world, ship) {
        NotCoasting::InTheAir { distance, top } => {
            assert!((distance - 5_000.0).abs() < 1.0e-6, "{distance}");
            assert_eq!(top, 6_000.0);
        }
        other => panic!("{other:?}"),
    }
    // Air that reaches less than the ground does stands for nothing.
    give_air(&mut world, planet, 100.0);
    let low = ship_at(
        &mut world,
        [0.0, 3_250.0, 0.0],
        [libm::sqrt(PULL * MASS / 3_250.0), 0.0, 0.0],
    );
    assert!(matches!(
        refused(&world, low),
        NotCoasting::InTheAir {
            top: GROUND_AND_MARGIN,
            ..
        }
    ));
}

#[test]
fn a_rail_that_drops_into_the_air_is_left_where_it_does_and_the_ship_goes_on_from_there() {
    let (mut world, planet) = space();
    give_air(&mut world, planet, 6_000.0);
    let ship = falling_ship(&mut world);
    for tick in 0..=21 {
        server_tick(&mut world, tick);
    }
    assert!(rail_of(&world, ship).is_some(), "it is above the air");
    let (at, last) = until_it_comes_down(&mut world, planet, ship, 22);
    // It was above the air at the last tick on the rail, and within a tick's way of it; it is left there, going as it was.
    let grid = world.data().grids().get(ship).unwrap();
    let speed = libm::sqrt(grid.linear_velocity.iter().map(|part| part * part).sum());
    assert!(
        last > 6_000.0 && last - 6_000.0 < speed / 20.0,
        "{last} at tick {at}"
    );
    assert!((from_the_planet(&world, planet, ship) - last).abs() < 1.0e-9);
}

/// The same fall, gone through tick by tick in one world and jumped over by setting the date in another: the ship comes into the air at the same place over the ground, with
/// the same speed against it, of a planet that turns.
#[test]
fn where_a_ship_comes_down_does_not_depend_on_how_the_time_went_by() {
    let run = |jump: bool| {
        let (mut world, planet) = space();
        give_air(&mut world, planet, 6_000.0);
        world.data_mut().grids_mut().get_mut(planet).unwrap().mass = LIGHT;
        let mut rail = Rail {
            spin: None,
            orbit: None,
        };
        rail.spin = Some(Spin::new([0.2, 1.0, 0.1], 500.0, 0.3).unwrap());
        world.set_grid_rail(planet, Some(rail)).unwrap();
        let ship = falling_ship_round(&mut world, LIGHT);
        for tick in 0..=21 {
            server_tick(&mut world, tick);
        }
        assert!(rail_of(&world, ship).is_some());
        let orbit = rail_of(&world, ship).unwrap().orbit.unwrap();
        let instant = orbit
            .falls_to(6_000.0, orbit.since.unwrap())
            .unwrap()
            .unwrap();
        let seconds = instant.units() as f64 / f64::from(instant.units_per_second());
        let after = (seconds * 20.0).ceil() as u64;
        // Far past the fall, or tick by tick to it.
        let at = if jump {
            let at = after + 4_000;
            world.set_date(at as i64);
            world.apply_rails(TICKS);
            at
        } else {
            until_it_comes_down(&mut world, planet, ship, 22).0
        };
        assert!(rail_of(&world, ship).is_none(), "jump {jump}: it is down");
        let planet = world.data().grids().get(planet).unwrap().pose;
        let grid = world.data().grids().get(ship).unwrap();
        let on_the_ground = planet.direction_to_local(
            planet
                .position
                .displacement_to(grid.pose.position)
                .in_voxels(),
        );
        let against = planet.direction_to_local(grid.linear_velocity);
        let facing = planet.direction_to_local(
            GridPose::new(WorldPosition::from_voxels([0.0; 3]), grid.pose.orientation)
                .direction_to_world([0.0, 0.0, 1.0]),
        );
        (at, on_the_ground, against, facing)
    };
    let (ticked, jumped) = (run(false), run(true));
    let apart = |first: [f64; 3], second: [f64; 3]| {
        libm::sqrt(
            (0..3)
                .map(|axis| (first[axis] - second[axis]) * (first[axis] - second[axis]))
                .sum(),
        )
    };
    // A tick of the fall, and of the planet's turn, are between them: some 120 voxels a second, 6 a tick.
    assert!(
        apart(ticked.1, jumped.1) < 20.0,
        "{:?} against {:?}",
        ticked.1,
        jumped.1
    );
    assert!(
        apart(ticked.2, jumped.2) < 10.0,
        "{:?} against {:?}",
        ticked.2,
        jumped.2
    );
    assert!(
        apart(ticked.3, jumped.3) < 0.01,
        "{:?} against {:?}",
        ticked.3,
        jumped.3
    );
    assert!(jumped.0 > ticked.0 + 3_000);
}

#[test]
fn a_planet_carries_what_is_in_its_air_however_far_the_air_reaches() {
    let (mut world, _) = space();
    let rail = orbit_about(Centre::Point([0.0; 3]), 1.0e6, 1.0e5);
    let planet = planet_on(&mut world, 100, MASS, Some(rail));
    // One and a half times its ground is 4,800: air that reaches farther is carried too.
    assert_eq!(world.influence_radius(planet), Some(4_800.0));
    give_air(&mut world, planet, 9_000.0);
    assert_eq!(world.influence_radius(planet), Some(9_000.0));
}

#[test]
fn a_low_orbit_round_a_planet_that_goes_round_is_a_rail_inside_what_the_planet_carries() {
    let (mut world, _) = space();
    let rail = orbit_about(Centre::Point([0.0; 3]), 1.0e6, 1.0e5);
    let planet = planet_on(&mut world, 100, MASS, Some(rail));
    world.apply_rails(TICKS);
    // Inside the 4,800 the planet carries (one and a half times its ground), above the ground and its margin.
    let at = voxels_from(&world, planet, [4_000.0, 0.0, 0.0]);
    let carried_speed = world.data().grids().get(planet).unwrap().linear_velocity;
    let ship = world
        .create_grid(LevelIndex::MAIN, GridPose::new(at, Orientation::IDENTITY))
        .unwrap();
    let speed = libm::sqrt(PULL * MASS / 4_000.0);
    world
        .set_grid_velocity(
            ship,
            [carried_speed[0], carried_speed[1], carried_speed[2] + speed],
            [0.0; 3],
        )
        .unwrap();
    assert!(world.influence_radius(planet).unwrap() > 4_000.0);
    for tick in 0..=21 {
        server_tick(&mut world, tick);
    }
    assert!(
        rail_of(&world, ship).is_some(),
        "a rail in low orbit: {:?}",
        world.coasting_rail(ship, RailTime::of_tick(21, TICKS))
    );
    let distance = from_the_planet(&world, planet, ship);
    for tick in 22..400 {
        server_tick(&mut world, tick);
    }
    assert!(rail_of(&world, ship).is_some());
    assert!((from_the_planet(&world, planet, ship) - distance).abs() < 1.0);
    assert_eq!(world.carrier_of(ship), None);
}

/// A ship that a planet carries is not held back by it, and is left alone for a second of play, not a second of the elapsed time that the rate runs, before it goes on a rail.
#[test]
fn a_ship_that_is_left_alone_goes_on_a_rail_after_a_second_of_play_at_any_rate() {
    for rate in [1, 1_000] {
        let (mut world, _) = space();
        let rail = orbit_about(Centre::Point([0.0; 3]), 1.0e6, 1.0e5);
        let planet = planet_on(&mut world, 100, MASS, Some(rail));
        world.apply_rails(TICKS);
        let at = voxels_from(&world, planet, [4_000.0, 0.0, 0.0]);
        let carried_speed = world.data().grids().get(planet).unwrap().linear_velocity;
        let ship = world
            .create_grid(LevelIndex::MAIN, GridPose::new(at, Orientation::IDENTITY))
            .unwrap();
        let speed = libm::sqrt(PULL * MASS / 4_000.0);
        world
            .set_grid_velocity(
                ship,
                [carried_speed[0], carried_speed[1], carried_speed[2] + speed],
                [0.0; 3],
            )
            .unwrap();
        world.set_time_rate(rate);
        let mut ticks = 0;
        while rail_of(&world, ship).is_none() {
            world.begin_tick();
            world.apply_rails(TICKS);
            world.update_coasting(TICKS);
            world.apply_rails(TICKS);
            ticks += 1;
            assert!(ticks < 200, "rate {rate}: it never settled");
            // (A ship that has only just come into the world holds it for the one tick before it is known to be carried.)
            if ticks > 1 {
                assert_eq!(
                    world.time_rate_in_force(),
                    rate,
                    "a carried ship holds nothing"
                );
            }
        }
        assert!(
            (18..=24).contains(&ticks),
            "rate {rate}: settled after {ticks} ticks"
        );
    }
}

#[test]
fn a_prediction_ends_where_the_path_comes_down_into_the_air() {
    let (mut world, planet) = space();
    give_air(&mut world, planet, 6_000.0);
    let ship = falling_ship(&mut world);
    for tick in 0..=21 {
        server_tick(&mut world, tick);
    }
    let prediction = world
        .predicted_path(ship, RailTime::of_tick(21, TICKS))
        .unwrap();
    assert_eq!(prediction.end, PredictionEnd::ComesDown);
    assert_eq!(prediction.rails.len(), 1);
    let orbit = &prediction.rails[0].orbit;
    assert_eq!(
        prediction.rails[0].until,
        orbit.falls_to(6_000.0, orbit.since.unwrap()).unwrap()
    );
}
