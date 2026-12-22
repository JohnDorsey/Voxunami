//! A rail of a body that goes by a computed series (`Orbit::series`, `docs/specs/time-warp-spec.md`, section 5): its ellipse says only how large its path is, and the series
//! says where it is.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use ephemeris::{Ephemeris, Shape, Term};
use voxel_space::GridId;
use world_storage::container::read_container;
use world_storage::engine_sections::sky_calendar_id;
use world_storage::rail::{Centre, Orbit, Rail, RailMemo, RailTime, decode_rail, encode_rail};
use world_storage::test_support::{ALL_PLUGINS, Game, sample_world};
use world_storage::{MemoryShipFiles, SkyCalendar};

const TICKS_PER_SECOND: u32 = 20;

/// A circle of 3,000,000 voxels gone round in 1,000 seconds, a quarter of a turn on from where the ellipse below starts and tilted out of its plane.
fn a_series() -> Ephemeris {
    let rate = TAU / 1000.0;
    let term = |amplitude, phase| Term {
        power: 0,
        amplitude,
        argument: [phase, rate, 0.0, 0.0, 0.0],
    };
    Ephemeris {
        seconds_per_unit: 1.0,
        valid: [-1.0e9, 1.0e9],
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        shape: Shape::Rectangular {
            coordinates: [
                vec![term(3.0e6, FRAC_PI_2)],
                vec![term(1.0e3, 0.0)],
                vec![term(3.0e6, 0.0)],
            ],
            turn: Vec::new(),
        },
    }
}

fn an_ellipse() -> Orbit {
    Orbit::new(Centre::Point([0.0; 3]), [0.0, 1.0, 0.0], 3.0e6, 1000.0, 0.0).unwrap()
}

fn a_rail() -> Rail {
    Rail {
        spin: None,
        orbit: Some(an_ellipse().following(Arc::new(a_series()))),
    }
}

fn time(tick: i64) -> RailTime {
    RailTime::of_date(tick, TICKS_PER_SECOND)
}

#[test]
fn a_body_that_goes_by_a_series_is_where_the_series_says_and_not_where_the_ellipse_does() {
    let series = a_series();
    for tick in [-12_345, 0, 1, 5_000, 1_234_567] {
        let seconds = tick as f64 / f64::from(TICKS_PER_SECOND);
        let (place, velocity) = series.state(seconds);
        let state = a_rail().state(time(tick), [10.0, 20.0, 30.0], [1.0, 2.0, 3.0]);
        let offset = state.offset.unwrap().in_voxels();
        for axis in 0..3 {
            // (To whole steps of 2^-32 voxel, which is what an offset is made of.)
            assert!((offset[axis] - place[axis]).abs() < 1.0e-8, "{tick}");
            assert_eq!(state.velocity[axis], [1.0, 2.0, 3.0][axis] + velocity[axis]);
        }
        // The exact state, which a ship's orbit is made from when it goes from one centre to another, is the same series.
        let wide = a_rail().orbit.unwrap().wide_state_at(time(tick));
        assert_eq!(wide.position.map(|value| value.to_f64()), place);
        assert_eq!(wide.velocity.map(|value| value.to_f64()), velocity);
        // The ellipse alone is somewhere else.
        let without = Rail {
            spin: None,
            orbit: Some(an_ellipse()),
        };
        let elsewhere = without
            .state(time(tick), [0.0; 3], [0.0; 3])
            .offset
            .unwrap()
            .in_voxels();
        assert!(
            (0..3).any(|axis| (elsewhere[axis] - offset[axis]).abs() > 500.0),
            "{tick}"
        );
    }
}

#[test]
fn what_is_remembered_of_a_rail_with_a_series_is_what_the_series_says() {
    let rail = a_rail();
    let mut memo = RailMemo::default();
    let grid = GridId::new(GridId::FIRST_ALLOCATED);
    for tick in [0, 0, 7, 7, 900] {
        let remembered = memo.state(grid, &rail, time(tick), [0.0; 3], [0.0; 3]);
        assert_eq!(
            remembered,
            rail.state(time(tick), [0.0; 3], [0.0; 3]),
            "{tick}"
        );
    }
    assert_eq!((memo.evaluations(), memo.reused()), (3, 2));
    // Another series on the same ellipse is another orbit.
    let mut other = a_series();
    other.valid = [-2.0e9, 2.0e9];
    let Shape::Rectangular { coordinates, .. } = &mut other.shape else {
        unreachable!()
    };
    coordinates[1][0].amplitude = 5.0e3;
    let changed = Rail {
        spin: None,
        orbit: Some(an_ellipse().following(Arc::new(other))),
    };
    let found = memo.state(grid, &changed, time(900), [0.0; 3], [0.0; 3]);
    assert_eq!(found, changed.state(time(900), [0.0; 3], [0.0; 3]));
    assert_ne!(found, rail.state(time(900), [0.0; 3], [0.0; 3]));
}

#[test]
fn a_rail_keeps_its_series_in_its_bytes() {
    let rail = a_rail();
    let bytes = encode_rail(&rail);
    let back = decode_rail(&bytes).unwrap();
    assert_eq!(back, rail);
    assert_eq!(back.orbit.unwrap().series.unwrap().0.as_ref(), &a_series());
    for end in 0..bytes.len() {
        assert!(decode_rail(&bytes[..end]).is_err(), "cut at {end}");
    }
    // Two rails made apart from the same numbers are the same rail: what a client is told is not told again for a copy.
    assert_eq!(a_rail(), a_rail());
    // A series with no orbit is no rail.
    let mut broken = encode_rail(&Rail {
        spin: None,
        orbit: None,
    });
    broken[0] |= 16;
    assert!(decode_rail(&broken).is_err());
}

#[test]
fn a_world_with_a_series_has_a_calendar_and_keeps_it_when_the_body_is_not_to_be_asked() {
    let mut game = Game::new(&ALL_PLUGINS);
    let mut world = sample_world(&game);
    assert_eq!(world.sky_calendar(), None);
    let without = game.save(&world);
    let body = game.sample_ship(&world, 0);
    let body = world.grids_mut().create(body);
    world.grids_mut().get_mut(body).unwrap().rail = Some(a_rail());
    assert_eq!(
        world.sky_calendar(),
        Some(SkyCalendar {
            first: -1_000_000_000,
            last: 1_000_000_000
        })
    );
    // Two bodies are good where both are.
    let other = game.sample_ship(&world, 0);
    let other = world.grids_mut().create(other);
    let mut series = a_series();
    series.valid = [-5.0, 2.0e9];
    world.grids_mut().get_mut(other).unwrap().rail = Some(Rail {
        spin: None,
        orbit: Some(an_ellipse().following(Arc::new(series))),
    });
    let both = Some(SkyCalendar {
        first: -5,
        last: 1_000_000_000,
    });
    assert_eq!(world.sky_calendar(), both);
    // A world saved with its ships in memory says it, and a loaded one, whose ships are all in files, has it.
    let bytes = world.save_with_ships(&game.registries()).unwrap().world;
    let (mut loaded, _) = game.load(&bytes).unwrap();
    assert!(loaded.grids().is_empty());
    assert_eq!(loaded.sky_calendar(), both);
    assert_eq!(
        loaded.save_with_ships(&game.registries()).unwrap().world,
        bytes
    );
    // And one whose bodies were put in files before it was saved.
    let mut files = MemoryShipFiles::new();
    let format = world.ship_format(&game.registries()).unwrap();
    for id in [body, other] {
        world.park_ship(id, false, &mut files, &format).unwrap();
    }
    assert_eq!(world.sky_calendar(), both);
    // A world that never had a series writes nothing about one.
    let has = |bytes: &[u8]| {
        read_container(bytes)
            .unwrap()
            .iter()
            .any(|section| section.identifier == sky_calendar_id())
    };
    assert!(has(&bytes) && !has(&without));
}
