use std::f64::consts::{FRAC_PI_2, TAU};

use super::*;

const AS_THEY_ARE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn term(power: u8, amplitude: f64, argument: [f64; 5]) -> Term {
    Term {
        power,
        amplitude,
        argument,
    }
}

/// A circle of `radius` gone round once in `period` seconds, counted in units of `unit` seconds.
fn a_circle(radius: f64, period: f64, unit: f64) -> Ephemeris {
    let rate = TAU / period * unit;
    Ephemeris {
        seconds_per_unit: unit,
        valid: [-1.0e12, 1.0e12],
        axes: AS_THEY_ARE,
        shape: Shape::Rectangular {
            coordinates: [
                vec![term(0, radius, [0.0, rate, 0.0, 0.0, 0.0])],
                vec![term(0, radius, [-FRAC_PI_2, rate, 0.0, 0.0, 0.0])],
                Vec::new(),
            ],
            turn: Vec::new(),
        },
    }
}

/// Every part of the two shapes at once: powers of time, arguments of the fourth degree, a turn, a tipping plane and axes that are not the series'.
fn busy_rectangular() -> Ephemeris {
    Ephemeris {
        seconds_per_unit: 1.0e6,
        valid: [-8.0e6, 3.0e6],
        axes: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        shape: Shape::Rectangular {
            coordinates: [
                vec![
                    term(0, 1000.0, [0.3, 2.0, 0.0, 0.0, 0.0]),
                    term(1, 30.0, [1.0, 5.0, 0.2, -0.03, 0.004]),
                    term(2, 2.0, [2.0, 0.7, 0.0, 0.0, 0.0]),
                ],
                vec![
                    term(0, 900.0, [-1.2, 2.0, 0.01, 0.0, 0.0]),
                    term(3, 0.1, [0.0, 1.0, 0.0, 0.0, 0.0]),
                ],
                vec![term(0, 50.0, [4.0, 3.0, 0.0, 0.0, 0.0])],
            ],
            turn: vec![
                term(2, 0.001, [0.0; 5]),
                term(3, 0.0004, [1.0, 1.1, 0.0, 0.0, 0.0]),
            ],
        },
    }
}

fn busy_spherical() -> Ephemeris {
    Ephemeris {
        seconds_per_unit: 1.0e6,
        valid: [-8.0e6, 3.0e6],
        axes: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        shape: Shape::Spherical {
            mean_longitude: [3.0, 13.0, -0.002, 0.0003, -0.00001],
            coordinates: [
                vec![term(0, 0.1, [0.2, 11.0, 0.01, 0.0, 0.0])],
                vec![term(0, 0.09, [1.3, 12.0, 0.0, 0.001, 0.0001])],
                vec![
                    term(0, 3000.0, [0.0; 5]),
                    term(0, 200.0, [0.5, 11.0, 0.0, 0.0, 0.0]),
                    term(1, 1.0, [0.1, 2.0, 0.0, 0.0, 0.0]),
                ],
            ],
            tip: [
                [0.001, 0.0002, -0.00001, 0.0, 0.0],
                [-0.01, 0.0001, 0.00001, 0.0, 0.0],
            ],
        },
    }
}

fn length(vector: [f64; 3]) -> f64 {
    libm::sqrt(vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2])
}

fn apart(first: [f64; 3], second: [f64; 3]) -> f64 {
    length([0, 1, 2].map(|axis| first[axis] - second[axis]))
}

#[test]
fn a_circle_of_one_term_a_coordinate_is_a_circle_and_goes_at_its_speed() {
    let circle = a_circle(1.5e11, 3.0e7, 3.0e9);
    for quarter in 0..8 {
        let (place, speed) = circle.state(f64::from(quarter) * 7.5e6);
        let angle = f64::from(quarter) * FRAC_PI_2;
        let expected = [1.5e11 * libm::cos(angle), 1.5e11 * libm::sin(angle), 0.0];
        assert!(apart(place, expected) < 1.0e-3, "{quarter}: {place:?}");
        let fast = 1.5e11 * TAU / 3.0e7;
        let expected = [-fast * libm::sin(angle), fast * libm::cos(angle), 0.0];
        assert!(apart(speed, expected) < 1.0e-6, "{quarter}: {speed:?}");
    }
}

#[test]
fn the_speed_is_how_fast_the_place_changes_for_both_shapes() {
    for ephemeris in [busy_rectangular(), busy_spherical()] {
        // Inside the range, near its ends, and outside it.
        for seconds in [0.0, 1.0e6, 2.9e6, -7.5e6, 5.0e6, -2.0e7] {
            let step = 1.0;
            let (before, _) = ephemeris.state(seconds - step);
            let (after, _) = ephemeris.state(seconds + step);
            let (_, speed) = ephemeris.state(seconds);
            let measured = [0, 1, 2].map(|axis| (after[axis] - before[axis]) / (2.0 * step));
            assert!(
                apart(measured, speed) < 1.0e-6 * length(speed) + 1.0e-9,
                "at {seconds}: {measured:?} against {speed:?}"
            );
        }
    }
}

#[test]
fn a_turn_turns_the_places_about_the_third_axis_before_the_axes_are_taken() {
    let mut turned = a_circle(100.0, 1000.0, 1.0);
    let Shape::Rectangular { turn, .. } = &mut turned.shape else {
        unreachable!()
    };
    *turn = vec![term(0, FRAC_PI_2, [0.0; 5])];
    turned.axes = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
    // At time 0 the circle is at (100, 0, 0); turned a quarter it is at (0, 100, 0); in the level's axes that is (0, 0, -100).
    let (place, speed) = turned.state(0.0);
    assert!(apart(place, [0.0, 0.0, -100.0]) < 1.0e-9, "{place:?}");
    assert!(
        apart(speed, [-100.0 * TAU / 1000.0, 0.0, 0.0]) < 1.0e-9,
        "{speed:?}"
    );
}

#[test]
fn a_spherical_shape_is_longitude_latitude_and_distance_and_an_untipped_plane_stays() {
    let ephemeris = Ephemeris {
        seconds_per_unit: 1.0,
        valid: [-10.0, 10.0],
        axes: AS_THEY_ARE,
        shape: Shape::Spherical {
            mean_longitude: [FRAC_PI_2, 0.0, 0.0, 0.0, 0.0],
            coordinates: [
                Vec::new(),
                vec![term(0, std::f64::consts::FRAC_PI_6, [0.0; 5])],
                vec![term(0, 10.0, [0.0; 5])],
            ],
            tip: [[0.0; 5]; 2],
        },
    };
    let (place, _) = ephemeris.state(0.0);
    // (The tipping matrix of the publisher gives (x, y, z) back as they are for a plane that is not tipped.)
    assert!(
        apart(place, [0.0, 10.0 * libm::sqrt(3.0) / 2.0, 5.0]) < 1.0e-9,
        "{place:?}"
    );
}

#[test]
fn outside_its_range_a_series_goes_on_without_growing() {
    for ephemeris in [busy_rectangular(), busy_spherical()] {
        let [from, to] = ephemeris.valid;
        for edge in [from, to] {
            let (at, speed_at) = ephemeris.state(edge);
            for side in [-1.0e-3, 1.0e-3] {
                let (near, speed_near) = ephemeris.state(edge + side);
                assert!(
                    apart(at, near) < 1.0 && apart(speed_at, speed_near) < 1.0e-3,
                    "a jump at {edge}"
                );
            }
        }
        // A million ranges on, the body is where a body of this series could be.
        for seconds in [1.0e13, -1.0e13, 1.0e25] {
            let (place, speed) = ephemeris.state(seconds);
            assert!(
                length(place) < 2.0 * 6000.0 && length(speed).is_finite(),
                "at {seconds}: {place:?}"
            );
        }
    }
}

#[test]
fn the_answers_are_these_to_the_bit_on_every_machine() {
    let (place, speed) = busy_spherical().state(1_234_567.0);
    let bits = [place, speed].map(|vector| vector.map(f64::to_bits));
    assert_eq!(bits, GOLDEN, "{bits:#x?}");
    let (place, speed) = busy_rectangular().state(-4_321_000.0);
    let bits = [place, speed].map(|vector| vector.map(f64::to_bits));
    assert_eq!(bits, GOLDEN_RECTANGULAR, "{bits:#x?}");
}

const GOLDEN: [[u64; 3]; 2] = [
    [
        0x40a6_cf74_acc3_bae7,
        0xc071_1d2b_aff8_67e7,
        0xc085_3fd2_1874_2d5c,
    ],
    [
        0xbf84_f55f_23f2_4913,
        0x3f44_fec5_edd6_fa3e,
        0xbfa1_a590_280e_5b07,
    ],
];
const GOLDEN_RECTANGULAR: [[u64; 3]; 2] = [
    [
        0xc080_5f95_1f5b_fcc0,
        0xc046_61ac_ddd4_003c,
        0x408c_0d30_0d65_b36f,
    ],
    [
        0x3f5d_7484_a0b4_3db1,
        0x3f11_84f5_41a2_0546,
        0x3f33_e753_f673_1efa,
    ],
];

#[test]
fn what_is_written_is_read_back_and_broken_bytes_are_refused() {
    for ephemeris in [
        busy_rectangular(),
        busy_spherical(),
        a_circle(5.0, 2.0, 1.0),
    ] {
        let bytes = ephemeris.encode();
        // What is said of the length is not under what is written, and not much over.
        let said = ephemeris.encoded_length();
        assert!(
            said >= bytes.len() && said < bytes.len() + 200,
            "{said} for {}",
            bytes.len()
        );
        assert_eq!(Ephemeris::decode(&bytes).as_ref(), Ok(&ephemeris));
        for end in 0..bytes.len() {
            assert!(Ephemeris::decode(&bytes[..end]).is_err(), "cut at {end}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(Ephemeris::decode(&longer).is_err());
    }
}

#[test]
fn a_count_of_terms_that_the_bytes_do_not_hold_is_refused_before_room_is_made_for_it() {
    let mut bytes = a_circle(5.0, 2.0, 1.0).encode();
    // The count of the first series is the byte after the shape's kind: make it enormous.
    let at = 1 + 8 * (1 + 2 + 9) + 1;
    bytes.splice(at..=at, [0xff, 0xff, 0xff, 0xff, 0x7f]);
    assert!(Ephemeris::decode(&bytes).is_err());
}

#[test]
fn numbers_that_are_no_numbers_and_units_that_are_no_time_are_no_series() {
    let good = busy_rectangular();
    assert!(good.check().is_ok());
    for broken in [
        Ephemeris {
            seconds_per_unit: 0.0,
            ..good.clone()
        },
        Ephemeris {
            seconds_per_unit: f64::INFINITY,
            ..good.clone()
        },
        Ephemeris {
            valid: [1.0, -1.0],
            ..good.clone()
        },
        Ephemeris {
            axes: [[f64::NAN; 3]; 3],
            ..good.clone()
        },
        Ephemeris {
            shape: Shape::Rectangular {
                coordinates: [vec![term(9, 1.0, [0.0; 5])], Vec::new(), Vec::new()],
                turn: Vec::new(),
            },
            ..good.clone()
        },
        Ephemeris {
            shape: Shape::Rectangular {
                coordinates: [vec![term(0, f64::NAN, [0.0; 5])], Vec::new(), Vec::new()],
                turn: Vec::new(),
            },
            ..good.clone()
        },
    ] {
        assert!(broken.check().is_err(), "{broken:?}");
        assert!(Ephemeris::decode(&broken.encode()).is_err());
    }
}
