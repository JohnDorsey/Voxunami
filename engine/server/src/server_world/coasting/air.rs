//! **The air of a planet, and coming down into it** (`docs/specs/time-warp-spec.md`, phase 3). In the air a ship is on no rail; above it one may be, however low, and a
//! rail whose path drops into the air is a rail **until the instant it does**, found in closed form as the leaving of a sphere of influence is, so that it does not depend on
//! the rate of the ticks. From then the ship is the bodies', in the planet's frame.

use std::cmp::Ordering;

use voxel_space::{BrickCoordinate, GridId, GridPose, Orientation, WorldPosition};
use world_storage::MovingGrid;
use world_storage::rail::{Centre, Orbit, Rail, RailTime};

use super::{NEAR_MARGIN, ServerWorld, terrain_reach};

/// How far from the middle of a planet its air reaches, in voxels: as far as the planet says ([`world_storage::GridTerrain::atmosphere_radius`]), and no nearer than
/// the reach of its ground with a margin, which stands in the air's place for a planet with none. Nothing for what has no ground at all.
pub(crate) fn top_of_the_air(planet: &MovingGrid) -> f64 {
    planet.terrain.map_or(0.0, |terrain| {
        (terrain_reach(terrain.extent) + NEAR_MARGIN).max(terrain.atmosphere_radius)
    })
}

/// `vector` turned by `turn`.
fn turned(turn: Orientation, vector: [f64; 3]) -> [f64; 3] {
    let origin = WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]);
    GridPose::new(origin, turn).direction_to_world(vector)
}

/// Where a body on an orbit is from what it goes round at a time, and how fast it goes against it.
pub(super) fn state_of_an_orbit(orbit: &Orbit, time: RailTime) -> Option<([f64; 3], [f64; 3])> {
    let rail = Rail {
        spin: None,
        orbit: Some(orbit.clone()),
    };
    let state = rail.state(time, [0.0; 3], [0.0; 3]);
    Some((state.position?, state.velocity))
}

impl ServerWorld {
    /// Takes a ship, or a group, off its rail because it came down into the air of the planet it goes round at `instant`.
    ///
    /// Where the last placing of the rails left it is within a tick of where it came in, and it goes on from there as the bodies have it. Where it is farther behind (the
    /// date jumped, or time goes by many ticks at once), it is put where it came in, and turned with the planet's ground from that instant to where the planet is now.
    pub(super) fn come_down(&mut self, grid: GridId, orbit: &Orbit, instant: RailTime) {
        let Some(ship) = self.data.grids().get(grid) else {
            return;
        };
        let ticks_per_second = self.rail_ticks_per_second;
        let left_behind = self
            .rail_stamps
            .get(&ship.level)
            .is_none_or(|&(elapsed, _)| {
                instant.compare(RailTime::of_tick(elapsed + 1, ticks_per_second))
                    == Ordering::Greater
            });
        let members = self.data.grids().group_of(grid);
        self.quiet_since.remove(&grid);
        let _ = self.set_grid_rail(grid, None);
        if left_behind {
            self.put_where_it_came_down(grid, &members, orbit, instant);
        }
    }

    fn put_where_it_came_down(
        &mut self,
        grid: GridId,
        members: &[GridId],
        orbit: &Orbit,
        instant: RailTime,
    ) {
        let Centre::Grid(parent) = orbit.around else {
            return;
        };
        let Some(planet) = self.data.grids().get(parent) else {
            return;
        };
        let Some((arm, against)) = state_of_an_orbit(orbit, instant) else {
            return;
        };
        // How the planet has turned since that instant, by its own time (the sky date is as far from the elapsed time now as it was then).
        let sky_ahead = i128::from(self.data.sky_date()) - i128::from(self.data.elapsed_time());
        let planets_time = instant.moved_by_ticks(
            sky_ahead.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
            self.rail_ticks_per_second,
        );
        let turn = planet
            .rail
            .as_ref()
            .and_then(|rail| rail.state(planets_time, [0.0; 3], [0.0; 3]).orientation)
            .filter(|then| *then != planet.pose.orientation)
            .map_or(Orientation::IDENTITY, |then| {
                planet.pose.orientation.compose(then.inverse())
            });
        let (planet_place, planet_speed) = (planet.pose.position, planet.linear_velocity);
        // The middle of what comes down, a ship's centre of mass or a group's, and how fast it went as the rail left it.
        let centre = if members.len() > 1 {
            self.data
                .grids()
                .group_centre(members)
                .map(|centre| (centre.position, centre.velocity))
        } else {
            self.data
                .grids()
                .get(grid)
                .and_then(|ship| Some((self.middle_of(ship)?, ship.linear_velocity)))
        };
        let Some((middle, speed)) = centre else {
            return;
        };
        let Some(there) = planet_place.translated_by_voxels(turned(turn, arm)) else {
            return;
        };
        let against = turned(turn, against);
        let going = [0, 1, 2].map(|axis| planet_speed[axis] + against[axis]);
        for &member in members {
            let Some(ship) = self.data.grids_mut().get_mut(member) else {
                continue;
            };
            let from_the_middle = middle.displacement_to(ship.pose.position).in_voxels();
            let Some(position) = there.translated_by_voxels(turned(turn, from_the_middle)) else {
                continue;
            };
            ship.pose.position = position;
            ship.pose.orientation = turn.compose(ship.pose.orientation);
            let among = turned(
                turn,
                [0, 1, 2].map(|axis| ship.linear_velocity[axis] - speed[axis]),
            );
            ship.linear_velocity = [0, 1, 2].map(|axis| going[axis] + among[axis]);
            ship.angular_velocity = turned(turn, ship.angular_velocity);
        }
    }
}
