//! When a ship on an orbit comes into the sphere of a body that goes round what the ship goes round (`docs/specs/time-warp-spec.md`, phase 5): `wide_kepler`'s search
//! over the two orbits, in the times of a rail. The ship goes by one time and the body by another (the elapsed time and the sky date, [`crate::rail::RailTimes`]).

use std::sync::Arc;

use wide_kepler::{Followed, Meeting, MeetingSearch, Progress, Time};

use crate::rail::{ComputedPath, Orbit, RailError, RailTime};

impl Followed for ComputedPath {
    fn state(&self, seconds: f64) -> ([f64; 3], [f64; 3]) {
        self.0.state(seconds)
    }
}

/// A search for the instant a ship comes into a sphere, taken on as far as it is asked, a piece at a time.
#[derive(Clone, Debug)]
pub struct Approach {
    meeting: Meeting,
    search: MeetingSearch,
}

/// What a look at an [`Approach`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    /// The ship is within the distance from this instant (of the ship's time), the first at which it is.
    Within(RailTime),
    /// It is not within it at any time from where the search started to the time asked for.
    NotYet,
    /// The room for looks ran out before the time asked for: ask again, and it goes on.
    Behind,
    /// It never is, from where the search started on.
    Never,
}

impl Approach {
    /// A search from `from`, the ship's time, for the ship on `ship` coming within `distance` voxels of the body on `body`, both round one centre. `ahead` is how far
    /// the body's time is ahead of the ship's, in ticks of a clock of `ticks_per_second`.
    pub fn new(
        ship: &Orbit,
        body: &Orbit,
        distance: f64,
        ahead: i64,
        ticks_per_second: u32,
        from: RailTime,
    ) -> Result<Self, RailError> {
        let ahead = Time {
            units: i128::from(ahead),
            units_per_second: ticks_per_second,
        };
        let mut meeting = Meeting::new(&ship.elements, &body.elements, distance, ahead)?;
        if let Some(series) = &body.series {
            meeting = meeting.following(Arc::new(series.clone()));
        }
        Ok(Self {
            meeting,
            search: MeetingSearch::starting(from.wide())?,
        })
    }

    /// Takes the search on to `until`, of the ship's time, or as far as `looks` take it (each takes one from it).
    pub fn look(&mut self, until: RailTime, looks: &mut u32) -> Result<Looked, RailError> {
        Ok(
            match self.meeting.search(&mut self.search, until.wide(), looks)? {
                Progress::Met(instant) => Looked::Within(RailTime::of_instant(instant)),
                Progress::Clear => Looked::NotYet,
                Progress::Unfinished => Looked::Behind,
                Progress::Never => Looked::Never,
            },
        )
    }
}
