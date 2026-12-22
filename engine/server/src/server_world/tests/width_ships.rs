//! **How wide the numbers of a ship's rail are** (the owner's rule, 2026-11-02 to 04 and 2026-12-22): 128 bits for a ship nobody plans with, however many spheres it
//! goes through; wider only when a player asks for a path further ahead than is shown by itself, and as wide as its last periapsis needs to be right to the standard;
//! and narrower again as the ship comes to the end of what was asked for.
//!
//! The ship of these tests flies past the moon of `encounter_ships.rs` (into its sphere and out: two hand-overs). Its standard is made absurdly fine where a test
//! wants 128 bits not to be enough.

use super::coasting_ships::{orbit_of, rail_of};
use super::encounter_ships::a_ship_that_flies_past;
use super::exit_ships::*;
use super::*;
use crate::server_world::coasting::PERIAPSIS_ACCURACY;

/// A standard that 128 bits miss at the sizes of these worlds (some 1e-34 of a voxel) and that 256 bits meet.
const ABSURDLY_FINE: f64 = 1.0e-45;

/// The seconds of the clock of these worlds in ticks of 20 a second.
const fn ticks(seconds: u64) -> u64 {
    seconds * 20
}

fn bits(world: &ServerWorld, ship: GridId) -> u64 {
    orbit_of(world, ship).elements.radius.precision().bits()
}

/// A world with a ship that flies past the moon, where a prediction shows by itself only the rail the ship is on, so that each press of the button asks for one more.
fn a_world_with_a_ship_to_plan_with() -> (ServerWorld, GridId) {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    world.set_rail_settings(RailSettings::default().with_fewest_rails_shown(1).unwrap());
    let ship = a_ship_that_flies_past(&mut world, planet);
    (world, ship)
}

/// Presses "continue prediction" twice: the path past the moon, into its sphere and out.
fn plan_past_the_moon(world: &mut ServerWorld, ship: GridId) {
    assert_eq!(world.continue_prediction(ship, start()), Some(1));
    assert_eq!(world.continue_prediction(ship, start()), Some(2));
    assert_eq!(orbit_of(world, ship).predicted, 2);
}

/// What the button does to the number that is asked for, without the button.
fn ask_for(world: &mut ServerWorld, ship: GridId, changes: u32) {
    let mut orbit = orbit_of(world, ship);
    orbit.predicted = changes;
    world
        .set_grid_rail(
            ship,
            Some(Rail {
                spin: None,
                orbit: Some(orbit),
            }),
        )
        .unwrap();
}

#[test]
fn a_ship_nobody_plans_with_stays_128_bits_wide_past_a_moon_and_nothing_is_worked_out_for_it() {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    for tick in 1..=ticks(20) {
        tick_at(&mut world, tick, 20);
        assert_eq!(bits(&world, ship), 128, "tick {tick}");
    }
    assert_eq!(world.rail_work().hand_overs, 2);
    assert_eq!(world.rail_work().width_checks, 0);
}

#[test]
fn a_path_asked_for_that_128_bits_hold_to_the_standard_is_left_at_128_bits() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    plan_past_the_moon(&mut world, ship);
    assert_eq!(bits(&world, ship), 128);
    assert!(world.rail_work().width_checks >= 1);
}

#[test]
fn a_path_asked_for_that_128_bits_do_not_hold_is_given_more_and_the_orbit_is_the_same_orbit() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    let before = orbit_of(&world, ship);
    world.periapsis_accuracy = ABSURDLY_FINE;
    plan_past_the_moon(&mut world, ship);
    assert_eq!(bits(&world, ship), 256);
    // Only wider: not a bit of where the ship is has moved.
    let mut narrowed = orbit_of(&world, ship).with_width(128).unwrap();
    narrowed.predicted = 0;
    assert_eq!(narrowed, before);
}

#[test]
fn a_standard_that_is_never_met_stops_at_the_widest_rail() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    world.set_rail_settings(
        RailSettings::default()
            .with_fewest_rails_shown(1)
            .unwrap()
            .with_widest_rail_bits(512)
            .unwrap(),
    );
    world.periapsis_accuracy = -1.0;
    assert_eq!(world.continue_prediction(ship, start()), Some(1));
    assert_eq!(bits(&world, ship), 512);
    // 128 and 256 were tried; 512 is the most, and is not asked about.
    assert_eq!(world.rail_work().width_checks, 2);
}

#[test]
fn a_planned_ship_flies_the_path_it_was_shown_to_the_bit() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    world.periapsis_accuracy = ABSURDLY_FINE;
    plan_past_the_moon(&mut world, ship);
    let shown = world.predicted_path(ship, start()).unwrap();
    assert_eq!(shown.rails.len(), 3);
    for tick in 1..=ticks(20) {
        tick_at(&mut world, tick, 20);
        let orbit = orbit_of(&world, ship);
        // (Narrowed at the end of the path, and rounded from what was shown.)
        let as_shown = shown.rails[orbit.changes as usize]
            .orbit
            .with_width(orbit.width_bits())
            .unwrap();
        assert_eq!(orbit, as_shown, "tick {tick}");
        let expected = if orbit.changes < 2 { 256 } else { 128 };
        assert_eq!(orbit.width_bits(), expected, "tick {tick}");
    }
    assert_eq!(world.rail_work().hand_overs, 2);
}

#[test]
fn the_width_falls_when_the_ship_comes_to_the_end_of_what_was_asked_for_and_the_standard_allows() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    world.periapsis_accuracy = ABSURDLY_FINE;
    plan_past_the_moon(&mut world, ship);
    assert_eq!(bits(&world, ship), 256);
    // (The game's own standard again, which 128 bits meet.)
    world.periapsis_accuracy = PERIAPSIS_ACCURACY;
    run_until(&mut world, 20, 20);
    assert_eq!(world.rail_work().hand_overs, 2);
    assert_eq!(bits(&world, ship), 128);
}

#[test]
fn the_width_is_looked_at_again_when_the_changes_left_are_a_power_of_two() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    world.periapsis_accuracy = ABSURDLY_FINE;
    plan_past_the_moon(&mut world, ship);
    world.periapsis_accuracy = PERIAPSIS_ACCURACY;
    // Four asked for: three are left after the first hand-over, two after the second.
    ask_for(&mut world, ship, 4);
    let checks = world.rail_work().width_checks;
    let mut tick = 0;
    while world.rail_work().hand_overs < 1 {
        tick += 1;
        tick_at(&mut world, tick, 20);
    }
    assert_eq!(world.rail_work().width_checks, checks, "three are left");
    assert_eq!(bits(&world, ship), 256);
    while world.rail_work().hand_overs < 2 {
        tick += 1;
        tick_at(&mut world, tick, 20);
    }
    assert!(world.rail_work().width_checks > checks, "two are left");
    assert_eq!(bits(&world, ship), 128);
}

#[test]
fn a_planned_path_is_the_same_at_any_tick_rate_and_after_a_jump_of_the_clock() {
    let mut results = Vec::new();
    for ticks_per_second in [20, 100, 7] {
        let (mut world, ship) = a_world_with_a_ship_to_plan_with();
        world.periapsis_accuracy = ABSURDLY_FINE;
        plan_past_the_moon(&mut world, ship);
        run_until(&mut world, 20, ticks_per_second);
        results.push(orbit_of(&world, ship));
    }
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    world.periapsis_accuracy = ABSURDLY_FINE;
    plan_past_the_moon(&mut world, ship);
    tick_at(&mut world, ticks(20), 20);
    results.push(orbit_of(&world, ship));
    for other in &results[1..] {
        assert_eq!(*other, results[0]);
    }
    assert_eq!(results[0].changes, 2);
}

#[test]
fn asking_for_more_does_not_begin_the_search_for_a_moon_again() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    run_until(&mut world, 10, 20);
    let looked_to = |world: &ServerWorld| world.approaches[&ship].looked_to();
    let before = looked_to(&world);
    assert!(before.compare(start()).is_gt());
    world.periapsis_accuracy = ABSURDLY_FINE;
    assert_eq!(world.continue_prediction(ship, before), Some(1));
    assert_eq!(bits(&world, ship), 256);
    assert_eq!(looked_to(&world), before);
    // They are the searches of the orbit the ship is on now, so the next tick goes on with them.
    let orbit = orbit_of(&world, ship);
    assert!(world.approaches[&ship].are_for(&orbit, world.sky_ahead()));
    tick_at(&mut world, ticks(10) + 1, 20);
    assert!(looked_to(&world).compare(before).is_gt());
    assert!(rail_of(&world, ship).is_some());
}

#[test]
fn a_push_leaves_a_planned_ship_at_128_bits_for_nothing_is_asked_of_its_new_path() {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    world.periapsis_accuracy = ABSURDLY_FINE;
    // (A push stays on a rail for a ship that weighs something.)
    world.set_grid_mass(ship, 5.0e3, [0.0; 3]).unwrap();
    plan_past_the_moon(&mut world, ship);
    assert_eq!(bits(&world, ship), 256);
    tick_with_the_rules_at(&mut world, 1, 20);
    world
        .apply_grid_force(ship, [10.0, 0.0, 0.0], None)
        .unwrap();
    tick_with_the_rules_at(&mut world, 2, 20);
    let orbit = orbit_of(&world, ship);
    assert_eq!(orbit.since, Some(RailTime::of_tick(2, 20)), "it was pushed");
    assert_eq!((orbit.width_bits(), orbit.predicted), (128, 0));
}

/// How far the last rail of the path past the moon worked out in 128 bits is from the same worked out in 256, at its nearest point.
fn what_128_bits_miss() -> f64 {
    let (mut world, ship) = a_world_with_a_ship_to_plan_with();
    plan_past_the_moon(&mut world, ship);
    let narrow = world.predicted_path(ship, start()).unwrap();
    let wider = orbit_of(&world, ship).with_width(256).unwrap();
    world
        .set_grid_rail(
            ship,
            Some(Rail {
                spin: None,
                orbit: Some(wider),
            }),
        )
        .unwrap();
    let wide = world.predicted_path(ship, start()).unwrap();
    assert_eq!((narrow.rails.len(), wide.rails.len()), (3, 3));
    narrow.rails[2]
        .orbit
        .apart_at_periapsis(&wide.rails[2].orbit, wide.rails[2].from)
        .unwrap()
}

#[test]
fn a_check_demands_a_thousand_times_finer_than_the_standard_so_that_the_checks_of_a_journey_add_up_to_less_than_it()
 {
    let missed = what_128_bits_miss();
    assert!(missed > 0.0 && missed < 1.0e-20, "{missed}");
    for (standard, expected) in [(missed * 100.0, 256), (missed * 10_000.0, 128)] {
        let (mut world, ship) = a_world_with_a_ship_to_plan_with();
        world.periapsis_accuracy = standard;
        plan_past_the_moon(&mut world, ship);
        assert_eq!(bits(&world, ship), expected, "standard {standard}");
    }
}

#[test]
fn the_width_falls_on_the_way_into_a_sphere_as_on_the_way_out() {
    // One change asked for: none is left once the ship is in the moon's sphere.
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    world.set_rail_settings(RailSettings::default().with_fewest_rails_shown(1).unwrap());
    let ship = a_ship_that_flies_past(&mut world, planet);
    world.periapsis_accuracy = ABSURDLY_FINE;
    assert_eq!(world.continue_prediction(ship, start()), Some(1));
    assert_eq!(bits(&world, ship), 256);
    let mut tick = 0;
    while world.rail_work().hand_overs < 1 {
        tick += 1;
        tick_at(&mut world, tick, 20);
    }
    assert_eq!(orbit_of(&world, ship).around, Centre::Grid(moon));
    assert_eq!(bits(&world, ship), 128);
}
