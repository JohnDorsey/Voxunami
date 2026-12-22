//! When two bodies that go round the same centre first come within a distance of each other: the instant a ship enters the sphere of influence of a moon
//! (`docs/specs/time-warp-spec.md`, phase 5).
//!
//! Unlike the leaving of a sphere ([`crate::Elements::leaves_at`]) this has no closed form. It is searched for by **conservative advancement**: from a time at which
//! the two are apart, step forward by no more than the time in which they provably cannot close the gap, and look again. The bound: the second derivative of the
//! distance between two bodies is at least minus the size of the difference of their accelerations (what is across the line between them only adds to it), and
//! both accelerations are the pull of the one centre, which is bounded while neither body has moved more than half its distance from it. So an entry is not
//! stepped over, however short (but for one shorter than [`SHORTEST_STEP`], which is shallower than a thousandth of a voxel at the speeds of a solar system), and the
//! steps grow short only where the two are close.
//!
//! **The working is in `f64`** (with `libm`, so the same on every machine), from the plane and the periapsis of the wide places and a mean anomaly that is exact
//! however long the world has run, and **in wide numbers where the two are within a voxel or so of the distance**, which is where the answer is decided. The
//! instant is the first of the grid of 2^-31 of a second ([`crate::INSTANTS_PER_SECOND`]) at which they are within the distance.
//!
//! **The answer is a property of the two orbits, the distance and the time the search starts at**, and of nothing else: where each step lands follows from the one
//! before, so a search that is stopped and taken up again, or taken to the present a little at a time at any tick rate, takes the same steps to the same instant.

use std::fmt::Debug;
use std::sync::Arc;

use wide_float::{Precision, WideFloat};

use crate::elements::{MOST_UNITS, Place, PreparedElements, Shape, Time, check_time};
use crate::kepler::{first_guess, first_hyperbolic_guess};
use crate::leaves::INSTANTS_PER_SECOND;
use crate::{Elements, KeplerError};

/// The shortest step, in seconds: an entry that begins and ends between two looks this far apart is shallower than a thousandth of a voxel.
const SHORTEST_STEP: f64 = 1.0 / 1024.0;

/// How near the distance, in voxels, the working in `f64` is not believed and the wide places are asked, over and above 10^-9 of the sizes of the two orbits.
const ASKED_IN_WIDE_WITHIN: f64 = 1.0;

/// A path a body goes by in place of its ellipse (a computed series of the sky): where it is from the centre, and how fast it goes, a time after time 0 in seconds. **It
/// strays from the ellipse it goes with by less than a tenth**: its distance from the centre is within a tenth of those the ellipse comes to, and the pull on it and its speed
/// are within a tenth of those of the ellipse, which is what the steps of a search rely on.
pub trait Followed: Debug + Send + Sync {
    fn state(&self, seconds: f64) -> ([f64; 3], [f64; 3]);
}

/// The tenth a path may stray by (see [`Followed`]).
const STRAY: f64 = 0.1;

/// How far a search has got: what [`Meeting::search`] goes on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeetingSearch {
    /// The last instant looked at at which the two were apart (where the search starts, before any look), in units of the grid.
    clear: i128,
    /// The instant to look at next: the two are apart from where the search started up to here.
    next: i128,
    /// The instant they meet, once it is found.
    met: Option<i128>,
}

impl MeetingSearch {
    /// A search that looks from `from` on. Refused: a time the clock cannot hold.
    pub fn starting(from: Time) -> Result<Self, KeplerError> {
        check_time(from)?;
        let from = units_at_or_after(from);
        Ok(Self {
            clear: from,
            next: from,
            met: None,
        })
    }
}

/// What a search has to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The first instant of the grid at which the two are within the distance.
    Met(Time),
    /// They are not within it at any time from the start of the search to the time asked for.
    Clear,
    /// The room for steps ran out before the time asked for: the search goes on from where it is.
    Unfinished,
    /// They are never within it from the start of the search on: they do not come to the same distances from the centre, or one has gone for good.
    Never,
}

/// Two bodies that go round the same centre, the distance at which they meet, and how far ahead the clock of the second is of the clock of the first.
#[derive(Clone, Debug)]
pub struct Meeting {
    body: Orbiting,
    other: Orbiting,
    distance: f64,
    /// In units of the grid.
    ahead: i128,
    margin: f64,
}

/// One of the two.
#[derive(Clone, Debug)]
struct Orbiting {
    places: PreparedElements,
    shape: Shape,
    /// `G M` of the centre as this orbit's period and axis say it.
    mu: f64,
    nearest: f64,
    /// Endless for a hyperbola.
    farthest: f64,
    /// Where the body is instead of where the ellipse has it, if it goes by a path.
    path: Option<Arc<dyn Followed>>,
}

/// Where a body is from the centre, how it goes, and how far out it is.
struct State {
    place: [f64; 3],
    velocity: [f64; 3],
    out: f64,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Orbiting {
    fn of(elements: &Elements) -> Result<Self, KeplerError> {
        let places = elements.prepare(Precision::MINIMUM)?;
        let shape = places.shape();
        let size = shape.ratio.abs();
        Ok(Self {
            mu: shape.speed_scale * shape.speed_scale * shape.radius,
            nearest: shape.radius * size,
            farthest: if elements.is_a_hyperbola() {
                f64::INFINITY
            } else {
                shape.radius * (2.0 - size)
            },
            places,
            shape,
            path: None,
        })
    }

    /// The body goes by `path`, which strays from the ellipse by no more than [`STRAY`]: the bounds the steps rely on are widened by that.
    fn follow(&mut self, path: Arc<dyn Followed>) {
        self.nearest *= 1.0 - STRAY;
        self.farthest *= 1.0 + STRAY;
        self.mu *= 1.0 + STRAY;
        self.path = Some(path);
    }

    fn is_a_hyperbola(&self) -> bool {
        self.shape.ratio < 0.0
    }

    /// The state at a time of the grid, in `f64`: the formulas of the wide places (`PreparedElements::place_at`).
    fn state(&self, units: i128) -> Result<State, KeplerError> {
        if let Some(path) = &self.path {
            let (place, velocity) = path.state(seconds_on_the_grid(units));
            return Ok(State {
                place,
                velocity,
                out: libm::sqrt(dot(place, place)),
            });
        }
        let Shape {
            radius,
            ratio,
            minor,
            speed_scale,
            sine_of_periapsis,
            cosine_of_periapsis,
            plane: (first, second),
        } = self.shape;
        let mean = self.places.mean_anomaly_at(on_the_grid(units))?;
        // The place in units of the semi-major axis, toward the periapsis and a quarter turn on; the speed the same way; and the distance.
        let (x, y, toward, along, distance) = if self.is_a_hyperbola() {
            let size = -ratio;
            let side = if mean < 0.0 { -1.0 } else { 1.0 };
            let anomaly = if mean == 0.0 {
                0.0
            } else {
                first_hyperbolic_guess(size, mean.abs())
            };
            let sinh = libm::sinh(anomaly);
            let half = libm::sinh(anomaly / 2.0);
            let half_versine = half * half;
            let cosh = 1.0 + 2.0 * half_versine;
            let distance = size * cosh + 2.0 * half_versine;
            let speed = speed_scale / distance;
            (
                size - 2.0 * half_versine,
                minor * sinh * side,
                -speed * sinh * side,
                speed * minor * cosh,
                distance,
            )
        } else {
            let reflected = mean > std::f64::consts::PI;
            let (half_turn, side) = if reflected {
                (std::f64::consts::TAU - mean, -1.0)
            } else {
                (mean, 1.0)
            };
            let anomaly = first_guess(ratio, half_turn);
            let sine = libm::sin(anomaly);
            let half = libm::sin(anomaly / 2.0);
            let half_versine = half * half;
            let distance = ratio + 2.0 * (1.0 - ratio) * half_versine;
            let speed = speed_scale / distance;
            (
                ratio - 2.0 * half_versine,
                minor * sine * side,
                -speed * sine * side,
                speed * minor * libm::cos(anomaly),
                distance,
            )
        };
        let turned = |a: f64, b: f64| {
            (
                a * cosine_of_periapsis - b * sine_of_periapsis,
                a * sine_of_periapsis + b * cosine_of_periapsis,
            )
        };
        let combine = |(a, b): (f64, f64)| [0, 1, 2].map(|axis| a * first[axis] + b * second[axis]);
        Ok(State {
            place: combine(turned(x * radius, y * radius)),
            velocity: combine(turned(toward, along)),
            out: distance * radius,
        })
    }

    /// The most speed the body has at `radius` from the centre or farther out, the nearest it comes being no nearer (vis-viva).
    fn most_speed_beyond(&self, radius: f64) -> f64 {
        let by_axis = if self.is_a_hyperbola() {
            1.0 / self.shape.radius
        } else {
            -1.0 / self.shape.radius
        };
        // (A path's speed is within a tenth of the ellipse's, which the mass is already widened by a tenth for.)
        let stray = if self.path.is_some() {
            1.0 + STRAY
        } else {
            1.0
        };
        stray * libm::sqrt((self.mu * (2.0 / radius + by_axis)).max(0.0))
    }
}

/// The instant of the grid.
fn on_the_grid(units: i128) -> Time {
    Time {
        units,
        units_per_second: INSTANTS_PER_SECOND,
    }
}

/// The seconds of a time of the grid.
fn seconds_on_the_grid(units: i128) -> f64 {
    units as f64 / f64::from(INSTANTS_PER_SECOND)
}

/// The first unit of the grid at or after a time the clock holds.
fn units_at_or_after(time: Time) -> i128 {
    let numerator = time.units * i128::from(INSTANTS_PER_SECOND);
    let per_second = i128::from(time.units_per_second);
    numerator.div_euclid(per_second) + i128::from(numerator.rem_euclid(per_second) != 0)
}

/// The last unit of the grid at or before a time the clock holds.
fn units_at_or_before(time: Time) -> i128 {
    (time.units * i128::from(INSTANTS_PER_SECOND)).div_euclid(i128::from(time.units_per_second))
}

impl Meeting {
    /// `body` and `other` go round the same centre; they meet when they are no farther than `distance` voxels apart. `ahead` is how far the clock of `other` is ahead
    /// of the clock of `body` (behind, if below nothing), as a time from nothing. Refused: elements that are no orbit, a distance that is not above nothing, and a
    /// time the clock cannot hold.
    pub fn new(
        body: &Elements,
        other: &Elements,
        distance: f64,
        ahead: Time,
    ) -> Result<Self, KeplerError> {
        if !(distance > 0.0 && distance.is_finite()) {
            return Err(KeplerError::Invalid(
                "two bodies meet at a distance above nothing",
            ));
        }
        check_time(ahead)?;
        let (body, other) = (Orbiting::of(body)?, Orbiting::of(other)?);
        let margin = ASKED_IN_WIDE_WITHIN + 1.0e-9 * (body.shape.radius + other.shape.radius);
        Ok(Self {
            body,
            other,
            distance,
            ahead: units_at_or_before(ahead),
            margin,
        })
    }

    /// The second body goes by `path` in place of its ellipse.
    #[must_use]
    pub fn following(mut self, path: Arc<dyn Followed>) -> Self {
        self.other.follow(path);
        self
    }

    /// Whether the distances from the centre that the two come to are farther apart than the distance they meet at.
    fn do_not_come_to_the_same_distances(&self) -> bool {
        self.body.nearest > self.other.farthest + self.distance
            || self.other.nearest > self.body.farthest + self.distance
    }

    /// Takes the search on to `until`, or as far as `steps` looks take it (each look takes one from `steps`; finding the instant once it is between two looks takes
    /// none, and is some forty looks in wide numbers).
    pub fn search(
        &self,
        search: &mut MeetingSearch,
        until: Time,
        steps: &mut u32,
    ) -> Result<Progress, KeplerError> {
        check_time(until)?;
        if let Some(met) = search.met {
            return Ok(Progress::Met(on_the_grid(met)));
        }
        if self.do_not_come_to_the_same_distances() {
            return Ok(Progress::Never);
        }
        let held = |units: i128| units.unsigned_abs() < MOST_UNITS;
        let until = units_at_or_before(until);
        while search.next <= until && held(search.next) && held(search.next + self.ahead) {
            if *steps == 0 {
                return Ok(Progress::Unfinished);
            }
            *steps -= 1;
            let mine = self.body.state(search.next)?;
            let its = self.other.state(search.next + self.ahead)?;
            let gap = difference(mine.place, its.place);
            let mut apart = libm::sqrt(dot(gap, gap));
            let mut closing = if apart > 0.0 {
                dot(gap, difference(mine.velocity, its.velocity)) / apart
            } else {
                0.0
            };
            if apart - self.distance < self.margin {
                (apart, closing) = self.apart_in_wide(search.next)?;
            }
            let over = apart - self.distance;
            if over <= 0.0 {
                let (mut low, mut high) = (search.clear, search.next);
                while high - low > 1 {
                    let middle = low + (high - low) / 2;
                    if self.apart_in_wide(middle)?.0 > self.distance {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                search.met = Some(high);
                return Ok(Progress::Met(on_the_grid(high)));
            }
            if self.has_gone(&mine, &its) {
                return Ok(Progress::Never);
            }
            search.clear = search.next;
            search.next = search
                .next
                .saturating_add(self.step(&mine, &its, over, closing));
        }
        Ok(Progress::Clear)
    }

    /// Whether one of the two is on a hyperbola, going out, and beyond where the other ever comes by more than the distance.
    fn has_gone(&self, mine: &State, its: &State) -> bool {
        let gone = |body: &Orbiting, state: &State, other: &Orbiting| {
            body.is_a_hyperbola()
                && dot(state.place, state.velocity) > 0.0
                && state.out > other.farthest + self.distance
        };
        gone(&self.body, mine, &self.other) || gone(&self.other, its, &self.body)
    }

    /// How many units of the grid the two cannot close a gap of `over` in, the gap changing at `closing` now.
    fn step(&self, mine: &State, its: &State, over: f64, closing: f64) -> i128 {
        // (Half its distance from the centre is as near as either comes in the step, which is no nearer than it ever comes.)
        let low = (mine.out * 0.5).max(self.body.nearest);
        let its_low = (its.out * 0.5).max(self.other.nearest);
        let pull = self.body.mu / (low * low) + self.other.mu / (its_low * its_low);
        // The gap after a time t is at least over + closing t - pull t^2 / 2.
        let root = libm::sqrt(closing * closing + 2.0 * pull * over);
        let by_the_gap = if closing < 0.0 {
            2.0 * over / (root - closing)
        } else {
            (closing + root) / pull
        };
        let by_the_body = 0.5 * mine.out / self.body.most_speed_beyond(low);
        let by_the_other = 0.5 * its.out / self.other.most_speed_beyond(its_low);
        let seconds = by_the_gap
            .min(by_the_body)
            .min(by_the_other)
            .max(SHORTEST_STEP);
        ((seconds * f64::from(INSTANTS_PER_SECOND)) as i128).max(1)
    }

    /// How far apart the two are at a time of the grid, and how fast that changes, from the wide places.
    fn apart_in_wide(&self, units: i128) -> Result<(f64, f64), KeplerError> {
        let mine = self.body.places.place_at(on_the_grid(units))?;
        let its = match &self.other.path {
            // (A path is worked out in `f64`: these are its numbers, held exactly.)
            Some(path) => {
                let (place, velocity) = path.state(seconds_on_the_grid(units + self.ahead));
                let width = mine.position[0].precision();
                let wide = |value: f64| {
                    WideFloat::from_f64(value, width).map_err(|_| {
                        KeplerError::Invalid("a path has a body at a place that is no number")
                    })
                };
                Place {
                    position: [wide(place[0])?, wide(place[1])?, wide(place[2])?],
                    velocity: [wide(velocity[0])?, wide(velocity[1])?, wide(velocity[2])?],
                }
            }
            None => self
                .other
                .places
                .place_at(on_the_grid(units + self.ahead))?,
        };
        let less = |a: &[WideFloat; 3], b: &[WideFloat; 3]| -> [f64; 3] {
            [0, 1, 2].map(|axis| (&a[axis] - &b[axis]).to_f64())
        };
        let gap = less(&mine.position, &its.position);
        let apart = libm::sqrt(dot(gap, gap));
        let closing = if apart > 0.0 {
            dot(gap, less(&mine.velocity, &its.velocity)) / apart
        } else {
            0.0
        };
        Ok((apart, closing))
    }
}
