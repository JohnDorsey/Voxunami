//! **The rate of time** (`docs/specs/time-warp-spec.md`, phase 4). A tick of play brings `rate` ticks of the elapsed time and of the sky date: the planets and the ships on
//! their rails go as far as that, and everything else, which keeps the time of play, goes on at its own pace. What a planet carries is carried by its place as always, and
//! **turned with it by what the physics does not turn**: the ground goes the tick of the pace of play that the physics gives it, and the world the rest, so what is
//! near a planet stays where it was against its ground however fast the planet turns (see `date_jump`, which does it for a date that is set).
//!
//! **What holds a rate back.** A free ship that nothing carries and no rail holds, and a player out in a level that nothing carries: they would be left behind by the
//! planets. The rate is 1 while one does, and who it is can be asked ([`ServerWorld::warp_held_by`]). A ship left alone for a second of play goes on a rail
//! (`coasting`), and no longer holds.

use protocol::EntityId;
use voxel_space::{GridId, Orientation};
use world_storage::rail::RailTime;

use super::date_jump::Went;
use super::{Carrier, ServerWorld};

/// What holds a rate at the pace of play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarpHolder {
    /// A ship that is free and carried by nothing.
    Ship(GridId),
    /// An entity, a player, out in a level and carried by nothing.
    Entity(EntityId),
}

impl ServerWorld {
    /// Asks for a rate of time: ticks of the elapsed time and the sky date to a tick of play. It takes hold at the start of the next tick, and is held at 1 while something
    /// holds it ([`ServerWorld::warp_held_by`]). Nothing stops the planets and the ships on rails at a rate of 0.
    pub fn set_time_rate(&mut self, rate: u64) {
        self.requested_rate = rate;
    }

    /// Says that nothing holds a rate back, whatever is free in the world: for a test of what the rate does with players out in a level, and for a game whose own rules
    /// say who may hold it.
    pub fn set_ignoring_what_holds_the_rate(&mut self, ignoring: bool) {
        self.holds_ignored = ignoring;
    }

    /// The most a rate may be: what the server allows (see [`crate::ServerConfig::max_time_rate`]).
    pub fn max_time_rate(&self) -> u64 {
        self.max_time_rate
    }

    /// Says the most a rate may be.
    pub fn set_max_time_rate(&mut self, most: u64) {
        self.max_time_rate = most;
    }

    /// How many ticks make a second of the world, as the server runs it (nothing is known of it before the first tick, and 20 is said).
    pub fn ticks_per_second(&self) -> u32 {
        if self.rail_ticks_per_second == 0 {
            20
        } else {
            self.rail_ticks_per_second
        }
    }

    /// Says a line to everyone, as the server: it is in the chat of this tick.
    pub fn say_to_everyone(&mut self, text: &str) {
        self.chat.push(super::ChatLine {
            only_for: None,
            speaker: None,
            text: text.to_owned(),
        });
    }

    /// The rate that was asked for.
    pub fn time_rate(&self) -> u64 {
        self.requested_rate
    }

    /// The rate of the tick that is going on: the one asked for, or 1 while something holds it.
    pub fn time_rate_in_force(&self) -> u64 {
        self.rate_in_force
    }

    /// What holds the rate at 1 in this tick, if something does.
    pub fn warp_held_by(&self) -> Option<WarpHolder> {
        self.warp_holder
    }

    /// Begins a tick: the times of the world go on, by the rate if nothing holds it back. (Called by the server at the start of each tick, before the rails are put.)
    pub fn begin_tick(&mut self) {
        self.warp_holder = if self.requested_rate == 1 || self.holds_ignored {
            None
        } else {
            self.find_what_holds_the_warp()
        };
        self.rate_in_force = if self.warp_holder.is_some() {
            1
        } else {
            self.requested_rate
        };
        self.data.advance_at_rate(self.rate_in_force);
        self.turned_this_tick.clear();
        // (A rate other than 1 moves what is carried in every tick, as a jump of the date does: whoever measures how a ship goes from one tick to the next does not measure across it.)
        if self.rate_in_force != 1 {
            self.date_jumps += 1;
        }
    }

    /// The first thing in a level with a planet on a rail that is free and that nothing carries: the ships in the order of their numbers, then the entities.
    fn find_what_holds_the_warp(&self) -> Option<WarpHolder> {
        let grids = self.data.grids();
        let levels: std::collections::BTreeSet<_> = grids
            .iter()
            .filter(|(_, ship)| ship.terrain.is_some() && ship.rail.is_some())
            .map(|(_, ship)| ship.level)
            .collect();
        if levels.is_empty() {
            return None;
        }
        for (id, ship) in grids.iter() {
            if ship.terrain.is_none()
                && !ship.held
                && !ship.frozen
                && ship.rail.is_none()
                && levels.contains(&ship.level)
                && !self.carried_ships.contains_key(&id)
                && self.rail_group_of(id).is_none()
            {
                return Some(WarpHolder::Ship(id));
            }
        }
        self.data.entities().iter().find_map(|entity| {
            let level = entity.pose.grid.root_level()?;
            (levels.contains(&level) && !self.carried_by.contains_key(&entity.id))
                .then_some(WarpHolder::Entity(entity.id))
        })
    }

    /// How a planet that was put in this tick has turned beyond the one tick of the pace of play that the physics turns what rests on it by: the turn of its spin from the
    /// sky date `rate - 1` ticks ago to the sky date now, nothing at the pace of play, and **nothing the second time it is asked in a tick** (the rails are put more than
    /// once in a tick, and what is carried must not be turned twice).
    pub(super) fn the_turn_beyond_the_pace_of_play(&mut self, planet: GridId) -> Orientation {
        let extra = i64::try_from(self.rate_in_force)
            .unwrap_or(i64::MAX)
            .saturating_sub(1);
        if extra == 0 || !self.turned_this_tick.insert(planet) {
            return Orientation::IDENTITY;
        }
        let Some(rail) = self
            .data
            .grids()
            .get(planet)
            .and_then(|planet| planet.rail.as_ref())
        else {
            return Orientation::IDENTITY;
        };
        let now = self.data.sky_date();
        let facing = |sky: i64| {
            rail.state(
                RailTime::of_date(sky, self.rail_ticks_per_second),
                [0.0; 3],
                [0.0; 3],
            )
            .orientation
        };
        match (facing(now), facing(now.saturating_sub(extra))) {
            (Some(after), Some(before)) if after != before => after.compose(before.inverse()),
            _ => Orientation::IDENTITY,
        }
    }

    /// How a planet of `carriage` went in this call, with the turn beyond the pace of play.
    pub(super) fn went_with(&mut self, carrier: &Carrier) -> Option<Went> {
        let turn = self.the_turn_beyond_the_pace_of_play(carrier.id);
        let planet = self.data.grids().get(carrier.id)?;
        Some(Went {
            from: carrier.position,
            to: planet.pose.position,
            turn,
            speed_before: carrier.velocity,
            speed_after: planet.linear_velocity,
        })
    }
}
