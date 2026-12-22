//! A spin whose axis goes slowly round another direction, as the Earth's goes round the ecliptic's pole in 25,772 years: where the body's own directions are at a time, how
//! fast it turns, and that a rail that says so is written and read back.

use std::f64::consts::{FRAC_PI_2, TAU};

use voxel_space::{BrickCoordinate, GridPose, Orientation, WorldPosition};
use world_storage::rail::{Rail, RailTime, Spin, decode_rail, encode_rail};

const TICKS: u32 = 20;

fn time(seconds: f64) -> RailTime {
    RailTime::of_tick((seconds * f64::from(TICKS)) as u64, TICKS)
}

fn turned(turn: Orientation, vector: [f64; 3]) -> [f64; 3] {
    let origin = WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]);
    GridPose::new(origin, turn).direction_to_world(vector)
}

fn assert_near(found: [f64; 3], wanted: [f64; 3], tolerance: f64, what: &str) {
    for axis in 0..3 {
        assert!(
            (found[axis] - wanted[axis]).abs() < tolerance,
            "{what}: {found:?} where {wanted:?} is wanted"
        );
    }
}

/// An axis tipped `tilt` radians from +y toward +z, which turns once in 1,000 seconds and goes round +y once in 40,000 the other way.
fn tipped(tilt: f64) -> Spin {
    Spin::new([0.0, libm::cos(tilt), libm::sin(tilt)], 1_000.0, 0.0)
        .unwrap()
        .precessing([0.0, 1.0, 0.0], -40_000.0)
        .unwrap()
}

fn state(spin: Spin, seconds: f64) -> (Orientation, [f64; 3]) {
    let state = Rail {
        spin: Some(spin),
        orbit: None,
    }
    .state(time(seconds), [0.0; 3], [0.0; 3]);
    (state.orientation.unwrap(), state.angular_velocity)
}

#[test]
fn the_axis_goes_round_the_other_direction_and_keeps_its_tilt_to_it() {
    let tilt = 0.4;
    let spin = tipped(tilt);
    for (seconds, way) in [
        (0.0, [0.0, 0.0, 1.0]),
        // A quarter of the way round, the other way about +y: from +z to -x.
        (10_000.0, [-1.0, 0.0, 0.0]),
        (20_000.0, [0.0, 0.0, -1.0]),
        (30_000.0, [1.0, 0.0, 0.0]),
        (40_000.0, [0.0, 0.0, 1.0]),
    ] {
        let (orientation, _) = state(spin, seconds);
        let wanted = [
            libm::sin(tilt) * way[0],
            libm::cos(tilt),
            libm::sin(tilt) * way[2],
        ];
        assert_near(
            turned(orientation, [0.0, 1.0, 0.0]),
            wanted,
            1.0e-9,
            &format!("the body's up after {seconds} seconds"),
        );
    }
}

#[test]
fn the_body_turns_about_its_axis_by_an_angle_counted_from_the_turning_frame() {
    // With no tilt the two turns are about one line, and add up: a quarter of the spin's turn and, at 250 seconds, 1/160 of a turn back.
    let (orientation, velocity) = state(tipped(0.0), 250.0);
    let angle = FRAC_PI_2 - TAU / 160.0;
    assert_near(
        turned(orientation, [1.0, 0.0, 0.0]),
        [libm::cos(angle), 0.0, -libm::sin(angle)],
        1.0e-9,
        "the body's x",
    );
    assert_near(
        velocity,
        [0.0, TAU / 1_000.0 - TAU / 40_000.0, 0.0],
        1.0e-12,
        "how fast it turns",
    );
}

#[test]
fn how_fast_it_turns_is_how_fast_its_directions_move() {
    let spin = tipped(0.7);
    for seconds in [0.0, 123.0, 7_777.0, 39_000.0] {
        let (_, velocity) = state(spin, seconds + 100.0);
        for direction in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let at = |seconds: f64| turned(state(spin, seconds).0, direction);
            let (before, now, after) =
                (at(seconds + 99.0), at(seconds + 100.0), at(seconds + 101.0));
            let moved = [0, 1, 2].map(|axis| (after[axis] - before[axis]) / 2.0);
            let cross = [
                velocity[1] * now[2] - velocity[2] * now[1],
                velocity[2] * now[0] - velocity[0] * now[2],
                velocity[0] * now[1] - velocity[1] * now[0],
            ];
            assert_near(moved, cross, 1.0e-6, &format!("{direction:?} at {seconds}"));
        }
    }
}

#[test]
fn a_rail_with_a_turning_axis_is_written_and_read_back() {
    let rail = Rail {
        spin: Some(tipped(0.4)),
        orbit: None,
    };
    let bytes = encode_rail(&rail);
    assert_eq!(decode_rail(&bytes).unwrap(), rail);
    // A turn of the axis without a spin, and one that is no turn, are refused.
    let mut without = bytes.clone();
    without[0] &= !1;
    assert!(decode_rail(&without).is_err(), "no spin");
    let mut still = bytes.clone();
    let end = still.len();
    still[end - 8..].copy_from_slice(&0.0f64.to_bits().to_le_bytes());
    assert!(decode_rail(&still).is_err(), "a turn that takes no time");
    for cut in 1..bytes.len() {
        assert!(decode_rail(&bytes[..cut]).is_err(), "cut to {cut}");
    }
}

#[test]
fn what_is_no_turn_of_an_axis_is_refused() {
    let spin = Spin::new([0.0, 1.0, 0.0], 1_000.0, 0.0).unwrap();
    assert!(spin.precessing([0.0, 0.0, 0.0], 10.0).is_err());
    assert!(spin.precessing([0.0, 1.0, 0.0], 0.0).is_err());
    assert!(spin.precessing([0.0, 1.0, 0.0], f64::NAN).is_err());
    // Any direction is made a unit vector.
    let precession = spin
        .precessing([0.0, 3.0, 0.0], 10.0)
        .unwrap()
        .precession
        .unwrap();
    assert_near(
        precession.axis,
        [0.0, 1.0, 0.0],
        1.0e-15,
        "the axis it goes round",
    );
}
