//! Gravity as a field: the acceleration at a place in the world, from the pull of the level and of whatever is massive enough to pull.
//!
//! The level's own pull is one vector everywhere (down, today), and each massive body adds a pull toward its centre of mass, of the
//! softened Newtonian strength `G * mass / (distance^2 + softening^2)`, so the field is finite at the centre of a body and falls off as
//! the square of the distance. Everything is `f64` summed in the order the pulls are given, with only products, quotients and square roots, so
//! the field is the same bit for bit on every machine.
//!
//! The pull of a body is a point mass at its centre of mass: exact far from it, and wrong near the surface of a long or flat one, where the
//! pull points at the centre and not at the nearest hull. (The better answer is a sum over coarse cells of mass; this has the interface for it.)
//!
//! **Inside a body that has a core, the pull is a ball's** (`MassPull::core_radius`, found 2026-12-08): a point's pull grows without end toward its centre (the softening only
//! stops it at a voxel), which for a planet 63,000 voxels across is 300,000 times the surface's at 117 voxels from the middle, and a body that fell there went a hundred thousand voxels
//! a second, asked the ground for the whole way it went, and stopped the server. Inside an evenly heavy ball the pull falls in a straight line to nothing at its middle
//! (`G m r / R^3`, the theorem of the shell), which is continuous with the point's at the radius, so nothing outside the core changes by a bit.

use crate::{BRICK_EDGE_LENGTH, WorldPosition};

/// What gravity is in a world: a server setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GravitySettings {
    /// The acceleration of the level itself, in voxels per second per second, the same everywhere: 5 downward is what characters fall in (a metric number for a planet that is not the Earth; owner, 2026-10-22).
    pub base: [f64; 3],
    /// The `G` of a body's pull, in voxels cubed per kilogram per second squared. The real one for metres is 6.674e-11, at which only a
    /// body the size of a moon pulls noticeably.
    pub pull_strength: f64,
    /// The least mass, in kilograms, a body must have to pull anything at all: `None` for no body to. This is what "sufficiently huge" is.
    pub pull_mass_threshold: Option<f64>,
    /// How far from a centre of mass, in voxels, the pull stops growing as the distance shrinks.
    pub softening: f64,
}

impl Default for GravitySettings {
    /// Down at 5 metres a second a second, and nothing pulls (no threshold is set).
    fn default() -> Self {
        Self {
            base: [0.0, -5.0, 0.0],
            pull_strength: 6.674e-11,
            pull_mass_threshold: None,
            softening: 1.0,
        }
    }
}

/// A body that may pull: where its centre of mass is in the world and its mass in kilograms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassPull {
    pub position: WorldPosition,
    pub mass: f64,
    /// The radius, in voxels, of the ball about `position` that the mass is taken to fill evenly, as a planet's solid core is, or `0.0` for a point mass (a ship). Within it the pull
    /// is `G m r / R^3` toward `position`, a straight line from nothing at the middle to the point's pull at `R`; past it, a point's, to the bit. Not negative.
    pub core_radius: f64,
}

/// The acceleration at a place, in the world's axes, in voxels per second per second: the level's and the sum of the pulls of the bodies
/// that have at least the threshold mass, in the order given.
pub fn gravity_at(
    settings: &GravitySettings,
    pulls: impl IntoIterator<Item = MassPull>,
    at: WorldPosition,
) -> [f64; 3] {
    let mut total = settings.base.map(f64::from);
    let Some(threshold) = settings.pull_mass_threshold else {
        return settings.base;
    };
    let strength = settings.pull_strength;
    let softening = settings.softening;
    for pull in pulls {
        if pull.mass < threshold || pull.mass <= 0.0 {
            continue;
        }
        let toward = vector_between(at, pull.position);
        let square: f64 = toward.iter().map(|component| component * component).sum();
        // Inside its core a body pulls as the ball it is: the square of the distance that the strength is worked out at is the core's, so the pull is the vector `toward` times a
        // constant, which is a straight line in its length. (With no core the square is the distance's own, to the bit.)
        let reach = square.max(pull.core_radius * pull.core_radius);
        let softened = reach + softening * softening;
        // G m r / (r^2 + s^2)^(3/2): the unit vector toward the body, over the softened square of the distance.
        let scale = strength * pull.mass / (softened * softened.sqrt());
        for axis in 0..3 {
            total[axis] += scale * toward[axis];
        }
    }
    total.map(|component| component)
}

/// The vector from one position to another, in voxels, with the bricks differenced first so that it is exact for positions near each other
/// however far both are from the origin.
fn vector_between(from: WorldPosition, to: WorldPosition) -> [f64; 3] {
    let (a, b) = (from.brick(), to.brick());
    let (from_offset, to_offset) = (from.offset(), to.offset());
    let along = |to: i128, from: i128, to_offset: f64, from_offset: f64| {
        (to - from) as f64 * BRICK_EDGE_LENGTH as f64 + (to_offset - from_offset)
    };
    [
        along(b.x(), a.x(), to_offset[0], from_offset[0]),
        along(b.y(), a.y(), to_offset[1], from_offset[1]),
        along(b.z(), a.z(), to_offset[2], from_offset[2]),
    ]
}

#[cfg(test)]
mod tests {
    use crate::BrickCoordinate;

    use super::*;

    fn at(x: f64, y: f64, z: f64) -> WorldPosition {
        WorldPosition::new(BrickCoordinate::ORIGIN, [x, y, z])
    }

    fn pulling(threshold: Option<f64>) -> GravitySettings {
        GravitySettings {
            base: [0.0, -32.0, 0.0],
            pull_strength: 1e-3,
            pull_mass_threshold: threshold,
            softening: 1.0,
        }
    }

    #[test]
    fn with_no_threshold_nothing_pulls_and_the_level_is_all_there_is() {
        let moon = MassPull {
            position: at(0.0, 0.0, 0.0),
            mass: 1e30,
            core_radius: 0.0,
        };
        assert_eq!(
            gravity_at(&pulling(None), [moon], at(5.0, 5.0, 5.0)),
            [0.0, -32.0, 0.0]
        );
        assert_eq!(
            gravity_at(&GravitySettings::default(), [], at(1.0, 2.0, 3.0)),
            [0.0, -5.0, 0.0]
        );
    }

    #[test]
    fn a_body_pulls_toward_its_centre_as_the_inverse_square_of_the_distance_and_the_level_is_added()
    {
        let settings = GravitySettings {
            base: [0.0; 3],
            ..pulling(Some(1.0))
        };
        let body = MassPull {
            position: at(0.0, 0.0, 0.0),
            mass: 1e6,
            core_radius: 0.0,
        };
        // G m / d^2 at 100 and at 200: a quarter as much at twice the distance (the softening of one voxel is a ten thousandth).
        let near = gravity_at(&settings, [body], at(100.0, 0.0, 0.0));
        let far = gravity_at(&settings, [body], at(200.0, 0.0, 0.0));
        assert!((near[0] + 1e-3 * 1e6 / 1e4).abs() < 1e-3, "{near:?}");
        assert!((far[0] / near[0] - 0.25).abs() < 1e-3, "{near:?} {far:?}");
        assert!(near[1].abs() < 1e-6 && near[2].abs() < 1e-6);
        // From any side it is toward the body, and the level's gravity is added to it.
        let below = gravity_at(&pulling(Some(1.0)), [body], at(0.0, -100.0, 0.0));
        assert!((below[1] - (-32.0 + 0.1)).abs() < 1e-3, "{below:?}");
        let beside = gravity_at(&pulling(Some(1.0)), [body], at(0.0, 0.0, 100.0));
        assert!((beside[2] + 0.1).abs() < 1e-3 && (beside[1] + 32.0).abs() < 1e-3);
    }

    #[test]
    fn the_pull_is_finite_and_zero_at_the_centre_and_small_bodies_do_not_pull() {
        let settings = GravitySettings {
            base: [0.0; 3],
            ..pulling(Some(1000.0))
        };
        let body = MassPull {
            position: at(7.0, 7.0, 7.0),
            mass: 1e9,
            core_radius: 0.0,
        };
        assert_eq!(gravity_at(&settings, [body], at(7.0, 7.0, 7.0)), [0.0; 3]);
        let near = gravity_at(&settings, [body], at(8.0, 7.0, 7.0));
        // At the softening distance: G m r / (2 r^2)^(3/2) with r = 1.
        assert!(
            (near[0] + 1e-3 * 1e9 / (2.0f64 * 2.0f64.sqrt())).abs() < 1.0,
            "{near:?}"
        );
        let light = MassPull {
            position: at(7.0, 7.0, 7.0),
            mass: 999.0,
            core_radius: 0.0,
        };
        assert_eq!(gravity_at(&settings, [light], at(8.0, 7.0, 7.0)), [0.0; 3]);
        // A body with exactly the threshold mass pulls.
        let exact = MassPull {
            position: at(7.0, 7.0, 7.0),
            mass: 1000.0,
            core_radius: 0.0,
        };
        assert!(gravity_at(&settings, [exact], at(8.0, 7.0, 7.0))[0] < 0.0);
        let none = MassPull {
            position: at(7.0, 7.0, 7.0),
            mass: 0.0,
            core_radius: 0.0,
        };
        assert_eq!(
            gravity_at(&pulling(Some(0.0)), [none], at(8.0, 7.0, 7.0)),
            [0.0, -32.0, 0.0]
        );
    }

    #[test]
    fn pulls_add_and_the_sum_is_in_the_order_given_and_exact_far_from_the_origin() {
        let settings = GravitySettings {
            base: [0.0; 3],
            ..pulling(Some(1.0))
        };
        let (left, right) = (
            MassPull {
                position: at(-50.0, 0.0, 0.0),
                mass: 1e6,
                core_radius: 0.0,
            },
            MassPull {
                position: at(50.0, 0.0, 0.0),
                mass: 3e6,
                core_radius: 0.0,
            },
        );
        // Midway, the heavier one wins by the difference.
        let net = gravity_at(&settings, [left, right], at(0.0, 0.0, 0.0));
        assert!(
            (net[0] - 1e-3 * (3e6 - 1e6) / 2500.0).abs() < 1e-3,
            "{net:?}"
        );
        // The same two bodies and place a billion voxels along: the same answer to the precision of the offsets.
        let shifted = |position: WorldPosition| {
            WorldPosition::new(BrickCoordinate::new(31_250_000, 0, 0), position.offset())
                .translated([position.brick().x() as f64 * 32.0, 0.0, 0.0])
        };
        let far = gravity_at(
            &settings,
            [
                MassPull {
                    position: shifted(left.position),
                    ..left
                },
                MassPull {
                    position: shifted(right.position),
                    ..right
                },
            ],
            shifted(at(0.0, 0.0, 0.0)),
        );
        assert!((far[0] - net[0]).abs() < 1e-4, "{far:?} {net:?}");
    }

    /// A ball of a million kilograms and a core of 100 voxels, in a world with no pull of its own: the pull at a place `distance` voxels from the middle along `direction`.
    fn ball_pull_at(core_radius: f64, direction: [f64; 3], distance: f64) -> [f64; 3] {
        let settings = GravitySettings {
            base: [0.0; 3],
            ..pulling(Some(1.0))
        };
        let body = MassPull {
            position: at(0.0, 0.0, 0.0),
            mass: 1e6,
            core_radius,
        };
        let [x, y, z] = direction.map(|part| part * distance);
        gravity_at(&settings, [body], at(x, y, z))
    }

    #[test]
    fn inside_its_core_a_body_pulls_as_a_ball_of_even_weight_a_straight_line_to_nothing_at_the_middle()
     {
        // At the edge of the core the pull is the point's: G m R / (R^2 + s^2)^(3/2), 1e-3 * 1e6 * 100 / 10001^1.5 = 0.09998
        let edge = ball_pull_at(100.0, [1.0, 0.0, 0.0], 100.0);
        let expected = 1e-3 * 1e6 * 100.0 / (10_001.0f64 * 10_001.0f64.sqrt());
        assert!((edge[0] + expected).abs() < 1e-12, "{edge:?} {expected}");
        // Inside it, the pull is in proportion to the distance: a half at half, a hundredth at a hundredth, and the same in every direction.
        for (direction, distance) in [
            ([1.0, 0.0, 0.0], 50.0),
            ([0.0, -1.0, 0.0], 25.0),
            ([0.0, 0.0, 1.0], 1.0),
            ([-1.0, 0.0, 0.0], 99.0),
        ] {
            let pull = ball_pull_at(100.0, direction, distance);
            for axis in 0..3 {
                assert!(
                    (pull[axis] + direction[axis] * edge[0].abs() * distance / 100.0).abs() < 1e-12,
                    "{distance} along {direction:?}: {pull:?} and the edge's {edge:?}"
                );
            }
        }
        // A diagonal one (3, 4, 12 is 13 voxels from the middle): toward the middle in the same proportion.
        let diagonal = ball_pull_at(100.0, [-3.0 / 13.0, -4.0 / 13.0, -12.0 / 13.0], 13.0);
        let scale = edge[0].abs() * 13.0 / 100.0;
        assert!(
            (diagonal[0] - scale * 3.0 / 13.0).abs() < 1e-12,
            "{diagonal:?}"
        );
        assert!(
            (diagonal[1] - scale * 4.0 / 13.0).abs() < 1e-12,
            "{diagonal:?}"
        );
        assert!(
            (diagonal[2] - scale * 12.0 / 13.0).abs() < 1e-12,
            "{diagonal:?}"
        );
        // At the middle there is none. A point's pull at 5 voxels, which a core of no size leaves as it was, is 1e-3 * 1e6 * 5 / 26^1.5 = 37.7: 7,544 times the ball's there (0.005).
        assert_eq!(ball_pull_at(100.0, [1.0, 0.0, 0.0], 0.0), [0.0; 3]);
        let point = ball_pull_at(0.0, [1.0, 0.0, 0.0], 5.0);
        assert!((point[0] + 1e-3 * 1e6 * 5.0 / (26.0f64 * 26.0f64.sqrt())).abs() < 1e-12);
        let ball = ball_pull_at(100.0, [1.0, 0.0, 0.0], 5.0);
        assert!(
            (point[0] / ball[0] / 7_544.0 - 1.0).abs() < 1e-3,
            "{point:?} {ball:?}"
        );
    }

    #[test]
    fn past_its_core_a_body_pulls_as_a_point_to_the_bit_and_the_pull_has_no_step_at_the_edge() {
        for direction in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.6, -0.8, 0.0]] {
            for distance in [100.0, 100.000_001, 101.0, 250.0, 1.0e6] {
                assert_eq!(
                    ball_pull_at(100.0, direction, distance).map(f64::to_bits),
                    ball_pull_at(0.0, direction, distance).map(f64::to_bits),
                    "{distance} along {direction:?}"
                );
            }
        }
        // No step: a hair inside the edge is a hair less than the edge's.
        let edge = ball_pull_at(100.0, [1.0, 0.0, 0.0], 100.0)[0];
        let inside = ball_pull_at(100.0, [1.0, 0.0, 0.0], 99.999_999)[0];
        assert!(
            inside > edge && (inside - edge).abs() < 1e-9,
            "{inside} {edge}"
        );
        // The pull of a body is greatest at the edge of its core: it grows to it from the middle in a straight line and falls from it as the inverse square.
        let strongest_elsewhere = [10.0, 50.0, 99.0, 101.0, 200.0]
            .map(|distance| ball_pull_at(100.0, [1.0, 0.0, 0.0], distance)[0].abs())
            .into_iter()
            .fold(f64::MIN, f64::max);
        assert!(
            strongest_elsewhere < edge.abs(),
            "{strongest_elsewhere} {edge}"
        );
    }

    #[test]
    fn a_core_changes_nothing_of_the_pull_of_another_body_and_the_pulls_still_add_in_order() {
        let settings = GravitySettings {
            base: [0.0; 3],
            ..pulling(Some(1.0))
        };
        let planet = MassPull {
            position: at(0.0, 0.0, 0.0),
            mass: 1e6,
            core_radius: 100.0,
        };
        let moon = MassPull {
            position: at(1000.0, 0.0, 0.0),
            mass: 1e4,
            core_radius: 0.0,
        };
        // A place inside the planet's core is pulled by the ball and by the moon as a point, added in the order given.
        let place = at(40.0, 0.0, 0.0);
        let together = gravity_at(&settings, [planet, moon], place);
        let planet_alone = gravity_at(&settings, [planet], place);
        let moon_alone = gravity_at(&settings, [moon], place);
        assert_eq!(
            together[0].to_bits(),
            (planet_alone[0] + moon_alone[0]).to_bits()
        );
        // (The moon, which is a point, pulls as one inside the planet's core as it does anywhere: 1e-3 * 1e4 * 960 / 960^3 is 1e-2 / 960^2 toward it.)
        assert!(moon_alone[0] > 0.0 && (moon_alone[0] - 1e-3 * 1e4 / (960.0 * 960.0)).abs() < 1e-9);
    }

    #[test]
    fn the_same_inputs_give_the_same_bits() {
        let settings = pulling(Some(1.0));
        let pulls = [
            MassPull {
                position: at(3.3, -4.4, 5.5),
                mass: 123_456.7,
                core_radius: 0.0,
            },
            MassPull {
                position: at(-9.1, 8.2, 0.3),
                mass: 7_654_321.0,
                core_radius: 0.0,
            },
        ];
        let first = gravity_at(&settings, pulls, at(1.25, 2.5, -3.75));
        let second = gravity_at(&settings, pulls, at(1.25, 2.5, -3.75));
        assert_eq!(first.map(f64::to_bits), second.map(f64::to_bits));
        // Written down once; a change in it is a change in the simulation. (Moved on purpose, 2026-11-02, when the pull became `f64`: it was the `f32` bits
        // [3256905950, 3240464763, 1099147622], which are -40.11022186, -10.34801769 and 16.45771408; these are -40.11022215, -10.34801630 and 16.45771366, the same to the
        // `f32` they were rounded to.)
        assert_eq!(
            first.map(f64::to_bits),
            [
                13854213866087136079,
                13845387070203856266,
                4625325652250716787
            ]
        );
    }
}
