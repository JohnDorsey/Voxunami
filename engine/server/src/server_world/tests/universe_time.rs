//! A world whose date is set (`docs/specs/time-warp-spec.md`): the planets go by the sky date and ships round their orbits by the elapsed time, what a planet carries goes with
//! it, and a ship that leaves a planet's sphere starts from where the planet is at the sky date.

use super::coasting_ships::{PULL, orbit_of, rail_of, ship_at, space};
use super::exit_ships::{
    PLANET_DISTANCE, PLANET_MASS, STAR_MASS, a_ship_round, a_ship_that_goes_out_of_the_sphere,
    a_star_and_a_planet, circular_speed, position_of, the_sphere_of,
};
use super::*;

/// Where the second grid is from the first, in voxels.
fn apart(world: &ServerWorld, from: GridId, to: GridId) -> [f64; 3] {
    position_of(world, from)
        .displacement_to(position_of(world, to))
        .in_voxels()
}

fn length(vector: [f64; 3]) -> f64 {
    libm::sqrt(vector.iter().map(|part| part * part).sum())
}

fn difference(first: [f64; 3], second: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|axis| first[axis] - second[axis]))
}

/// A tick of 20 a second in which nothing but the rails happens. (Not by `set_clock`, which would put the date back with it.)
fn pass_a_tick(world: &mut ServerWorld) {
    world.data.advance_clock(1);
    world.apply_rails(20);
}

#[test]
fn a_date_set_forward_or_back_takes_what_a_planet_carries_along_and_leaves_it_where_it_stood() {
    let (mut world, walker) = world_with_a_walker();
    let planet = planet_on(
        &mut world,
        100,
        1.0e20,
        Some(orbit_about(Centre::Point([0.0; 3]), 1.0e6, 1.0e5)),
    );
    world.apply_rails(20);
    let near = voxels_from(&world, planet, [100.0, 3_000.0, -50.0]);
    let walker = walker_in_the_level(&mut world, &walker, near);
    let stands = |world: &ServerWorld| {
        position_of(world, planet)
            .displacement_to(world.entities().get(walker).unwrap().pose.position)
            .in_voxels()
    };
    let (stood, started_at) = (stands(&world), position_of(&world, planet));
    // Years ahead, then long before the world began.
    for date in [12_345_678, -5_000_000] {
        world.set_date(date);
        world.apply_rails(20);
        assert!(
            length(
                started_at
                    .displacement_to(position_of(&world, planet))
                    .in_voxels()
            ) > 1_000.0,
            "{date}: the planet is elsewhere"
        );
        assert!(
            difference(stands(&world), stood) < 1.0e-6,
            "{date}: {:?} against {stood:?}",
            stands(&world)
        );
    }
}

#[test]
fn a_ship_keeps_its_place_on_its_orbit_when_the_date_is_set_back_and_goes_on_round_when_it_is_set_forward()
 {
    let (mut world, _, planet) = a_star_and_a_planet();
    let distance = 9_000.0;
    let ship = a_ship_round(
        &mut world,
        planet,
        PLANET_MASS,
        [distance, 0.0, 0.0],
        [0.0, 0.0, circular_speed(PULL * PLANET_MASS, distance)],
    );
    for _ in 0..100 {
        pass_a_tick(&mut world);
    }
    let (round, planet_at) = (apart(&world, planet, ship), position_of(&world, planet));
    world.set_date(-1_000_000);
    world.apply_rails(20);
    assert_eq!(world.data().elapsed_time(), 100, "nothing went back");
    assert!(
        length(
            planet_at
                .displacement_to(position_of(&world, planet))
                .in_voxels()
        ) > 1_000.0
    );
    assert!(difference(apart(&world, planet, ship), round) < 1.0e-6);
    // Ten seconds on: the elapsed time goes on by them, and the ship round the planet.
    world.set_date(-999_800);
    world.apply_rails(20);
    assert_eq!(world.data().elapsed_time(), 300);
    assert!(difference(apart(&world, planet, ship), round) > 1_000.0);
}

#[test]
fn a_ship_that_leaves_a_sphere_after_the_date_was_set_back_starts_from_where_the_planet_is() {
    let (mut world, star, planet) = a_star_and_a_planet();
    let ship = a_ship_that_goes_out_of_the_sphere(&mut world, planet);
    // Half a year of the planet back: it is on the other side of the star from where the elapsed time would have it.
    let year = 2.0 * std::f64::consts::PI * PLANET_DISTANCE
        / circular_speed(PULL * STAR_MASS, PLANET_DISTANCE);
    world.set_date(-((year * 0.5 * 20.0) as i64));
    world.apply_rails(20);
    let orbit = orbit_of(&world, ship);
    let instant = orbit
        .leaves_at(the_sphere_of(&world, planet), orbit.since.unwrap())
        .unwrap()
        .expect("it leaves");
    let seconds = instant.units() as f64 / f64::from(instant.units_per_second());
    let tick_after = (seconds * 20.0).ceil() as u64;
    while world.data().elapsed_time() < tick_after {
        pass_a_tick(&mut world);
    }
    assert_eq!(world.rail_work().hand_overs, 1);
    assert_eq!(orbit_of(&world, ship).around, Centre::Grid(star));
    // It has only just left: it is at the sphere's edge from the planet, not across the system from it.
    let from_the_planet = length(apart(&world, planet, ship));
    let sphere = the_sphere_of(&world, planet);
    assert!(
        (from_the_planet / sphere - 1.0).abs() < 0.05,
        "{from_the_planet} from the planet, whose sphere is {sphere}"
    );
}

#[test]
fn a_level_whose_rails_were_put_is_put_again_when_it_is_asked_after_the_date_was_set() {
    let (mut world, _, planet) = a_star_and_a_planet();
    world.wake_level(LevelIndex::MAIN);
    assert!(world.level_is_placed(LevelIndex::MAIN));
    let before = position_of(&world, planet);
    // Back, so that the sky alone moves: the elapsed time is what it was.
    world.set_date(-1_000_000);
    assert!(!world.level_is_placed(LevelIndex::MAIN));
    assert!(!world.rails_of_a_level_are_placed(LevelIndex::MAIN));
    world.wake_level(LevelIndex::MAIN);
    assert!(world.level_is_placed(LevelIndex::MAIN));
    assert_ne!(position_of(&world, planet), before);
}

#[test]
fn a_free_ship_that_goes_on_a_rail_after_a_date_was_set_goes_on_from_where_it_is() {
    let run = |date: Option<i64>| {
        let (mut world, planet) = space();
        let ship = ship_at(
            &mut world,
            [10_000.0, 0.0, 0.0],
            [0.0, 0.0, circular_speed(PULL * 1.0e22, 10_000.0)],
        );
        if let Some(date) = date {
            world.set_date(date);
        }
        for _ in 0..200 {
            world.data.advance_clock(1);
            world.update_coasting(20);
            world.apply_rails(20);
        }
        assert!(rail_of(&world, ship).is_some(), "it coasts");
        apart(&world, planet, ship)
    };
    // (The planet of this world is held where it is, so the date changes nothing about where the ship ought to be.)
    let (after_a_date, without) = (run(Some(10_000_000)), run(None));
    assert!(
        difference(after_a_date, without) < 1.0e-3,
        "{after_a_date:?} against {without:?}"
    );
}
