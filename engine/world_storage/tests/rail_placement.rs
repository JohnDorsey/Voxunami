//! `place_on_a_rail` and `origin_for_centre_of_mass`: the arithmetic of placing a body from its rail, which the server's world and a client that was told a rail both call
//! (`docs/specs/rail-messages-spec.md`, section 7). The world's own putting of ships on their rails is held by `rail_on_a_client.rs` and the server's tests; these say what each
//! part of the function does, so that a part dropped is seen here.

use voxel_space::{GridId, GridPose, Orientation, WorldPosition};
use world_storage::rail::{
    Centre, Orbit, ParentState, Rail, RailMemo, RailTime, Spin, origin_for_centre_of_mass,
    place_on_a_rail,
};

const TICKS_A_SECOND: u32 = 20;

fn grid(number: u64) -> GridId {
    GridId::new(number)
}

fn circle(around: Centre, radius: f64, period: f64) -> Rail {
    Rail {
        spin: None,
        orbit: Some(Orbit::new(around, [0.0, 1.0, 0.0], radius, period, 0.0).unwrap()),
    }
}

#[test]
fn a_body_that_goes_round_a_point_is_put_at_the_point_and_its_offset_and_goes_at_its_own_speed() {
    let rail = circle(Centre::Point([1000.0, 0.0, -50.0]), 2.0e6, 40_000.0);
    let time = RailTime::of_tick(7, TICKS_A_SECOND);
    let state = rail.state(time, [1000.0, 0.0, -50.0], [0.0; 3]);
    let placed = place_on_a_rail(grid(1), &rail, time, &mut RailMemo::default(), None).unwrap();
    assert_eq!(
        placed.middle,
        Some(WorldPosition::from_voxels(state.position.unwrap()))
    );
    assert_eq!(placed.linear_velocity, state.velocity);
    assert!(placed.linear_velocity != [0.0; 3]);
    assert_eq!(placed.orientation, None);
}

#[test]
fn a_body_that_goes_round_another_is_put_at_the_others_place_and_goes_at_its_speed_added() {
    let rail = circle(Centre::Grid(grid(1)), 3.84e8, 2.36e6);
    let time = RailTime::of_tick(100, TICKS_A_SECOND);
    let parent = ParentState {
        position: WorldPosition::from_voxels([9.0e9, 0.0, 4.0e9]),
        velocity: [10.0, 0.0, -3.0],
    };
    assert_eq!(rail.goes_round(), Some(grid(1)));
    let alone = place_on_a_rail(
        grid(2),
        &rail,
        time,
        &mut RailMemo::default(),
        Some(ParentState {
            position: WorldPosition::from_voxels([0.0; 3]),
            velocity: [0.0; 3],
        }),
    )
    .unwrap();
    let moved =
        place_on_a_rail(grid(2), &rail, time, &mut RailMemo::default(), Some(parent)).unwrap();
    // The offset is the same wherever the parent is, and the place is the parent's with it added, exact in bricks.
    let offset = alone.middle.unwrap().displacement_to(moved.middle.unwrap());
    let parent_offset = WorldPosition::from_voxels([0.0; 3]).displacement_to(parent.position);
    assert_eq!(offset, parent_offset);
    for axis in 0..3 {
        assert_eq!(
            moved.linear_velocity[axis],
            alone.linear_velocity[axis] + parent.velocity[axis]
        );
    }
}

#[test]
fn a_body_that_only_turns_has_no_place_and_a_turn() {
    let rail = Rail {
        spin: Some(Spin::new([0.0, 1.0, 0.0], 3600.0, 0.5).unwrap()),
        orbit: None,
    };
    let time = RailTime::of_tick(33, TICKS_A_SECOND);
    let placed = place_on_a_rail(grid(1), &rail, time, &mut RailMemo::default(), None).unwrap();
    assert_eq!(placed.middle, None);
    let state = rail.state(time, [0.0; 3], [0.0; 3]);
    assert_eq!(placed.orientation, state.orientation);
    assert_eq!(placed.angular_velocity, state.angular_velocity);
    assert!(placed.orientation.is_some());
    assert_eq!(rail.goes_round(), None);
}

#[test]
fn a_place_past_the_end_of_the_coordinates_is_none() {
    // A position holds 2^120 voxels (1.3e36) each way: a circle of 1e36 round a point 1e36 out goes past it on one side, and not on the other.
    let rail = circle(Centre::Point([1.0e36, 0.0, 0.0]), 1.0e36, 1.0e6);
    let placed = (0..200)
        .map(|tick| {
            place_on_a_rail(
                grid(1),
                &rail,
                RailTime::of_tick(tick * 100_000, TICKS_A_SECOND),
                &mut RailMemo::default(),
                None,
            )
        })
        .collect::<Vec<_>>();
    assert!(
        placed.iter().any(Option::is_none),
        "a place past the end is none"
    );
    assert!(
        placed.iter().any(Option::is_some),
        "a place inside it is held"
    );
}

#[test]
fn the_memory_does_not_change_an_answer() {
    let rail = circle(Centre::Point([0.0; 3]), 1.0e9, 1.0e6);
    let time = RailTime::of_tick(5, TICKS_A_SECOND);
    let mut memory = RailMemo::default();
    let first = place_on_a_rail(grid(1), &rail, time, &mut memory, None);
    let again = place_on_a_rail(grid(1), &rail, time, &mut memory, None);
    let fresh = place_on_a_rail(grid(1), &rail, time, &mut RailMemo::default(), None);
    assert!(first.is_some());
    assert_eq!(first, again);
    assert_eq!(first, fresh);
}

#[test]
fn the_origin_is_the_middle_less_the_centre_of_mass_turned_as_the_body_is() {
    let middle = WorldPosition::from_voxels([100.0, 0.0, 0.0]);
    // Nothing aside: the origin is the middle.
    assert_eq!(
        origin_for_centre_of_mass(middle, Orientation::IDENTITY, [0.0; 3]),
        Some(middle)
    );
    let aside = [2.0, 0.0, 0.0];
    let turned = Orientation::from_yaw_pitch(std::f64::consts::FRAC_PI_2, 0.0);
    let straight = origin_for_centre_of_mass(middle, Orientation::IDENTITY, aside).unwrap();
    let rotated = origin_for_centre_of_mass(middle, turned, aside).unwrap();
    assert_eq!(
        straight,
        WorldPosition::from_voxels([98.0, 0.0, 0.0]),
        "not turned: 2 voxels back along x"
    );
    assert!(
        rotated != straight,
        "turned a quarter: it is back along another axis"
    );
    let expected = middle
        .translated_by_voxels(
            GridPose::new(middle, turned)
                .direction_to_world(aside)
                .map(|part| -part),
        )
        .unwrap();
    assert_eq!(rotated, expected);
}
