//! A weight that is not the mass (`docs/lift-off-and-antigravity-options.md`): what the body world and the walkers do when a body is pulled by a force that is not its mass times the pull.
//!
//! Nothing in the game does this yet. The plugin that pulls ships applies a force of the pull times the ship's mass (`grid_bodies`, `apply_gravity`), so a ship falls as everything does. These tests
//! pin what the engine would do if the force were the pull times some other number (the ratio of a gravitational mass to the inertial one), which is what a block that weighs less than it
//! is heavy would be, so that the research that says it is cheap rests on a test and not on a reading of the code.

mod common;
mod surface_bodies;

use common::{FORWARD, STILL, Scene, eye, position, spawn};
use physics::{
    BodyKind, BodySettings, BodyWorld, BrickHint, Collision, CollisionSource, MassMoments,
};
use surface_bodies::{GRAVITY, Hull, SHIP, add, resting};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

/// A cube two voxels across (8,000 kilograms) in a world that pulls nothing by itself, so that the pull is whatever force the test applies.
fn weightless_world() -> BodyWorld {
    BodyWorld::new(
        BrickCoordinate::ORIGIN,
        BodySettings {
            gravity: [0.0; 3],
            ..BodySettings::default()
        },
    )
}

fn cube() -> Hull {
    Hull::default().with([0, 0, 0], [2, 2, 2], physics::Surface::ORDINARY)
}

/// A roof whose underside is at height 32 (voxels from there up are solid).
struct Roof;

impl CollisionSource for Roof {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() >= 32 {
            Collision::Full
        } else {
            Collision::Empty
        }
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        if brick.y() >= 1 {
            BrickHint::Solid
        } else {
            BrickHint::Empty
        }
    }
}

fn put_up_roof(world: &mut BodyWorld) {
    for x in -1..3 {
        for z in -1..2 {
            for y in 0..3 {
                world.set_terrain_brick(BrickCoordinate::new(x, y, z), &mut Roof);
            }
        }
    }
}

/// The speed upward and the height of the cube's lowest point after a second of ticks, with a force of `ratio` times its weight pulling it down (the weight of a cube that falls as everything does is
/// the mass times the pull).
fn after_a_second_of_a_pull_of(ratio: f64) -> (f64, f64) {
    let hull = cube();
    let mut world = weightless_world();
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([0.0, 100.0, 0.0], [0.0; 3]),
    );
    for _ in 0..20 {
        world
            .apply_force(SHIP, [0.0, -GRAVITY * hull.kilograms() * ratio, 0.0], None)
            .unwrap();
        world.step();
    }
    let state = world.state(SHIP).unwrap();
    (state.linear_velocity[1], state.position.in_voxels()[1])
}

#[test]
fn a_body_pulled_by_a_share_of_its_weight_speeds_up_by_that_share_of_the_pull_whatever_it_weighs() {
    // The speed after a second is the pull times the share, exactly: 20 ticks of a twentieth.
    for (ratio, speed) in [(1.0, -5.0), (0.5, -2.5), (2.0, -10.0), (0.1, -0.5)] {
        let (found, _) = after_a_second_of_a_pull_of(ratio);
        assert!(
            (found - speed).abs() < 1e-9,
            "a share of {ratio}: {found} for {speed}"
        );
    }
    // And a body that has none of its weight is not moved at all.
    assert_eq!(after_a_second_of_a_pull_of(0.0), (0.0, 100.0));
}

#[test]
fn a_body_pulled_by_less_than_nothing_rises_and_comes_to_rest_against_a_roof_like_anything_that_rests()
 {
    let (rising, height) = after_a_second_of_a_pull_of(-1.0);
    assert!((rising - 5.0).abs() < 1e-9, "{rising}");
    assert!(height > 100.0);
    // Pulled up at the pull of 5, with a roof over it: it stops against the roof (its top, 2 voxels up, at 32) and stays, with no speed and no sinking.
    let hull = cube();
    let mut world = weightless_world();
    put_up_roof(&mut world);
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([4.0, 3.0, 8.0], [0.0; 3]),
    );
    for _ in 0..300 {
        world
            .apply_force(SHIP, [0.0, GRAVITY * hull.kilograms(), 0.0], None)
            .unwrap();
        world.step();
    }
    let state = world.state(SHIP).unwrap();
    assert!(
        (state.position.in_voxels()[1] - 30.0).abs() < 0.01,
        "{:?}",
        state.position.in_voxels()
    );
    assert!(state.linear_velocity[1].abs() < 0.01);
}

#[test]
fn the_mass_a_body_has_is_what_a_push_works_against_and_a_negative_mass_is_not_a_body() {
    // A push of 10 kilonewtons on 8,000 kilograms for a second: 1.25 voxels a second.
    let hull = cube();
    let mut world = weightless_world();
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([0.0, 100.0, 0.0], [0.0; 3]),
    );
    for _ in 0..20 {
        world.apply_force(SHIP, [10_000.0, 0.0, 0.0], None).unwrap();
        world.step();
    }
    assert!((world.state(SHIP).unwrap().linear_velocity[0] - 1.25).abs() < 1e-9);
    // What the solver cannot be given, and why the mass of a body is never taken below nothing: the moments of a ship of masses that sum to nothing or less have no properties, so that a
    // ship is never weighed negative (found 2026-12-11: a body of a negative inertial mass obeys a push the wrong way round, falls through the floor, and two of equal and opposite masses that touch
    // reach 65 kilometres a second in two seconds).
    let against = MassMoments::sum([
        MassMoments::of_voxel([0, 0, 0], 1000.0),
        MassMoments::of_voxel([1, 0, 0], -1000.0),
    ]);
    assert!(against.properties().is_none());
    assert!(
        MassMoments::of_voxel([0, 0, 0], -1.0)
            .properties()
            .is_none()
    );
}

#[test]
fn a_walker_pulled_upward_falls_to_a_roof_stands_on_it_head_down_and_walks_along_it() {
    // A roof from height 20 up and a character that starts at 10: a pull of 5 upward (a negative weight) is a pull like any other to a walker, whose up turns against it.
    let mut scene = Scene::of(|voxel| voxel.y() >= 20);
    let mut body = spawn(16.5, 10.0, 16.5);
    body.reframe(position(16.5, 10.0, 16.5), [0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    for _ in 0..300 {
        body.update_terrain(&mut scene);
        body.step_with_gravity(STILL, [0.0, 5.0, 0.0]);
    }
    assert!(body.is_grounded());
    assert_eq!(body.velocity(), [0.0; 3]);
    let up = body.up();
    assert!(
        up[0].abs() < 1e-12 && (up[1] + 1.0).abs() < 1e-12 && up[2].abs() < 1e-12,
        "{up:?}"
    );
    // Its eyes are 1.63 below the roof's underside, as they are 1.62 above a floor and a skin of room.
    let standing = eye(&body);
    assert!((standing[1] - (20.0 - 1.63)).abs() < 0.01, "{standing:?}");
    for _ in 0..60 {
        body.update_terrain(&mut scene);
        body.step_with_gravity(FORWARD, [0.0, 5.0, 0.0]);
    }
    let walked = eye(&body);
    assert!(
        (walked[2] - standing[2]).abs() > 3.0,
        "{standing:?} then {walked:?}"
    );
    assert!(
        (walked[1] - standing[1]).abs() < 0.01,
        "{standing:?} then {walked:?}"
    );
}
