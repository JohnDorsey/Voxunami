//! The prediction of the path of a ship through the spheres of influence it will cross (E16 phase B of `docs/orbits-and-thrust-plan.md`).
//!
//! A ship's path from the last time it was put on an orbit from a state (a manoeuvre, a push, a change of the mass of what it goes round) is a function of that orbit alone: the orbit round
//! the planet, the instant it leaves the planet's sphere, the orbit round what the planet goes round that its state is on there, and so on. A prediction **walks** that function ahead without
//! touching the world, with the same two functions the ship's hand-over uses, so that what is shown is the rails the ship will be on: to the bit for as long as its numbers keep their width, and rounded from them once they are narrowed (see [`super::width`], which also walks this function, to find how wide they must be).
//!
//! **A sphere the ship comes into** is on the path as one it leaves is, at the instant the hand-over finds (see [`super::encounters`]). That instant is searched for,
//! and a path that goes round and round without one is followed only so far: [`SEARCHED_FOR_PERIODS`] of the longest of the periods of the ship and the bodies, or
//! [`MOST_LOOKS_A_PREDICTION`] looks ([`PredictionEnd::NothingAsFarAsSearched`]).
//!
//! **How much is shown** (the owner's answers of 2026-11-03). The ship keeps [`Orbit::predicted`], the number of changes of sphere after the state that a player asked for, and
//! [`Orbit::changes`], the number it has been through. The motion of the ship through the spheres does not advance what was asked for: if the last rail shown goes through a planet's sphere
//! and the player waits until the ship has been through all those before it, the last rail shown is still that one. What is shown is that number of changes ahead, never more
//! than [`RailSettings::most_predicted_changes`] and never fewer than [`RailSettings::fewest_rails_shown`] rails (the one the ship is on and the ones after it): when the ship's motion brings the
//! end down to the fewest, the end moves on by itself. A path that is regenerated from the ship's saved orbit is what it was, however long the ship was away and however many spheres it went
//! through, since the orbit it is saved on is the one on its path where it is, with the number asked for kept.

use super::width::AskedPath;
use super::*;

/// How far ahead an entry into a sphere is searched for, in the longest of the periods of the ship and of the bodies it could come to.
const SEARCHED_FOR_PERIODS: f64 = 8.0;

/// The most looks a prediction takes for one of its rails.
const MOST_LOOKS_A_PREDICTION: u32 = 40_000;

/// A rail of a predicted path: the orbit, and the stretch of time the ship is on it.
#[derive(Clone, Debug, PartialEq)]
pub struct PredictedRail {
    pub orbit: Orbit,
    /// The time the ship goes on it: the instant of the crossing that put it there (or, for the rail it is on now, the time it was put on it).
    pub from: RailTime,
    /// The instant it leaves the sphere of what it goes round, comes down into its air or comes into the sphere of a body, on the grid of 2^-31 of a second, or `None`
    /// if the path goes on this rail as far as it is followed.
    pub until: Option<RailTime>,
}

/// Why a prediction stops where it does.
#[derive(Clone, Debug, PartialEq)]
pub enum PredictionEnd {
    /// The last rail is the one the ship stays on for ever: it never leaves the sphere of what it goes round, nor comes into its air.
    ForEver,
    /// The last rail comes down into the air of what it goes round (at its `until`), and the path is on no rail from then.
    ComesDown,
    /// The last rail leaves its sphere, or comes into one (at its `until`), and the path goes on, but no further than the changes asked for are shown.
    AsFarAsShown,
    /// The last rail comes into no sphere and leaves none as far as it was searched; a body it may yet come to is there.
    NothingAsFarAsSearched,
    /// The orbit the ship would be on after the last rail is not one a rail may have (it comes lower than the ground it goes round, or what it goes round pulls nothing): the ship comes
    /// off its rail there, and goes on as it was going.
    Lost(NotCoasting),
}

/// The path of a ship through the spheres it will cross, as far as is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Prediction {
    /// The rail the ship is on, and the ones after it: at least one.
    pub rails: Vec<PredictedRail>,
    pub end: PredictionEnd,
}

impl ServerWorld {
    /// How many changes of sphere ahead of an orbit a prediction shows: what was asked for after the ones gone through, but at least what the fewest rails need (one less, the rail the
    /// ship is on being one of them) and at most what the host allows.
    fn changes_to_show(&self, orbit: &Orbit) -> u32 {
        let asked = orbit.predicted.saturating_sub(orbit.changes);
        let floor = self.rail_settings.fewest_rails_shown.saturating_sub(1);
        asked
            .max(floor)
            .min(self.rail_settings.most_predicted_changes)
    }

    /// The path of a ship that is on a rail round a planet, as far as the changes of sphere shown go (see the module). Nothing in the world changes. `now` is the time of the world, for an
    /// orbit that was not made from a state and so does not say when it began. `None` for a ship that is not on a rail of this kind.
    pub fn predicted_path(&self, ship: GridId, now: RailTime) -> Option<Prediction> {
        let body = self.data.grids().get(ship)?;
        // (A planet on a rail goes round another and is not a ship that is predicted.)
        if body.terrain.is_some() {
            return None;
        }
        let first = body
            .rail
            .as_ref()
            .filter(|rail| is_a_coasting_rail(rail))?
            .orbit
            .clone()?;
        let asked = AskedPath {
            level: body.level,
            orbit: &first,
            searched_from: self.searched_from(ship, &first, now),
            changes: self.changes_to_show(&first),
            now,
        };
        let (rails, end) = self.path_from(&asked, first.clone());
        Some(Prediction { rails, end })
    }

    /// Where the search of the rail a ship is on has got to: what is behind that is not come to.
    fn searched_from(&self, ship: GridId, orbit: &Orbit, now: RailTime) -> RailTime {
        self.approaches
            .get(&ship)
            .filter(|watches| watches.are_for(orbit, self.sky_ahead()))
            .map_or_else(|| self.search_from(orbit, now), Watches::looked_to)
    }

    /// The rails of the path asked for, starting on `first` (the rail the ship is on, at any width), and why they end where they do. Nothing in the world changes.
    pub(super) fn path_from(
        &self,
        asked: &AskedPath<'_>,
        first: Orbit,
    ) -> (Vec<PredictedRail>, PredictionEnd) {
        let to_show = asked.changes as usize;
        let now = asked.now;
        let mut rails = Vec::new();
        let mut orbit = first;
        let bodies = self.bodies_that_can_be_entered();
        let end = loop {
            let mut ends = match orbit.around {
                Centre::Grid(parent) => self.data.grids().get(parent).and_then(|planet| {
                    let sphere = self.sphere_of_influence(parent);
                    end_of_a_rail(&orbit, sphere, top_of_the_air(planet), now).0
                }),
                Centre::Point(_) => None,
            };
            // (An entry into a sphere before that.)
            let mut may_yet_come_to_one = false;
            if let Centre::Grid(parent) = orbit.around {
                // (For the rail the ship is on, from where it has been looked at to.)
                let from = if rails.is_empty() {
                    asked.searched_from
                } else {
                    self.search_from(&orbit, now)
                };
                let furthest = self.searched_to(&orbit, parent, &bodies, from);
                let until = ends.map_or(furthest, |(instant, _)| instant);
                let mut watches = Watches::new(orbit.clone(), self.sky_ahead(), from);
                let mut looks = MOST_LOOKS_A_PREDICTION;
                match watches.first_entry(
                    &bodies,
                    parent,
                    asked.level,
                    until,
                    self.rail_ticks_per_second,
                    &mut looks,
                ) {
                    Ahead::Enters(entered, instant) => {
                        ends = Some((instant, entry_into(&bodies, entered)));
                    }
                    Ahead::Nothing => may_yet_come_to_one = !watches.never_meet_any(),
                    // (Not known as far as the end of the rail: the end is not known either.)
                    Ahead::NotKnownYet => {
                        ends = None;
                        may_yet_come_to_one = true;
                    }
                }
            }
            let until = ends.map(|(instant, _)| instant);
            rails.push(PredictedRail {
                from: orbit.since.unwrap_or(now),
                until,
                orbit: orbit.clone(),
            });
            let Some((instant, end)) = ends else {
                break if may_yet_come_to_one {
                    PredictionEnd::NothingAsFarAsSearched
                } else {
                    PredictionEnd::ForEver
                };
            };
            if matches!(end, RailEnd::ComesDown | RailEnd::ComesDownAt(_)) {
                break PredictionEnd::ComesDown;
            }
            if rails.len() > to_show {
                break PredictionEnd::AsFarAsShown;
            }
            let next = match end {
                RailEnd::Enters(entered) => self.orbit_into(&orbit, entered, instant),
                _ => self.orbit_after(&orbit, instant),
            };
            match next {
                Ok(next) => orbit = next,
                Err(error) => break PredictionEnd::Lost(error),
            }
        };
        (rails, end)
    }

    /// How far ahead of `from` a prediction searches `orbit`, round `centre`, for an entry into a sphere.
    fn searched_to(
        &self,
        orbit: &Orbit,
        centre: GridId,
        bodies: &[Enterable],
        from: RailTime,
    ) -> RailTime {
        let own = if orbit.is_a_hyperbola() {
            0.0
        } else {
            orbit.period().abs()
        };
        let longest = bodies
            .iter()
            .filter(|body| body.centre() == centre)
            .map(|body| body.period())
            .fold(own, f64::max);
        let ticks = (longest * SEARCHED_FOR_PERIODS * f64::from(self.rail_ticks_per_second))
            .min(1.0e18) as i64;
        from.moved_by_ticks(ticks, self.rail_ticks_per_second)
    }

    /// The player's "continue prediction": one more change of sphere is shown for a ship, if there is one more on its path and the host's most is not reached. Returns how many changes are
    /// shown now (the same as before if it could not go on), or `None` for a ship that is not on a rail of this kind. The number asked for is kept with the ship's orbit, so it is kept
    /// as the ship goes through the spheres, and with the ship in its file.
    pub fn continue_prediction(&mut self, ship: GridId, now: RailTime) -> Option<usize> {
        let prediction = self.predicted_path(ship, now)?;
        let shown = prediction.rails.len() - 1;
        let as_it_is = prediction.rails.into_iter().next()?.orbit;
        let mut orbit = as_it_is.clone();
        let to_show = self.changes_to_show(&orbit);
        if prediction.end != PredictionEnd::AsFarAsShown
            || to_show >= self.rail_settings.most_predicted_changes
        {
            return Some(shown);
        }
        orbit.predicted = orbit.changes + to_show + 1;
        // (The numbers are made as wide as the longer path needs.)
        let searched_from = self.searched_from(ship, &as_it_is, now);
        let asked = AskedPath {
            level: self.data.grids().get(ship)?.level,
            orbit: &orbit,
            searched_from,
            changes: to_show + 1,
            now,
        };
        let widest = self.rail_settings.widest_rail_bits;
        let bits = self.narrowest_width_that_holds(&asked, orbit.width_bits(), widest);
        let orbit = orbit.with_width(bits).ok()?;
        // (The same path, so what has been looked at of it stays looked at.)
        self.approaches.insert(
            ship,
            Watches::new(orbit.clone(), self.sky_ahead(), searched_from),
        );
        let _ = self.set_grid_rail(
            ship,
            Some(Rail {
                spin: None,
                orbit: Some(orbit),
            }),
        );
        Some(shown + 1)
    }
}
