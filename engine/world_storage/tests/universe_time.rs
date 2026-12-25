//! The three times of a world (`docs/specs/time-warp-spec.md`, section 3). **Play time** is the clock: a tick a tick, never set, what bans and timers are counted in (see
//! `clock.rs`). **Elapsed time** only goes forward and is what grows, burns and carries ships round their orbits. The **sky date** is where the planets, moons and sun are, and
//! can be set to any date, forward or back.

use voxel_space::{BrickBox, BrickCoordinate, Displacement, GridId};
use world_storage::container::{read_container, write_container};
use world_storage::engine_sections::{
    SUPPORTED_VERSION, decode_universe_time, encode_universe_time, universe_time_id,
};
use world_storage::rail::{Centre, Orbit, Rail, RailTime, RailTimes};
use world_storage::test_support::{ALL_PLUGINS, Game, sample_world};
use world_storage::{GridTerrain, LoadError, Section, WorldData, WorldTimes};

const TICKS_A_SECOND: u32 = 20;

fn times(play: u64, elapsed: u64, sky_date: i64) -> WorldTimes {
    WorldTimes {
        play,
        elapsed,
        sky_date,
    }
}

fn section_of(bytes: &[u8]) -> Option<Section> {
    read_container(bytes)
        .unwrap()
        .into_iter()
        .find(|section| section.identifier == universe_time_id())
}

#[test]
fn a_new_world_has_its_three_times_together_and_a_tick_that_passes_moves_all_of_them() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    assert_eq!(world.times(), times(0, 0, 0));
    world.advance_clock(5);
    assert_eq!(world.times(), times(5, 5, 5));
    assert_eq!(world.elapsed_time(), 5);
    assert_eq!(world.sky_date(), 5);
    // A world that is begun at a time (a game that starts in the morning) begins all three there.
    world.set_clock(300);
    assert_eq!(world.times(), WorldTimes::starting_at(300));
    assert_eq!(world.times(), times(300, 300, 300));
}

#[test]
fn a_date_set_forward_advances_elapsed_time_by_as_much_and_one_set_back_moves_only_the_sky() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    world.advance_clock(100);
    world.set_date(1_100);
    assert_eq!(world.times(), times(100, 1_100, 1_100));
    world.set_date(-500);
    assert_eq!(world.times(), times(100, 1_100, -500), "nothing un-grows");
    world.advance_clock(1);
    assert_eq!(world.times(), times(101, 1_101, -499));
    world.set_date(-400);
    assert_eq!(
        world.times(),
        times(101, 1_200, -400),
        "forward again counts again, from where the sky was"
    );
    world.set_date(-400);
    assert_eq!(world.times(), times(101, 1_200, -400));
    // It does not overflow, however far the date is moved.
    world.set_date(i64::MIN);
    world.set_date(i64::MAX);
    assert_eq!(world.sky_date(), i64::MAX);
    assert_eq!(world.elapsed_time(), u64::MAX);
    assert_eq!(world.clock(), 101, "play time is not a date");
    world.advance_clock(1);
    assert_eq!(world.times(), times(102, u64::MAX, i64::MAX));
}

#[test]
fn a_world_whose_date_was_never_set_saves_as_it_always_did() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    assert!(section_of(&game.save(&world)).is_none(), "at tick 0");
    world.advance_clock(1_000);
    assert!(section_of(&game.save(&world)).is_none(), "after ticks");
}

#[test]
fn a_date_that_was_set_is_in_the_file_as_how_far_it_is_from_play_time() {
    let mut game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    for (play, elapsed, sky_date) in [
        (10, 1_010, 1_010),
        (10, 1_010, -5),
        (500, 500, 400),
        (0, 7, 0),
        (9, 4, 4),
    ] {
        world.set_times(times(play, elapsed, sky_date));
        let bytes = game.save(&world);
        let section = section_of(&bytes).expect("a date that is not play time is kept");
        // (The differences, so that a file played on by a build that does not know the section, which keeps it as it is, stays as far ahead as it was.)
        assert_eq!(
            decode_universe_time(&section.payload).unwrap(),
            (
                i64::try_from(elapsed).unwrap() - i64::try_from(play).unwrap(),
                sky_date - i64::try_from(elapsed).unwrap(),
                0
            )
        );
        let (loaded, _) = game.load(&bytes).unwrap();
        assert_eq!(loaded.times(), times(play, elapsed, sky_date));
        assert_eq!(game.save(&loaded), bytes);
    }
}

#[test]
fn when_the_sky_was_last_set_back_is_the_elapsed_time_of_then_and_is_kept() {
    let mut game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    world.set_times(times(10, 1_000, 500));
    assert_eq!(world.sky_set_back_at(), 0);
    world.set_date(900);
    assert_eq!(world.sky_set_back_at(), 0, "forward");
    world.set_date(900);
    assert_eq!(world.sky_set_back_at(), 0, "to where it is");
    world.set_date(100);
    assert_eq!(world.sky_set_back_at(), 1_400);
    let bytes = game.save(&world);
    let (loaded, _) = game.load(&bytes).unwrap();
    assert_eq!(loaded.sky_set_back_at(), 1_400);
    assert_eq!(game.save(&loaded), bytes);
    // Set forward again, so that the three times are as they were before anything was set: what was set back is still said.
    let mut level = sample_world(&game);
    level.set_clock(50);
    level.set_date(10);
    level.set_times(times(50, 50, 50));
    let (loaded, _) = game.load(&game.save(&level)).unwrap();
    assert_eq!(loaded.sky_set_back_at(), 50);
}

#[test]
fn a_description_for_a_client_has_no_times_in_it() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    world.set_date(99);
    let description = world.describe(&game.registries()).unwrap();
    assert!(section_of(&description).is_none());
}

#[test]
fn a_damaged_section_or_one_of_a_newer_version_is_refused() {
    for offsets in [(0, 0), (1, -1), (i64::MAX, i64::MIN), (-7, 1 << 40)] {
        for set_back_at in [0, 1, u64::MAX] {
            assert_eq!(
                decode_universe_time(&encode_universe_time(offsets.0, offsets.1, set_back_at))
                    .unwrap(),
                (offsets.0, offsets.1, set_back_at)
            );
        }
    }
    let bytes = encode_universe_time(300, -300, 0);
    assert!(decode_universe_time(&bytes[..bytes.len() - 1]).is_err());
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(decode_universe_time(&longer).is_err(), "trailing bytes");
    assert!(decode_universe_time(&[]).is_err(), "empty");

    let mut game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    world.set_date(5);
    let mut sections = read_container(&game.save(&world)).unwrap();
    for section in &mut sections {
        if section.identifier == universe_time_id() {
            section.version = SUPPORTED_VERSION + 1;
        }
    }
    assert!(matches!(
        game.load(&write_container(&sections)),
        Err(LoadError::UnsupportedEngineSection { .. })
    ));
}

/// A planet (a ship with terrain) that goes round a point, and a ship without that goes round it.
fn planet_and_ship(game: &Game) -> (WorldData, GridId, GridId) {
    let mut world = game.new_world();
    let mut planet = game.sample_ship(&world, 0);
    planet.terrain = Some(GridTerrain {
        generator: terrain::GeneratorId::from_raw(0),
        extent: BrickBox::around(BrickCoordinate::ORIGIN, 1),
        mass: 1.0e20,
        atmosphere_radius: 0.0,
    });
    let planet = world.grids_mut().create(planet);
    let ship = game.sample_ship(&world, 0);
    let ship = world.grids_mut().create(ship);
    let orbit = |around, radius, period| Rail {
        spin: None,
        orbit: Some(
            Orbit::elliptical(around, [0.0, 1.0, 0.0], radius, 1.0, 0.0, period, 0.25)
                .expect("an orbit"),
        ),
    };
    world.grids_mut().get_mut(planet).unwrap().rail =
        Some(orbit(Centre::Point([0.0; 3]), 1.0e9, 4_000.0));
    world.grids_mut().get_mut(ship).unwrap().rail = Some(orbit(Centre::Grid(planet), 1.0e6, 700.0));
    (world, planet, ship)
}

fn from_planet_to_ship(world: &WorldData, planet: GridId, ship: GridId) -> Displacement {
    let place = |id| world.grids().get(id).unwrap().pose.position;
    place(planet).displacement_to(place(ship))
}

#[test]
fn a_planet_is_put_where_its_rail_has_it_at_the_sky_date_and_a_ship_at_the_elapsed_time() {
    let game = Game::new(&ALL_PLUGINS);
    let (mut mixed, planet, ship) = planet_and_ship(&game);
    let (mut by_sky, ..) = planet_and_ship(&game);
    let (mut by_elapsed, ..) = planet_and_ship(&game);
    let now = times(3, 12_345, -6_789);
    let sky = RailTime::of_date(now.sky_date, TICKS_A_SECOND);
    let elapsed = RailTime::of_tick(now.elapsed, TICKS_A_SECOND);
    assert!(
        mixed
            .put_ships_on_their_rails(RailTimes::of(now, TICKS_A_SECOND))
            .is_empty()
    );
    assert!(by_sky.put_ships_on_their_rails(sky).is_empty());
    assert!(by_elapsed.put_ships_on_their_rails(elapsed).is_empty());
    let place = |world: &WorldData, id| world.grids().get(id).unwrap().pose.position;
    assert_eq!(place(&mixed, planet), place(&by_sky, planet));
    assert_ne!(place(&mixed, planet), place(&by_elapsed, planet));
    // (Not to the bit: the ship's place is its planet's place and its offset from it, added, and the planets of the two worlds are not in the same place.)
    let off = |other: &WorldData| {
        let first = from_planet_to_ship(&mixed, planet, ship).in_voxels();
        let second = from_planet_to_ship(other, planet, ship).in_voxels();
        (0..3)
            .map(|axis| (first[axis] - second[axis]).abs())
            .fold(0.0, f64::max)
    };
    assert!(
        off(&by_elapsed) < 1.0e-6,
        "the ship is as far round its orbit as time has gone, whatever the date: {}",
        off(&by_elapsed)
    );
    assert!(off(&by_sky) > 1_000.0, "{}", off(&by_sky));
}

#[test]
fn a_rail_is_followed_back_before_the_world_began() {
    let game = Game::new(&ALL_PLUGINS);
    let (mut before, planet, _) = planet_and_ship(&game);
    let (mut after, ..) = planet_and_ship(&game);
    // (The planet's year is 4,000 seconds, 80,000 ticks.)
    before.put_ships_on_their_rails(RailTime::of_date(-30_000, TICKS_A_SECOND));
    after.put_ships_on_their_rails(RailTime::of_tick(50_000, TICKS_A_SECOND));
    let place = |world: &WorldData| world.grids().get(planet).unwrap().pose.position;
    let apart = place(&before).displacement_to(place(&after)).in_voxels();
    assert!(
        apart.iter().all(|part| part.abs() < 1.0e-3),
        "a whole year apart: {apart:?}"
    );
}

#[test]
fn a_sky_date_is_said_from_the_day_the_world_began_and_claims_no_calendar() {
    use world_storage::describe_sky_date;
    assert_eq!(describe_sky_date(0, 20), "the day the world began");
    assert_eq!(
        describe_sky_date(20, 20),
        "1.0 seconds after the day the world began"
    );
    assert_eq!(
        describe_sky_date(-20 * 3_600 * 5, 20),
        "5.0 hours before the day the world began"
    );
    assert_eq!(
        describe_sky_date(631_152_000 * 3, 20),
        "3.0 years after the day the world began"
    );
    assert_eq!(
        describe_sky_date(20 * 86_400 * 10, 20),
        "10.0 days after the day the world began"
    );
}
