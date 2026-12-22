//! **How wide the numbers of a ship's rail are** (the owner's rule, `docs/decisions/world-and-sky.md`): as wide as what a player has asked of its path needs, and no wider.
//!
//! - **Nothing asked beyond the rails that are shown by themselves: 128 bits**, however many spheres the ship goes through. A ship nobody plans with costs the same
//!   for ever.
//! - **A player asks for more** ("continue prediction"): the path is worked out at a width and again at [`BITS_OF_THE_REFERENCE`] more, and the width is doubled
//!   until the nearest point of the last rail asked for is the same to [`PERIAPSIS_ACCURACY`].
//! - **The ship comes to the end of what was asked**: the width is looked at again when the changes left are a power of two (so it is looked at a handful of times on
//!   a path of a hundred, and at the same places at every tick rate), and it is 128 bits once no more is left than is shown by itself.
//!
//! An orbit made wider is the same orbit ([`Orbit::with_width`]), so asking changes nothing about where the ship is now; it may move where the ship will be by less than
//! the narrower numbers were wrong by.

use voxel_space::{GridId, LevelIndex};
use world_storage::rail::{Orbit, RailTime};

use super::super::*;
use super::PredictedRail;

/// How right the nearest point of the last rail of a path asked for must be, in voxels: a millimetre, a voxel being a metre.
pub(crate) const PERIAPSIS_ACCURACY: f64 = 0.001;

/// How many times finer than the standard the two workings of one check must agree. A journey is checked more than once (when more is asked for, and again each time it
/// is narrowed), and what each check lets through adds up: with this margin all of them together stay far inside the standard. It costs some ten bits.
const MARGIN_OF_A_CHECK: f64 = 1024.0;

/// The bits more that a second working of a path is made with, to show what the first misses.
const BITS_OF_THE_REFERENCE: u64 = 64;

/// The 128 bits a rail has at least.
const NARROWEST: u64 = 128;

/// A path asked of a ship: the rail it starts on, where that rail has been searched to for an entry into a sphere, how many crossings ahead are asked for, and the
/// time of the asking (for an orbit that does not say when it began).
pub(super) struct AskedPath<'a> {
    pub level: LevelIndex,
    pub orbit: &'a Orbit,
    pub searched_from: RailTime,
    pub changes: u32,
    pub now: RailTime,
}

impl ServerWorld {
    /// The first width of `least`, twice that, and so on to `most`, at which the path asked for is right: `most` if none under it is (it is not worked out to find that).
    pub(super) fn narrowest_width_that_holds(
        &mut self,
        asked: &AskedPath<'_>,
        least: u64,
        most: u64,
    ) -> u64 {
        let mut bits = least;
        while bits < most {
            self.width_checks += 1;
            if self.holds(asked, bits) {
                break;
            }
            bits = bits.saturating_mul(2).min(most);
        }
        bits
    }

    /// Whether the path worked out in `bits` bits is the path: the same rails, and the last one's nearest point where a working of [`BITS_OF_THE_REFERENCE`] bits
    /// more (or of all the orbit has, if that is more still) has it.
    fn holds(&self, asked: &AskedPath<'_>, bits: u64) -> bool {
        let reference = asked
            .orbit
            .width_bits()
            .max(bits.saturating_add(BITS_OF_THE_REFERENCE));
        let path = |width: u64| {
            let orbit = asked.orbit.with_width(width).ok()?;
            Some(self.path_from(asked, orbit))
        };
        let (Some((rails, end)), Some((truth, truly_ends))) = (path(bits), path(reference)) else {
            return false;
        };
        let (Some(last), Some(true_last)): (Option<&PredictedRail>, _) =
            (rails.last(), truth.last())
        else {
            return false;
        };
        rails.len() == truth.len()
            && end == truly_ends
            && last.orbit.around == true_last.orbit.around
            && last
                .orbit
                .apart_at_periapsis(&true_last.orbit, true_last.from)
                .is_ok_and(|apart| apart <= self.periapsis_accuracy / MARGIN_OF_A_CHECK)
    }

    /// The orbit a ship is put on by a hand-over, at the width that what is still asked of its path needs: never wider than it comes, see the module.
    pub(super) fn narrowed(&mut self, ship: GridId, orbit: Orbit) -> Orbit {
        if orbit.width_bits() <= NARROWEST {
            return orbit;
        }
        let asked = orbit.predicted.saturating_sub(orbit.changes);
        let bits = if asked < self.rail_settings.fewest_rails_shown {
            NARROWEST
        } else if asked.is_power_of_two() {
            let Some(level) = self.data.grids().get(ship).map(|body| body.level) else {
                return orbit;
            };
            // (A hand-over is at an instant, which its orbit starts at: nothing here may depend on the tick that saw it.)
            let Some(now) = orbit.since else {
                return orbit;
            };
            let path = AskedPath {
                level,
                orbit: &orbit,
                searched_from: self.search_from(&orbit, now),
                changes: asked.min(self.rail_settings.most_predicted_changes),
                now,
            };
            self.narrowest_width_that_holds(&path, NARROWEST, orbit.width_bits())
        } else {
            return orbit;
        };
        orbit.with_width(bits).unwrap_or(orbit)
    }
}
