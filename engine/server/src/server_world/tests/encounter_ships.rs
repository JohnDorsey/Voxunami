//! Ships that come into the sphere of influence of a moon (`docs/specs/time-warp-spec.md`, phase 5): a ship on a rail round a planet whose path crosses the moon's sphere
//! goes on the rail round the moon **at the instant it crosses**, however many ticks that is from the one before, and comes out again the same way.
//!
//! The world is the star, the planet and the moon of `exit_ships.rs`: the moon goes round the planet 30,000 voxels out, from +x toward +y, its sphere is 1,893 voxels
//! and its air (its ground and a margin) 384.

use super::coasting_ships::{PULL, orbit_of, rail_of};
use super::exit_ships::*;
use super::*;
use crate::PredictionEnd;

/// The seconds of the clock of these worlds in ticks of 20 a second.
const fn ticks(seconds: u64) -> u64 {
    seconds * 20
}

/// The angle a second the moon goes round at.
fn moon_rate() -> f64 {
    let mu = PULL * PLANET_MASS;
    libm::sqrt(mu / (MOON_DISTANCE * MOON_DISTANCE * MOON_DISTANCE))
}

/// A ship on an ellipse from 9,000 voxels to `far`, in the moon's plane, whose far end is where the moon is when the ship gets there, `late` radians of the moon's
/// path further on. It reaches the far end after some 14 seconds and is back at its near end after 28.
fn a_ship_that_meets_the_moon(
    world: &mut ServerWorld,
    planet: GridId,
    far: f64,
    late: f64,
) -> GridId {
    let mu = PULL * PLANET_MASS;
    let axis = (9_000.0 + far) / 2.0;
    let to_the_far_end = std::f64::consts::PI * libm::sqrt(axis * axis * axis / mu);
    let angle = moon_rate() * to_the_far_end - std::f64::consts::PI + late;
    let (sine, cosine) = (libm::sin(angle), libm::cos(angle));
    let speed = libm::sqrt(mu * (2.0 / 9_000.0 - 1.0 / axis));
    a_ship_round(
        world,
        planet,
        PLANET_MASS,
        [9_000.0 * cosine, 9_000.0 * sine, 0.0],
        [-speed * sine, speed * cosine, 0.0],
    )
}

/// One that passes 1,000 voxels outside the moon: into its sphere and out again.
pub(super) fn a_ship_that_flies_past(world: &mut ServerWorld, planet: GridId) -> GridId {
    a_ship_that_meets_the_moon(world, planet, 31_000.0, 0.0)
}

/// An ellipse from 9,000 to 31,000 in a plane across the moon's, with both ends out of it: at the distance of the moon it is never near the moon.
fn a_ship_that_comes_as_high_and_never_near(world: &mut ServerWorld, planet: GridId) -> GridId {
    let mu = PULL * PLANET_MASS;
    let speed = libm::sqrt(mu * (2.0 / 9_000.0 - 1.0 / 20_000.0));
    a_ship_round(
        world,
        planet,
        PLANET_MASS,
        [0.0, 0.0, 9_000.0],
        [speed, 0.0, 0.0],
    )
}

/// How far apart two orbits round one centre have their bodies at a time.
fn apart(first: &Orbit, second: &Orbit, time: RailTime) -> f64 {
    let place = |orbit: &Orbit| {
        let rail = Rail {
            spin: None,
            orbit: Some(orbit.clone()),
        };
        rail.state(time, [0.0; 3], [0.0; 3])
            .position
            .expect("a rail with an orbit has a place")
    };
    let (a, b) = (place(first), place(second));
    size([0, 1, 2].map(|axis| a[axis] - b[axis]))
}

/// Ticks until the ship goes round something else than it does, and says the tick.
fn run_until_it_goes_round_another(world: &mut ServerWorld, ship: GridId, from: u64) -> u64 {
    let around = orbit_of(world, ship).around;
    for tick in from..from + ticks(60) {
        tick_at(world, tick, 20);
        if orbit_of(world, ship).around != around {
            return tick;
        }
    }
    panic!("it goes on round {around:?}");
}

#[test]
fn a_ship_that_comes_into_a_moons_sphere_goes_round_the_moon_from_the_instant_it_crosses() {
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    let before = orbit_of(&world, ship);
    let moons = orbit_of(&world, moon);
    let sphere = the_sphere_of(&world, moon);
    assert!((sphere - 1_893.0).abs() < 1.0, "{sphere}");
    let tick = run_until_it_goes_round_another(&mut world, ship, 1);
    assert!(tick > ticks(10) && tick < ticks(15), "{tick}");
    let after = orbit_of(&world, ship);
    assert_eq!(after.around, Centre::Grid(moon));
    let instant = after.since.unwrap();
    // The instant is in the tick before the one that saw it, and is the first at which the ship is in the sphere.
    assert!(instant.compare(RailTime::of_tick(tick - 1, 20)).is_gt());
    assert!(instant.compare(RailTime::of_tick(tick, 20)).is_le());
    assert!(apart(&before, &moons, instant) <= sphere);
    let units = u64::try_from(instant.units() - 1).unwrap();
    let just_before = RailTime::of_tick(units, instant.units_per_second());
    assert!(apart(&before, &moons, just_before) > sphere * (1.0 - 2.0e-9));
    // And the orbit is the one the pure function makes from that instant.
    let expected = before
        .handed_down_between(moon, &moons, instant, PULL * MOON_MASS, instant, 65_536)
        .unwrap();
    assert_eq!(after, expected);
    assert_eq!(after.changes, 1);
    assert_eq!(world.rail_work().hand_overs, 1);
    assert!(world.rail_work().approach_looks > 0);
}

#[test]
fn it_comes_out_of_the_moons_sphere_and_goes_round_the_planet_on_another_path() {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    let before = orbit_of(&world, ship);
    run_until(&mut world, 20, 20);
    let after = orbit_of(&world, ship);
    assert_eq!(after.around, Centre::Grid(planet));
    assert_eq!(after.changes, 2);
    assert_eq!(world.rail_work().hand_overs, 2);
    // The moon has given it something: the orbit is not the one it was on.
    assert!(
        (after.farthest_distance() - before.farthest_distance()).abs() > 100.0,
        "{} for {}",
        after.farthest_distance(),
        before.farthest_distance()
    );
}

#[test]
fn the_path_past_a_moon_is_the_same_at_any_tick_rate_and_for_a_ship_nothing_looked_at() {
    let mut results = Vec::new();
    for ticks_per_second in [20, 100, 7] {
        let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
        let ship = a_ship_that_flies_past(&mut world, planet);
        run_until(&mut world, 20, ticks_per_second);
        results.push((orbit_of(&world, ship), position_of(&world, ship)));
        assert_eq!(
            world.rail_work().hand_overs,
            2,
            "{ticks_per_second} a second"
        );
    }
    // The clock jumps over the whole of the visit, as at a time warp.
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    tick_at(&mut world, ticks(20), 20);
    assert_eq!(world.rail_work().hand_overs, 2, "one jump");
    results.push((orbit_of(&world, ship), position_of(&world, ship)));
    for (other, position) in &results[1..] {
        assert_eq!(*other, results[0].0);
        assert_eq!(*position, results[0].1);
    }
}

#[test]
fn with_the_rules_of_coasting_asked_every_tick_it_stays_on_rails_all_the_way_past() {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    for tick in 1..=ticks(20) {
        tick_with_the_rules_at(&mut world, tick, 20);
        assert!(rail_of(&world, ship).is_some(), "tick {tick}");
    }
    assert_eq!(world.rail_work().hand_overs, 2);
}

#[test]
fn a_ship_that_never_comes_as_far_out_as_a_moon_is_not_searched_for_at_all() {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let speed = circular_speed(PULL * PLANET_MASS, 9_000.0);
    a_ship_round(
        &mut world,
        planet,
        PLANET_MASS,
        [0.0, 9_000.0, 0.0],
        [speed, 0.0, 0.0],
    );
    run_until(&mut world, 30, 20);
    assert_eq!(world.rail_work().approach_looks, 0);
    assert_eq!(world.rail_work().hand_overs, 0);
}

#[test]
fn a_ship_that_is_far_behind_is_looked_at_a_piece_at_a_time_and_keeps_its_rail_meanwhile() {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_comes_as_high_and_never_near(&mut world, planet);
    let before = orbit_of(&world, ship);
    // Some eighteen thousand times round at once.
    let now = ticks(500_000);
    tick_with_the_rules_at(&mut world, now, 20);
    let first = world.rail_work().approach_looks;
    // (Three placings of the rails in a tick with the rules: none takes more than its room.)
    assert!(first > 0 && first <= 6_000, "{first}");
    let mut looks = first;
    let mut placings = 0;
    loop {
        tick_with_the_rules_at(&mut world, now, 20);
        assert_eq!(orbit_of(&world, ship), before, "it keeps the rail it is on");
        let done = world.rail_work().approach_looks;
        if done == looks {
            break;
        }
        looks = done;
        placings += 1;
        assert!(placings < 1_000, "it never catches up");
    }
    assert!(placings > 10, "{placings}");
    assert_eq!(world.rail_work().hand_overs, 0);
}

#[test]
fn a_ship_inside_a_sphere_that_has_not_been_looked_at_that_far_keeps_its_rail_and_is_handed_down_when_it_is()
 {
    // The room for looks is as small as it gets, and the clock jumps to the middle of the visit: the ship is put inside the sphere on its old orbit for a while.
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    world.most_looks_at_once = 1;
    let inside = ticks(14);
    tick_with_the_rules_at(&mut world, inside, 20);
    assert_eq!(
        orbit_of(&world, ship).around,
        Centre::Grid(planet),
        "it is not found at once"
    );
    for _ in 0..1_000 {
        tick_with_the_rules_at(&mut world, inside, 20);
        assert!(rail_of(&world, ship).is_some(), "it is not taken off");
        if orbit_of(&world, ship).around == Centre::Grid(moon) {
            break;
        }
    }
    let late = orbit_of(&world, ship);
    assert_eq!(late.around, Centre::Grid(moon));
    // The same as for one that was looked at as far as it went.
    let (mut unhurried, _, planet, _) = a_star_a_planet_and_a_moon();
    let same_ship = a_ship_that_flies_past(&mut unhurried, planet);
    tick_at(&mut unhurried, inside, 20);
    assert_eq!(orbit_of(&unhurried, same_ship), late);
}

#[test]
fn a_ship_on_its_way_into_a_moons_air_comes_down_there() {
    // It passes 100 voxels from the moon's middle: under the 384 of its air.
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_meets_the_moon(&mut world, planet, 30_100.0, 0.0);
    let from_the_moon = |world: &ServerWorld| {
        size(
            position_of(world, moon)
                .displacement_to(position_of(world, ship))
                .in_voxels(),
        )
    };
    let mut came_down = None;
    for tick in 1..=ticks(20) {
        tick_at(&mut world, tick, 20);
        if rail_of(&world, ship).is_none() {
            came_down = Some(tick);
            break;
        }
    }
    let came_down = came_down.expect("it comes into the air");
    assert!(came_down > ticks(10), "{came_down}");
    // (Where the last tick put it: within a tick of its way from the top of the air.)
    let distance = from_the_moon(&world);
    assert!((distance - 384.0).abs() < 250.0, "{distance}");
    // A clock that jumps over it puts the ship at the top of the air.
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_meets_the_moon(&mut world, planet, 30_100.0, 0.0);
    tick_at(&mut world, ticks(20), 20);
    assert!(rail_of(&world, ship).is_none());
    let distance = size(
        position_of(&world, moon)
            .displacement_to(position_of(&world, ship))
            .in_voxels(),
    );
    assert!((distance - 384.0).abs() < 1.0, "{distance}");
}

fn size(vector: [f64; 3]) -> f64 {
    libm::sqrt(vector.iter().map(|part| part * part).sum())
}

#[test]
fn a_sky_set_back_does_not_make_a_ship_meet_a_moon_where_it_has_already_been() {
    // The moon is two radians of its path behind where the ship would meet it: they pass at different times.
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_meets_the_moon(&mut world, planet, 31_000.0, 2.0);
    let before = orbit_of(&world, ship);
    run_until(&mut world, 30, 20);
    assert_eq!(world.rail_work().hand_overs, 0);
    // The sky goes back by so much that the moon would have been in the ship's way at its far end, fourteen seconds in.
    let month = std::f64::consts::TAU / moon_rate();
    let back = month - 2.0 / moon_rate();
    let date = world.data().sky_date() - (back * 20.0) as i64;
    world.data.set_date(date);
    for tick in ticks(30) + 1..=ticks(32) {
        world.data.advance_at_rate(1);
        world.apply_rails(20);
        assert_eq!(orbit_of(&world, ship), before, "tick {tick}");
    }
    assert_eq!(world.rail_work().hand_overs, 0);
}

#[test]
fn a_moon_that_grows_is_met_where_its_new_sphere_is() {
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    let before = orbit_of(&world, ship);
    let moons = orbit_of(&world, moon);
    run_from_to(&mut world, 1, ticks(5), 20);
    let small = the_sphere_of(&world, moon);
    world
        .set_grid_mass(moon, MOON_MASS * 8.0, [0.0; 3])
        .unwrap();
    let large = the_sphere_of(&world, moon);
    assert!(large > 2.0 * small, "{large} for {small}");
    run_until_it_goes_round_another(&mut world, ship, ticks(5) + 1);
    let instant = orbit_of(&world, ship).since.unwrap();
    let distance = apart(&before, &moons, instant);
    assert!((distance - large).abs() < 1.0, "{distance} for {large}");
}

#[test]
fn a_predicted_path_goes_into_the_moons_sphere_and_out_again_as_the_ship_does() {
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    let predicted = world.predicted_path(ship, start()).expect("on a rail");
    assert_eq!(predicted.rails.len(), 3);
    assert_eq!(predicted.rails[0].orbit.around, Centre::Grid(planet));
    assert_eq!(predicted.rails[1].orbit.around, Centre::Grid(moon));
    assert_eq!(predicted.rails[2].orbit.around, Centre::Grid(planet));
    // Nothing was done to the ship, or to what is kept of it.
    assert_eq!(world.rail_work().hand_overs, 0);
    run_until_it_goes_round_another(&mut world, ship, 1);
    assert_eq!(orbit_of(&world, ship), predicted.rails[1].orbit);
    assert_eq!(predicted.rails[0].until, predicted.rails[1].orbit.since);
    run_until(&mut world, 20, 20);
    assert_eq!(orbit_of(&world, ship), predicted.rails[2].orbit);
}

#[test]
fn a_predicted_path_that_meets_no_moon_as_far_as_it_is_searched_says_so() {
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_comes_as_high_and_never_near(&mut world, planet);
    let predicted = world.predicted_path(ship, start()).expect("on a rail");
    assert_eq!(predicted.rails.len(), 1);
    assert_eq!(predicted.rails[0].until, None);
    assert_eq!(predicted.end, PredictionEnd::NothingAsFarAsSearched);
}

#[test]
fn a_ship_that_comes_into_air_that_reaches_past_a_moons_sphere_comes_down_and_is_not_handed_to_and_fro()
 {
    // A light moon: its pull reaches 146 voxels and its air 384.
    let light = 1.0e16;
    let meet = || {
        let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
        world.set_grid_mass(moon, light, [0.0; 3]).unwrap();
        assert!(the_sphere_of(&world, moon) < 200.0);
        let ship = a_ship_that_meets_the_moon(&mut world, planet, 30_200.0, 0.0);
        (world, moon, ship)
    };
    let (mut world, moon, ship) = meet();
    tick_at(&mut world, ticks(20), 20);
    assert!(rail_of(&world, ship).is_none());
    assert_eq!(world.rail_work().hand_overs, 0);
    let distance = size(
        position_of(&world, moon)
            .displacement_to(position_of(&world, ship))
            .in_voxels(),
    );
    assert!((distance - 384.0).abs() < 1.0, "{distance}");
    // The prediction says so beforehand.
    let (world, _, ship) = meet();
    let predicted = world.predicted_path(ship, start()).expect("on a rail");
    assert_eq!(predicted.rails.len(), 1);
    assert_eq!(predicted.end, PredictionEnd::ComesDown);
    assert!(predicted.rails[0].until.is_some());
}

#[test]
fn a_moon_that_grows_after_a_ship_has_gone_by_does_not_take_it_from_the_past() {
    // The ship gets no farther than 27,000: 3,000 from the moon's middle at the nearest, outside its sphere of 1,893, so it is never searched for. After it has gone
    // by, the moon grows to a sphere of 4,345, which would have held it.
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_meets_the_moon(&mut world, planet, 27_000.0, 0.0);
    let before = orbit_of(&world, ship);
    run_until(&mut world, 18, 20);
    assert_eq!(world.rail_work().hand_overs, 0);
    world
        .set_grid_mass(moon, MOON_MASS * 8.0, [0.0; 3])
        .unwrap();
    assert!(the_sphere_of(&world, moon) > 4_000.0);
    run_from_to(&mut world, ticks(18) + 1, ticks(22), 20);
    assert_eq!(orbit_of(&world, ship), before);
    assert_eq!(world.rail_work().hand_overs, 0);
}

/// A ship from 9,000 voxels out toward 60,000, past the planet's sphere of 39,810, that meets the moon on its way: at the moon's distance, after some 7 seconds, and
/// leaves the planet after some 11.
fn a_ship_that_meets_the_moon_on_its_way_out(world: &mut ServerWorld, planet: GridId) -> GridId {
    let mu = PULL * PLANET_MASS;
    let (near, far) = (9_000.0, 60_000.0);
    let axis = (near + far) / 2.0;
    let ratio = (far - near) / (far + near);
    let semi_latus = axis * (1.0 - ratio * ratio);
    // How far round from its near end the ship is at the moon's distance, and when it is there.
    let round = libm::acos((semi_latus / MOON_DISTANCE - 1.0) / ratio);
    let eccentric =
        2.0 * libm::atan(libm::sqrt((1.0 - ratio) / (1.0 + ratio)) * libm::tan(round / 2.0));
    let when = (eccentric - ratio * libm::sin(eccentric)) * libm::sqrt(axis * axis * axis / mu);
    // (A little further on, so that it passes some 1,000 voxels from the middle of the moon and not through its air.)
    let angle = moon_rate() * when - round + 0.035;
    let (sine, cosine) = (libm::sin(angle), libm::cos(angle));
    let speed = libm::sqrt(mu * (2.0 / near - 1.0 / axis));
    a_ship_round(
        world,
        planet,
        PLANET_MASS,
        [near * cosine, near * sine, 0.0],
        [-speed * sine, speed * cosine, 0.0],
    )
}

#[test]
fn a_ship_whose_search_is_behind_does_not_leave_the_planet_past_a_moon_it_has_not_been_looked_at_for()
 {
    let (mut unhurried, _, planet, moon) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_meets_the_moon_on_its_way_out(&mut unhurried, planet);
    let predicted = unhurried.predicted_path(ship, start()).expect("on a rail");
    assert_eq!(predicted.rails[1].orbit.around, Centre::Grid(moon));
    tick_at(&mut unhurried, ticks(20), 20);
    // One look at a time: the clock is past the instant the ship would leave the planet long before the search has come to the moon.
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let same_ship = a_ship_that_meets_the_moon_on_its_way_out(&mut world, planet);
    world.most_looks_at_once = 1;
    tick_at(&mut world, ticks(20), 20);
    assert_eq!(orbit_of(&world, same_ship).changes, 0, "it waits");
    for _ in 0..1_000 {
        tick_at(&mut world, ticks(20), 20);
    }
    assert_eq!(orbit_of(&world, same_ship), orbit_of(&unhurried, ship));
}

#[test]
fn a_ship_that_has_changed_its_path_is_searched_for_on_the_new_one() {
    // It was on its way to the moon; a burn at 5 seconds puts it on a circle 9,000 out, which comes nowhere near.
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    run_until(&mut world, 5, 20);
    let mu = PULL * PLANET_MASS;
    let circle = Orbit::from_place(
        Centre::Grid(planet),
        [0.0, 0.0, 9_000.0],
        [circular_speed(mu, 9_000.0), 0.0, 0.0],
        mu,
        RailTime::of_tick(ticks(5), 20),
    )
    .unwrap();
    world
        .set_grid_rail(
            ship,
            Some(Rail {
                spin: None,
                orbit: Some(circle.clone()),
            }),
        )
        .unwrap();
    run_from_to(&mut world, ticks(5) + 1, ticks(30), 20);
    assert_eq!(orbit_of(&world, ship), circle);
    assert_eq!(world.rail_work().hand_overs, 0);
}

#[test]
fn with_the_sky_apart_from_the_ships_time_the_moon_is_met_where_the_sky_has_it() {
    // The sky is set back ten seconds as the world begins, and stays ten seconds behind the time the ships go by.
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    world.data.set_date(-(ticks(10) as i64));
    // (The moon is ten seconds behind, so the ship is aimed that much behind.)
    let ship = a_ship_that_meets_the_moon(&mut world, planet, 31_000.0, -moon_rate() * 10.0);
    let before = orbit_of(&world, ship);
    let moons = orbit_of(&world, moon);
    for _ in 0..ticks(15) {
        world.data.advance_clock(1);
        world.apply_rails(20);
        if orbit_of(&world, ship) != before {
            break;
        }
    }
    let after = orbit_of(&world, ship);
    assert_eq!(after.around, Centre::Grid(moon));
    let instant = after.since.unwrap();
    let moons_time = instant.moved_by_ticks(-(ticks(10) as i64), 20);
    let expected = before
        .handed_down_between(moon, &moons, moons_time, PULL * MOON_MASS, instant, 65_536)
        .unwrap();
    assert_eq!(after, expected);
}

#[test]
fn of_two_moons_a_ship_would_come_to_it_goes_to_the_one_it_comes_to_first() {
    // A second moon, made after the first, stands where the ship is after 7 seconds, on its way to the first.
    let (mut world, _, planet, _) = a_star_a_planet_and_a_moon();
    let ship = a_ship_that_flies_past(&mut world, planet);
    let at = RailTime::of_tick(ticks(7), 20);
    let rail = Rail {
        spin: None,
        orbit: Some(orbit_of(&world, ship)),
    };
    let place = rail.state(at, [0.0; 3], [0.0; 3]).position.unwrap();
    let distance = size(place);
    let mu = PULL * PLANET_MASS;
    let speed = circular_speed(mu, distance);
    let orbit = Orbit::from_place(
        Centre::Grid(planet),
        place,
        [-place[1], place[0], 0.0].map(|part| part / distance * speed),
        mu,
        at,
    )
    .unwrap();
    let second = planet_on(
        &mut world,
        10,
        MOON_MASS,
        Some(Rail {
            spin: None,
            orbit: Some(orbit),
        }),
    );
    let predicted = world.predicted_path(ship, start()).expect("on a rail");
    assert_eq!(predicted.rails[1].orbit.around, Centre::Grid(second));
}

// ---- a moon that goes by a computed series ----

/// How far round the series has the moon ahead of its ellipse.
const SERIES_AHEAD: f64 = 0.2;

/// The moon's circle, `SERIES_AHEAD` radians further round, and in and out by three hundredths twice a turn: what a computed series of the sky does to a mean orbit.
fn a_straying_moon() -> ephemeris::Ephemeris {
    use std::f64::consts::{FRAC_PI_2, PI};
    let rate = moon_rate();
    let term = |amplitude: f64, phase: f64, times: f64| ephemeris::Term {
        power: 0,
        amplitude,
        argument: [phase, times * rate, 0.0, 0.0, 0.0],
    };
    let strays = 0.015 * MOON_DISTANCE;
    ephemeris::Ephemeris {
        seconds_per_unit: 1.0,
        valid: [-1.0e9, 1.0e9],
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        shape: ephemeris::Shape::Rectangular {
            coordinates: [
                vec![
                    term(MOON_DISTANCE, SERIES_AHEAD, 1.0),
                    term(strays, 3.0 * SERIES_AHEAD - FRAC_PI_2, 3.0),
                    term(strays, SERIES_AHEAD - FRAC_PI_2, 1.0),
                ],
                vec![
                    term(MOON_DISTANCE, SERIES_AHEAD - FRAC_PI_2, 1.0),
                    term(strays, SERIES_AHEAD, 1.0),
                    term(strays, 3.0 * SERIES_AHEAD + PI, 3.0),
                ],
                Vec::new(),
            ],
            turn: Vec::new(),
        },
    }
}

/// The star, the planet and the moon, the moon going by its series, and a ship that passes it where the series has it.
fn a_ship_past_a_moon_on_a_series() -> (ServerWorld, GridId, GridId, GridId) {
    let (mut world, _, planet, moon) = a_star_a_planet_and_a_moon();
    let mut orbit = orbit_of(&world, moon);
    orbit = orbit.following(std::sync::Arc::new(a_straying_moon()));
    world
        .set_grid_rail(
            moon,
            Some(Rail {
                spin: None,
                orbit: Some(orbit),
            }),
        )
        .unwrap();
    world.apply_rails(20);
    let ship = a_ship_that_meets_the_moon(&mut world, planet, 31_000.0, SERIES_AHEAD);
    (world, planet, moon, ship)
}

#[test]
fn a_ship_comes_into_the_sphere_of_a_moon_on_a_series_where_the_series_has_the_moon() {
    let (mut world, planet, moon, ship) = a_ship_past_a_moon_on_a_series();
    let before = orbit_of(&world, ship);
    let moons = orbit_of(&world, moon);
    let ellipse = Orbit {
        series: None,
        ..moons.clone()
    };
    let sphere = the_sphere_of(&world, moon);
    let tick = run_until_it_goes_round_another(&mut world, ship, 1);
    let after = orbit_of(&world, ship);
    assert_eq!(after.around, Centre::Grid(moon));
    let instant = after.since.unwrap();
    assert!(instant.compare(RailTime::of_tick(tick - 1, 20)).is_gt());
    assert!(instant.compare(RailTime::of_tick(tick, 20)).is_le());
    // The first instant at which it is in the sphere of the moon where the series has it; where the ellipse has the moon, it is not near.
    assert!(apart(&before, &moons, instant) <= sphere);
    let units = u64::try_from(instant.units() - 1).unwrap();
    let just_before = RailTime::of_tick(units, instant.units_per_second());
    assert!(apart(&before, &moons, just_before) > sphere * (1.0 - 2.0e-9));
    assert!(apart(&before, &ellipse, instant) > 2.0 * sphere);
    // The orbit round the moon is made from where the series has the moon and how fast it goes there.
    let expected = before
        .handed_down_between(moon, &moons, instant, PULL * MOON_MASS, instant, 65_536)
        .unwrap();
    assert_eq!(after, expected);
    // Nothing moved at the crossing: the ship is as far from where the series has the moon as it was.
    let from_the_moon = Orbit {
        around: Centre::Point([0.0; 3]),
        ..after.clone()
    };
    let still = Orbit {
        around: Centre::Point([0.0; 3]),
        ..before.clone()
    };
    let here = |orbit: &Orbit| {
        let place = orbit.wide_state_at(instant).position;
        [0, 1, 2].map(|axis| place[axis].to_f64())
    };
    let (ship_was, moon_was, relative) = (here(&still), here(&moons), here(&from_the_moon));
    let moved = size([0, 1, 2].map(|axis| ship_was[axis] - moon_was[axis] - relative[axis]));
    assert!(moved < 1.0e-6, "{moved} voxels");
    // And it comes out again and goes round the planet.
    run_until(&mut world, 25, 20);
    assert_eq!(orbit_of(&world, ship).around, Centre::Grid(planet));
    assert_eq!(world.rail_work().hand_overs, 2);
}

#[test]
fn the_path_past_a_moon_on_a_series_is_the_same_at_any_tick_rate() {
    let mut results = Vec::new();
    for ticks_per_second in [20, 7] {
        let (mut world, _, _, ship) = a_ship_past_a_moon_on_a_series();
        run_until(&mut world, 25, ticks_per_second);
        assert_eq!(world.rail_work().hand_overs, 2, "{ticks_per_second}");
        results.push(orbit_of(&world, ship));
    }
    assert_eq!(results[0], results[1]);
}
