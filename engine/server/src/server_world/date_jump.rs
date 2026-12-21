//! **A jump of the date** (`docs/specs/time-warp-spec.md`, the turning carry). The planets go to where the new date has them and turn as far as it says, and **what a planet
//! carries goes with its ground, turned with it**: a jump moves and turns everything in the planet's sphere as one rigid thing, at once, and nothing else. So what was on or
//! near a planet is, against the ground, where it was, facing as it did and going as fast. Ticks are not touched by it: in a tick a planet carries by its displacement alone,
//! and its turn at the pace of play is felt by what meets its ground (as it always was).

use std::collections::BTreeMap;

use protocol::EntityId;
use voxel_space::{BrickCoordinate, Displacement, GridId, GridPose, Orientation, WorldPosition};

use super::{Carriage, ServerWorld, pick_carrier, rail_times};

/// How a jump of the date moved an entity that a planet carries, for whoever keeps a state of its own for it (see [`ServerWorld::take_date_jump`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DateJump {
    /// How far the entity was moved.
    pub displacement: Displacement,
    /// The turn it was given, in the world's axes: what it faces and every direction it keeps (a speed against the planet) are turned by it.
    pub turn: Orientation,
}

/// `vector` turned by `turn`.
fn turned(turn: Orientation, vector: [f64; 3]) -> [f64; 3] {
    GridPose::new(origin(), turn).direction_to_world(vector)
}

fn origin() -> WorldPosition {
    WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3])
}

/// How a planet went: from where to where, turned how, and how fast it went before and after.
pub(super) struct Went {
    pub(super) from: WorldPosition,
    pub(super) to: WorldPosition,
    /// Nothing at all for a planet that faces as it did, so that a planet with no spin moves what it carries by its displacement exactly.
    pub(super) turn: Orientation,
    pub(super) speed_before: [f64; 3],
    pub(super) speed_after: [f64; 3],
}

impl Went {
    /// Where a place that the planet carries is after it: the same place from the planet's middle, turned.
    pub(super) fn place(&self, place: WorldPosition) -> Option<WorldPosition> {
        if self.turn == Orientation::IDENTITY {
            return place.displaced(self.from.displacement_to(self.to));
        }
        let arm = self.from.displacement_to(place).in_voxels();
        self.to.translated_by_voxels(turned(self.turn, arm))
    }
}

impl ServerWorld {
    /// Sets the date of the world, forward or back (see [`world_storage::WorldTimes`]): the planets and the sun go by it, and the elapsed time goes on by as much when it
    /// goes forward, so that ships on rails go on round. The play time, which everything that happens to a player goes by, is not touched. Whatever a planet carries goes
    /// with its ground (see the head of this module), and whoever keeps a state for an entity is told by [`ServerWorld::take_date_jump`].
    pub fn set_date(&mut self, date: i64) {
        // (Before the first tick no rail has been put at a pace of ticks, and there is nothing to move from.)
        if date == self.data.sky_date() || self.rail_ticks_per_second == 0 {
            self.data.set_date(date);
            return;
        }
        self.data.set_date(date);
        let at = self.rails_are_at();
        // (Before anything is carried: a ship whose rail ends on the way to the new date is carried with its planet from there.)
        self.hand_over_what_has_left_its_sphere(rail_times(at, self.rail_ticks_per_second).ships);
        let busy = self.levels_with_something_in_them();
        let mut carriers = self.carriers();
        carriers.retain(|carrier| busy.contains(&carrier.level));
        let turns: BTreeMap<GridId, Orientation> = carriers
            .iter()
            .filter_map(|carrier| {
                let planet = self.data.grids().get(carrier.id)?;
                Some((carrier.id, planet.pose.orientation))
            })
            .collect();
        let carriage = self.what_is_carried(carriers);
        self.put_the_rails_of(&busy, at);
        self.jump_with_the_planets(&carriage, &turns);
        // (In the middle of a tick, what the planets that wait for the bodies' step carry goes with them from where the jump has put them.)
        if let Some(pending) = &mut self.pending_carriage {
            for carrier in &mut pending.carriers {
                if let Some(planet) = self.data.grids().get(carrier.id) {
                    carrier.position = planet.pose.position;
                    carrier.velocity = planet.linear_velocity;
                }
            }
        }
        self.date_jumps += 1;
    }

    /// How many times the date has jumped. Whoever measures how something changes from one tick to the next, as how fast a ship speeds up, does not measure across a jump.
    pub fn date_jumps(&self) -> u64 {
        self.date_jumps
    }

    /// How the jumps of the date moved an entity since this was last asked, if they did; told once. Whoever keeps a state of its own for an entity, as the body of a
    /// player is, moves and turns that state by it. (A pose put on the entity after a jump, [`ServerWorld::set_entity_pose`], makes it forgotten.)
    pub fn take_date_jump(&mut self, entity: EntityId) -> Option<DateJump> {
        self.jumped.remove(&entity)
    }

    /// Moves and turns what each planet of `carriage` carried, from where the planet was (and how it faced, `turns`) to where it is.
    fn jump_with_the_planets(
        &mut self,
        carriage: &Carriage,
        turns: &BTreeMap<GridId, Orientation>,
    ) {
        let went: BTreeMap<GridId, Went> = carriage
            .carriers
            .iter()
            .filter_map(|carrier| {
                let planet = self.data.grids().get(carrier.id)?;
                let faced = *turns.get(&carrier.id)?;
                let faces = planet.pose.orientation;
                let turn = if faces == faced {
                    Orientation::IDENTITY
                } else {
                    faces.compose(faced.inverse())
                };
                Some((
                    carrier.id,
                    Went {
                        from: carrier.position,
                        to: planet.pose.position,
                        turn,
                        speed_before: carrier.velocity,
                        speed_after: planet.linear_velocity,
                    },
                ))
            })
            .collect();
        let entities: Vec<(EntityId, GridId)> = self
            .data
            .entities()
            .iter()
            .filter_map(|entity| {
                let level = entity.pose.grid.root_level()?;
                let planet = pick_carrier(
                    &carriage.carriers,
                    level,
                    entity.pose.position,
                    self.carried_by.get(&entity.id).copied(),
                )?;
                Some((entity.id, planet))
            })
            .collect();
        self.jumped
            .retain(|entity, _| self.data.entities().get(*entity).is_some());
        for (entity, planet) in entities {
            let Some(went) = went.get(&planet) else {
                continue;
            };
            self.turn_entity_with(entity, went, true);
        }
        for &(ship, planet) in &carriage.ships {
            let Some(went) = went.get(&planet) else {
                continue;
            };
            self.turn_ship_with(ship, went);
        }
    }

    /// Moves and turns an entity with a planet, as the planet went, and tells whoever keeps a state for it ([`ServerWorld::take_date_jump`]). Returns how far it moved it.
    pub(super) fn turn_entity_with(
        &mut self,
        entity: EntityId,
        went: &Went,
        tell_how_far: bool,
    ) -> Option<Displacement> {
        let mut pose = self.data.entities().get(entity).map(|entity| entity.pose)?;
        let position = went.place(pose.position)?;
        let displacement = pose.position.displacement_to(position);
        pose.position = position;
        pose.orientation = went.turn.compose(pose.orientation);
        self.data.entities_mut().set_pose(entity, pose).ok()?;
        // (A planet that carries every tick tells how far in `carried_by_rails`: the jump is told of the turn alone.)
        let told = if tell_how_far {
            displacement
        } else {
            Displacement::NONE
        };
        self.note_jump(entity, told, went.turn);
        Some(displacement)
    }

    /// Records what moved an entity for whoever keeps a state of its own for it: two moves that nobody has asked about between them are told as one.
    pub(super) fn note_jump(
        &mut self,
        entity: EntityId,
        displacement: Displacement,
        turn: Orientation,
    ) {
        let jump = match self.jumped.get(&entity) {
            Some(before) => DateJump {
                displacement: before.displacement.plus(displacement),
                turn: turn.compose(before.turn),
            },
            None => DateJump { displacement, turn },
        };
        self.jumped.insert(entity, jump);
    }

    /// Moves and turns a ship with a planet, as the planet went: its place and its facing, its speed against the planet (turned) and the planet's own, and its spin.
    pub(super) fn turn_ship_with(&mut self, ship: GridId, went: &Went) {
        let Some(grid) = self.data.grids_mut().get_mut(ship) else {
            return;
        };
        let Some(position) = went.place(grid.pose.position) else {
            return;
        };
        grid.pose.position = position;
        grid.pose.orientation = went.turn.compose(grid.pose.orientation);
        // (Its speed is the world's: what it goes at against the planet, turned, and the planet's.)
        let against = turned(
            went.turn,
            [0, 1, 2].map(|axis| grid.linear_velocity[axis] - went.speed_before[axis]),
        );
        grid.linear_velocity = [0, 1, 2].map(|axis| went.speed_after[axis] + against[axis]);
        grid.angular_velocity = turned(went.turn, grid.angular_velocity);
    }
}
