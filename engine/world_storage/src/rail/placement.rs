//! Where a rail puts a body: the arithmetic of placing, apart from the world it is done in, so that the server's world and a client that was told a rail work a place out by the
//! same function (`docs/specs/rail-messages-spec.md`, section 7). What a ship is in the server (its group, its file, its frozen flag) is not here: the caller knows it, and says what
//! the rail goes round.

use voxel_space::{GridId, GridPose, Orientation, WorldPosition};

use super::{Centre, Rail, RailMemo, RailTime};

/// What a body that goes round another is put by: where that is and how fast it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParentState {
    pub position: WorldPosition,
    pub velocity: [f64; 3],
}

/// What a rail says of a body at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailPlacement {
    /// Where the rail puts the body's **centre of mass**; `None` for a rail with no orbit (a body that only turns stays where it is).
    pub middle: Option<WorldPosition>,
    /// How the body is turned; `None` for a rail with no spin.
    pub orientation: Option<Orientation>,
    pub linear_velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
}

impl Rail {
    /// The body this rail's orbit goes round, if it goes round one (and not a point of the level): the caller has to hold its place to place this body.
    pub fn goes_round(&self) -> Option<GridId> {
        match self.orbit.as_ref()?.around {
            Centre::Grid(parent) => Some(parent),
            Centre::Point(_) => None,
        }
    }
}

/// Where `rail` puts the body `grid` at `time`: `parent` is where what it goes round is and how fast it goes (it must be there if [`Rail::goes_round`] says the rail goes round a
/// body, and is not looked at otherwise). `None` if the world cannot hold the place (an orbit past the end of the coordinates). A place is added to the centre's **in bricks**, exact,
/// and not as plain numbers (see [`crate::rail::ExactOffset`]). `memory` is what [`RailMemo`] keeps; it never changes the answer.
pub fn place_on_a_rail(
    grid: GridId,
    rail: &Rail,
    time: RailTime,
    memory: &mut RailMemo,
    parent: Option<ParentState>,
) -> Option<RailPlacement> {
    let (centre_velocity, centre) = match rail.orbit.as_ref().map(|orbit| orbit.around) {
        Some(Centre::Point(point)) => ([0.0; 3], Some(WorldPosition::try_from_voxels(point))),
        Some(Centre::Grid(_)) => {
            let parent = parent.expect("a body that goes round another is given where it is");
            (parent.velocity, Some(Some(parent.position)))
        }
        None => ([0.0; 3], None),
    };
    let state = memory.state(grid, rail, time, [0.0; 3], centre_velocity);
    let middle = match (centre, state.offset) {
        (Some(centre), Some(offset)) => {
            Some(centre?.translated_by_bricks(offset.bricks, offset.rest)?)
        }
        _ => None,
    };
    Some(RailPlacement {
        middle,
        orientation: state.orientation,
        linear_velocity: state.velocity,
        angular_velocity: state.angular_velocity,
    })
}

/// Where the origin of a body's coordinates is when its centre of mass is at `middle` and it is turned as `orientation` says: the centre of mass turned as the body is, taken from
/// `middle`. (A planet's centre of mass is its origin.) `None` if the place cannot be held.
pub fn origin_for_centre_of_mass(
    middle: WorldPosition,
    orientation: Orientation,
    centre_of_mass: [f64; 3],
) -> Option<WorldPosition> {
    if centre_of_mass == [0.0; 3] {
        return Some(middle);
    }
    let aside = GridPose::new(middle, orientation)
        .direction_to_world(centre_of_mass)
        .map(|part| -part);
    middle.translated_by_voxels(aside)
}
