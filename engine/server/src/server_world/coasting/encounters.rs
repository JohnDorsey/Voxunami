//! **Coming into the sphere of a body** (`docs/specs/time-warp-spec.md`, phase 5): a ship on a rail round a planet that comes into the sphere of influence of a moon
//! of it (or, round a star, of one of its planets) goes on the rail round that body **at the instant it crosses**, as one that leaves a sphere goes on round what the
//! planet goes round. There is no closed form for the instant: it is searched for (`wide_kepler::Meeting`), a function of the ship's orbit and the body's and of
//! nothing else, so it is the same at every tick rate and every time warp.
//!
//! What is searched is kept for each ship ([`Watches`]) and taken on to the present at each placing of the rails, so that a tick costs what the tick added. A
//! placing of the rails has room for [`MOST_LOOKS_AT_ONCE`] looks, shared by the ships and by the bodies of each, so that it never takes long: a ship that has far to
//! catch up (a world loaded long after, a very fast warp) stays on its rail and is looked at again at the next, and is handed over at the instant it crossed whenever
//! that is found.
//!
//! **A body whose air reaches past its sphere** (a light moon) is not handed to: to come into its air is to come down.

use std::cmp::Ordering;

use voxel_space::{GridId, LevelIndex};
use world_storage::rail::{Approach, Centre, Looked, Orbit, RailTime};

use super::*;

/// The most looks the approaches of all ships take in one placing of the rails (each is 2 to 3 microseconds).
pub(crate) const MOST_LOOKS_AT_ONCE: u32 = 2_000;

/// The looks a ship has however many ships share the room.
pub(crate) const FEWEST_LOOKS_A_SHIP: u32 = 16;

/// A body with a sphere that a ship can come into.
pub(super) struct Enterable {
    id: GridId,
    level: LevelIndex,
    /// What it goes round.
    centre: GridId,
    orbit: Orbit,
    /// How far from its middle a ship is in its sphere: its sphere of influence, or its air where that reaches farther.
    distance: f64,
    /// Whether its air reaches as far as its sphere, so that a ship that comes to it comes down.
    air_first: bool,
}

/// The search for one body.
#[derive(Debug)]
struct Watch {
    body: GridId,
    orbit: Orbit,
    distance: f64,
    /// `None` for a body that is never come to.
    approach: Option<Approach>,
    /// The time the search has found nothing up to.
    cleared: RailTime,
}

/// The searches for one ship, for the bodies that go round what it goes round.
#[derive(Debug)]
pub(crate) struct Watches {
    /// The ship's orbit, and how far the sky was ahead of the ships' time, that these are the searches for.
    orbit: Orbit,
    ahead: i64,
    /// The time the ship has been looked at up to, for every body there was: what a body that is new, or has changed, is searched for from, so that nothing is come
    /// to in the past. At first it is where the searches start.
    from: RailTime,
    watches: Vec<Watch>,
    /// Whether the last asking ran out of looks: the ship has not been looked at as far as the present, and may be in a sphere it is not handed to yet.
    pub(super) behind: bool,
}

/// What is ahead of a ship, as far as was asked.
pub(super) enum Ahead {
    /// It comes into the sphere of this body at this instant.
    Enters(GridId, RailTime),
    /// It comes into none.
    Nothing,
    /// The looks ran out first.
    NotKnownYet,
}

/// The later of two times.
fn later(first: RailTime, second: RailTime) -> RailTime {
    if first.compare(second) == Ordering::Less {
        second
    } else {
        first
    }
}

impl Enterable {
    /// What the body goes round.
    pub(super) fn centre(&self) -> GridId {
        self.centre
    }
    pub(super) fn id(&self) -> GridId {
        self.id
    }

    /// Whether to come to it is to come into its air.
    pub(super) fn is_come_to_in_its_air(&self) -> bool {
        self.air_first
    }

    /// The seconds it takes to go round.
    pub(super) fn period(&self) -> f64 {
        self.orbit.period().abs()
    }
}

impl Watches {
    /// No searches yet, for a ship on `orbit` looked at from `from` on.
    pub(super) fn new(orbit: Orbit, ahead: i64, from: RailTime) -> Self {
        Self {
            orbit,
            ahead,
            from,
            watches: Vec::new(),
            behind: false,
        }
    }

    /// Whether these are the searches of this orbit with the sky this far ahead.
    pub(in crate::server_world) fn are_for(&self, orbit: &Orbit, ahead: i64) -> bool {
        self.ahead == ahead && self.orbit == *orbit
    }

    /// The time the ship has been looked at up to.
    pub(in crate::server_world) fn looked_to(&self) -> RailTime {
        self.from
    }

    /// Whether no body that was asked about is ever come to.
    pub(super) fn never_meet_any(&self) -> bool {
        self.watches.iter().all(|watch| watch.approach.is_none())
    }

    /// The first instant up to `until` at which the ship is in the sphere of one of `bodies` that goes round `centre` in `level`, taking `looks` to find it.
    pub(super) fn first_entry(
        &mut self,
        bodies: &[Enterable],
        centre: GridId,
        level: LevelIndex,
        until: RailTime,
        ticks_per_second: u32,
        looks: &mut u32,
    ) -> Ahead {
        let here = |body: &&Enterable| body.centre == centre && body.level == level;
        self.watches
            .retain(|watch| bodies.iter().filter(here).any(|body| body.id == watch.body));
        let mut first: Option<(RailTime, GridId)> = None;
        let mut behind = false;
        let mut left = bodies.iter().filter(here).count() as u32;
        for body in bodies.iter().filter(here) {
            // (An equal share of what is left for each body still to be asked about, so that no body's search waits for another's.)
            let share = looks.div_ceil(left.max(1));
            left = left.saturating_sub(1);
            let index = self.watches.iter().position(|watch| watch.body == body.id);
            let same = index.is_some_and(|index| {
                let watch = &self.watches[index];
                watch.orbit == body.orbit && watch.distance == body.distance
            });
            if !same {
                // (A body that has changed, its mass or its path, is searched for from where the ship has been looked at to: what is behind that has been.)
                let from = index.map_or(self.from, |index| {
                    later(self.from, self.watches[index].cleared)
                });
                let watch = Watch {
                    body: body.id,
                    orbit: body.orbit.clone(),
                    distance: body.distance,
                    approach: Approach::new(
                        &self.orbit,
                        &body.orbit,
                        body.distance,
                        self.ahead,
                        ticks_per_second,
                        from,
                    )
                    .ok(),
                    cleared: from,
                };
                match index {
                    Some(index) => self.watches[index] = watch,
                    None => self.watches.push(watch),
                }
            }
            let Some(watch) = self.watches.iter_mut().find(|watch| watch.body == body.id) else {
                continue;
            };
            let Some(approach) = watch.approach.as_mut() else {
                continue;
            };
            // (A body after one that was found needs to be looked at only up to that instant.)
            let as_far_as = first.map_or(until, |(instant, _)| instant);
            let mut own = share;
            let looked = approach.look(as_far_as, &mut own);
            *looks -= share - own;
            match looked {
                Ok(Looked::Within(instant)) => {
                    let sooner = first.is_none_or(|(found, _)| instant.compare(found).is_lt());
                    if sooner && !instant.compare(until).is_gt() {
                        first = Some((instant, body.id));
                    }
                }
                Ok(Looked::NotYet) => watch.cleared = later(watch.cleared, as_far_as),
                Ok(Looked::Behind) => behind = true,
                // (A search that cannot be made finds nothing, as one that never can.)
                Ok(Looked::Never) | Err(_) => watch.approach = None,
            }
        }
        self.behind = behind;
        if !behind && first.is_none() {
            self.from = later(self.from, until);
        }
        match first {
            _ if behind => Ahead::NotKnownYet,
            Some((instant, body)) => Ahead::Enters(body, instant),
            None => Ahead::Nothing,
        }
    }
}

impl ServerWorld {
    /// Every planet that a ship can come into the sphere of: it goes round another on a rail, and pulls.
    pub(super) fn bodies_that_can_be_entered(&self) -> Vec<Enterable> {
        self.data
            .grids()
            .iter()
            .filter(|(_, body)| body.terrain.is_some())
            .filter_map(|(id, body)| {
                let orbit = body.rail.as_ref()?.orbit.as_ref()?;
                let Centre::Grid(centre) = orbit.around else {
                    return None;
                };
                let sphere = self.sphere_of_influence(id)?;
                if self.mass_parameter_of(body) <= 0.0 {
                    return None;
                }
                let air = top_of_the_air(body);
                Some(Enterable {
                    id,
                    level: body.level,
                    centre,
                    orbit: orbit.clone(),
                    // (A hair inside, so that a ship that has just come out of the sphere is not in it: see `SPHERE_SLACK`.)
                    distance: sphere.max(air) * (1.0 - SPHERE_SLACK),
                    air_first: air >= sphere,
                })
            })
            .collect()
    }

    /// How far the sky is ahead of the ships' time, in ticks.
    pub(in crate::server_world) fn sky_ahead(&self) -> i64 {
        let ahead = i128::from(self.data.sky_date()) - i128::from(self.data.elapsed_time());
        ahead.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
    }

    /// Where the search along a path on `orbit` starts: when it was put on the orbit (or `now`, for one that does not say), and no earlier than the sky was last set
    /// back, before which the bodies were not where their rails now say.
    pub(super) fn search_from(&self, orbit: &Orbit, now: RailTime) -> RailTime {
        let set_back = RailTime::of_tick(self.data.sky_set_back_at(), self.rail_ticks_per_second);
        let since = orbit.since.unwrap_or(now);
        if self.data.sky_set_back_at() == 0 {
            since
        } else {
            later(since, set_back)
        }
    }
}
