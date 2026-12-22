//! The hand-over of a body from the sphere of influence of a planet to that of what the planet goes round (E16 phase B of `docs/orbits-and-thrust-plan.md`).
//!
//! A ship on an orbit round a planet that is itself on an orbit round something else (patched conics, as the owner chose) leaves the planet's sphere at an **instant**, and from then
//! on goes round what the planet goes round: the orbit that its state at that instant is on. The instant is found in closed form and rounded up to a grid of 2^-31 of a second
//! ([`Orbit::leaves_at`]), so that it does not depend on any tick rate: a server only asks whether a tick is at or past it, and the ship is on the right orbit at every tick however many
//! spheres it has crossed since the one before. The state at the instant is the ship's from the planet (its orbit) and the planet's from what it goes round (its orbit), added, in wide numbers; the
//! new orbit is [`Orbit::from_wide_state`] of that, so the path is continuous there to the width of the new elements.
//!
//! **And down into the sphere of a body that goes round what the ship goes round** ([`Orbit::handed_down_between`]), at the instant [`crate::rail::Approach`] finds: the
//! same, with the body's state taken away where the other adds it.
//!
//! **The width** (the owner's rule, `docs/decisions/world-and-sky.md`). A hand-over makes an orbit as wide as the one it is made from, never wider, so that a ship's numbers do not grow with the
//! spheres it goes through. How wide a ship's orbit is at all is decided by the server, from what a player has asked a prediction to show ([`Orbit::with_width`]): 128 bits for a ship
//! nothing was asked of.

use wide_float::{Precision, WideFloat};

use voxel_space::GridId;

use crate::rail::{Centre, Orbit, RailError, RailTime};
use wide_kepler::Elements;

/// Which way a sphere is crossed: out of it, to what its body goes round, or into it, to its body.
enum Side {
    Out { to: Centre },
    In { to: Centre },
}

/// Bits over the width of the new elements that the two states are worked out in: the fit of an orbit from a state needs that many (`wide_kepler`'s fit works in them).
const BITS_OF_THE_STATE_OVER_THE_ORBIT: u32 = 128;

impl Orbit {
    /// The first instant of the grid of 2^-31 of a second, at or after `after`, at which the body is at least `radius` voxels from the centre of its orbit, or `None` if it never is
    /// (an ellipse that does not go that far out; an orbit that does not leave before the clock ends: 2^65 seconds). A body that is out at `after` leaves at the first instant of the grid at
    /// or after `after`.
    pub fn leaves_at(&self, radius: f64, after: RailTime) -> Result<Option<RailTime>, RailError> {
        // (A radius that is not a number is refused here, and one that is not above nothing by `wide_kepler`.)
        let distance = WideFloat::from_f64(radius, Precision::MINIMUM)
            .map_err(|_| RailError::Invalid("a sphere has a radius above nothing"))?;
        let found = self
            .elements
            .leaves_at(&distance, after.wide(), self.width())?;
        Ok(found.map(RailTime::of_instant))
    }

    /// The first instant of the grid of 2^-31 of a second, at or after `after`, at which the body is no farther than `radius` voxels from the centre of its orbit, or
    /// `None` if it never is (an orbit whose nearest point is no nearer; a hyperbola that has passed): when it comes down into the air of what it goes round.
    pub fn falls_to(&self, radius: f64, after: RailTime) -> Result<Option<RailTime>, RailError> {
        let distance = WideFloat::from_f64(radius, Precision::MINIMUM)
            .map_err(|_| RailError::Invalid("a sphere has a radius above nothing"))?;
        let found = self
            .elements
            .falls_to(&distance, after.wide(), self.width())?;
        Ok(found.map(RailTime::of_instant))
    }

    /// The orbit round what `centre` goes round that a body on this orbit is on at `at`: this orbit is round the body whose orbit is `centre`, so the state of the body from what that
    /// goes round is the two states added. `mu` is `G M` of what `centre` goes round. The orbit has the width of this one, at most
    /// `widest_bits` (a server setting) and at least the 128 bits a rail has. It starts at `at`, is one change further along the path than this orbit ([`Orbit::changes`]) and has the same
    /// prediction asked for ([`Orbit::predicted`]).
    ///
    /// Refused: a state that is on no orbit (a body going straight at the middle or away from it, at rest, at the speed of escape), a `mu` that is not above nothing, and an orbit outside the limits
    /// of a rail (see [`Orbit::from_elements`]).
    pub fn handed_over_to(
        &self,
        centre: &Orbit,
        mu: f64,
        at: RailTime,
        widest_bits: u64,
    ) -> Result<Orbit, RailError> {
        self.handed_over_between(centre, at, mu, at, widest_bits)
    }

    /// As [`Orbit::handed_over_to`], for an orbit whose centre goes by another time than the body (a ship goes by the elapsed time and a planet by the sky date, see
    /// [`crate::rail::RailTimes`]): `centre_at` is the centre's time at the instant `at` of the body.
    pub fn handed_over_between(
        &self,
        centre: &Orbit,
        centre_at: RailTime,
        mu: f64,
        at: RailTime,
        widest_bits: u64,
    ) -> Result<Orbit, RailError> {
        self.on_the_other_side(
            Side::Out { to: centre.around },
            centre,
            centre_at,
            mu,
            at,
            widest_bits,
        )
    }

    /// The orbit round the body `into`, whose orbit is `body`, that a body on this orbit is on at `at`: the two go round the same thing, so the state of this one from
    /// `into` is the difference of the two states. `body_at` is the time `into` goes by at the instant `at` of this body, and `mu` is its `G M`. The width, the start,
    /// the count of changes and what is refused are as for [`Orbit::handed_over_to`]: this is the crossing of a sphere the other way.
    pub fn handed_down_between(
        &self,
        into: GridId,
        body: &Orbit,
        body_at: RailTime,
        mu: f64,
        at: RailTime,
        widest_bits: u64,
    ) -> Result<Orbit, RailError> {
        self.on_the_other_side(
            Side::In {
                to: Centre::Grid(into),
            },
            body,
            body_at,
            mu,
            at,
            widest_bits,
        )
    }

    /// The orbit on the other side of the crossing of a sphere, the sphere being that of the body whose orbit is `of_the_sphere`.
    fn on_the_other_side(
        &self,
        side: Side,
        of_the_sphere: &Orbit,
        its_time: RailTime,
        mu: f64,
        at: RailTime,
        widest_bits: u64,
    ) -> Result<Orbit, RailError> {
        let mu = WideFloat::from_f64(mu, Precision::MINIMUM)
            .ok()
            .filter(WideFloat::is_positive)
            .ok_or(RailError::Invalid(
                "what a body goes round weighs something",
            ))?;
        let bits = self.width_bits().min(widest_bits);
        let precision = Precision::new(bits.max(Precision::MINIMUM.bits()))
            .map_err(|_| RailError::Invalid("the width of a rail is a number of bits"))?;
        let working = precision.widened_by(BITS_OF_THE_STATE_OVER_THE_ORBIT);
        let own = self.elements.place_at(at.wide(), working)?;
        let its = of_the_sphere.elements.place_at(its_time.wide(), working)?;
        let (around, position, velocity) = match side {
            Side::Out { to } => {
                let added = |first: &[WideFloat; 3], second: &[WideFloat; 3]| {
                    [0, 1, 2].map(|axis| &first[axis] + &second[axis])
                };
                (
                    to,
                    added(&own.position, &its.position),
                    added(&own.velocity, &its.velocity),
                )
            }
            Side::In { to } => {
                let less = |first: &[WideFloat; 3], second: &[WideFloat; 3]| {
                    [0, 1, 2].map(|axis| &first[axis] - &second[axis])
                };
                (
                    to,
                    less(&own.position, &its.position),
                    less(&own.velocity, &its.velocity),
                )
            }
        };
        let mut handed_over =
            Orbit::from_wide_state(around, &position, &velocity, &mu, at, precision)?;
        // (One change further on the path of the same state, and the prediction that was asked for is the same.)
        handed_over.changes = self.changes.saturating_add(1);
        handed_over.predicted = self.predicted;
        Ok(handed_over)
    }

    /// How wide the orbit is: the bits of its elements (that of the radius; the phase has more).
    fn width(&self) -> Precision {
        self.elements.radius.precision()
    }

    /// How wide the orbit is, in bits.
    pub fn width_bits(&self) -> u64 {
        self.width().bits()
    }

    /// This orbit with its numbers held in `bits` bits (at least the 128 a rail has), the phase in as many more as it has over them now: **the same orbit** if that is more than it has,
    /// and the nearest one of that width if it is less. All else about it is kept.
    pub fn with_width(&self, bits: u64) -> Result<Orbit, RailError> {
        let refused = |_| RailError::Invalid("the width of a rail is a number of bits");
        let precision = Precision::new(bits.max(Precision::MINIMUM.bits())).map_err(refused)?;
        let extra = self
            .elements
            .phase
            .precision()
            .bits()
            .saturating_sub(self.width_bits());
        let of_the_phase =
            Precision::new(precision.bits().saturating_add(extra)).map_err(refused)?;
        let held = &self.elements;
        let elements = Elements {
            normal: [0, 1, 2].map(|axis| held.normal[axis].rounded_to(precision)),
            radius: held.radius.rounded_to(precision),
            ratio: held.ratio.rounded_to(precision),
            periapsis: held.periapsis.rounded_to(precision),
            period: held.period.rounded_to(precision),
            phase: held.phase.rounded_to(of_the_phase),
        };
        let mut orbit = Orbit::from_elements(self.around, elements)?;
        orbit.since = self.since;
        orbit.changes = self.changes;
        orbit.predicted = self.predicted;
        Ok(orbit)
    }

    /// How far, in voxels, this orbit has the body from where `reference`, round the same centre, has it at the first nearest point of `reference` at or after `after` (at `after` itself for
    /// one that has passed its nearest point for good): how near two workings of one path are where it matters.
    pub fn apart_at_periapsis(&self, reference: &Orbit, after: RailTime) -> Result<f64, RailError> {
        // (A hair out from the nearest point, so that the crossing there is found. An orbit that is never that near gives `after`.)
        let near = reference.nearest_distance() * (1.0 + 1.0e-9);
        let at = reference.falls_to(near, after)?.unwrap_or(after);
        let precision = self.width().max(reference.width()).widened_by(64);
        let own = self.elements.place_at(at.wide(), precision)?;
        let its = reference.elements.place_at(at.wide(), precision)?;
        let squares: f64 = [0, 1, 2]
            .map(|axis| (&own.position[axis] - &its.position[axis]).to_f64())
            .iter()
            .map(|part| part * part)
            .sum();
        Ok(libm::sqrt(squares))
    }
}
