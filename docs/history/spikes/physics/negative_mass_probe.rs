// A throwaway probe from 2026-12-11 (docs/lift-off-and-antigravity-options.md): what the body world does with an inertial mass that is not the gravitational one, and with negative ones.
// Not compiled with the workspace. To run it, copy it to engine/physics/tests/ and use: cargo test -p physics --test negative_mass_probe -- --nocapture --test-threads=1
// (Its helpers, `common` and `surface_bodies`, are the ones in that folder. The facts that the document rests on and that are safe to keep are pinned in engine/physics/tests/weight_apart_from_mass.rs.)

//! A throwaway probe (not to be committed as a test): what the body world does with an inertial mass that is not the gravitational one, and with negative ones.
//! Run: `cargo test -p physics --test negative_mass_probe -- --nocapture --test-threads=1`.

mod surface_bodies;

use physics::{BodyId, BodyKind, BodyMass, BodySettings, BodyWorld};
use surface_bodies::{GRAVITY, Hull, SHIP, add, make_ground, plain, resting, run};
use voxel_space::BrickCoordinate;

fn cube() -> Hull {
    Hull::default().with([0, 0, 0], [2, 2, 2], physics::Surface::ORDINARY)
}

fn free_settings() -> BodySettings {
    BodySettings {
        gravity: [0.0; 3],
        ..BodySettings::default()
    }
}

fn report(world: &BodyWorld, id: BodyId) -> String {
    let state = world.state(id).unwrap();
    format!(
        "position {:?} velocity {:?}",
        state.position.in_voxels().map(|v| (v * 1000.0).round() / 1000.0),
        state.linear_velocity.map(|v| (v * 1000.0).round() / 1000.0)
    )
}

/// The gravity the plugin applies, with the two masses apart: a force of the pull times `gravitational`, on a body whose inertia is the hull's.
#[test]
fn a_force_of_the_pull_times_a_gravitational_mass_that_is_not_the_inertial_one() {
    let hull = cube();
    let inertial = hull.kilograms();
    println!("inertial mass {inertial}");
    for ratio in [1.0, 0.5, 0.0, -1.0, 2.0] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, free_settings());
        add(&mut world, SHIP, &hull, BodyKind::Dynamic, resting([0.0, 100.0, 0.0], [0.0; 3]));
        for _ in 0..20 {
            world
                .apply_force(SHIP, [0.0, -GRAVITY * inertial * ratio, 0.0], None)
                .unwrap();
            world.step();
        }
        println!("m_g/m_i = {ratio:>4}: after 1 s {}", report(&world, SHIP));
    }
}

/// A body with a negative inertial mass, handed to Rapier as it is.
#[test]
fn a_negative_inertial_mass_in_free_space() {
    let hull = cube();
    let positive = hull.mass();
    for (name, mass, inertia_sign) in [
        ("positive", positive.mass, 1.0),
        ("negative mass, negative inertia", -positive.mass, -1.0),
        ("negative mass, positive inertia", -positive.mass, 1.0),
    ] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, free_settings());
        add(&mut world, SHIP, &hull, BodyKind::Dynamic, resting([0.0, 100.0, 0.0], [0.0; 3]));
        let given = BodyMass {
            mass,
            centre_of_mass: positive.centre_of_mass,
            inertia: positive.inertia.map(|row| row.map(|entry| entry * inertia_sign)),
        };
        let result = world.set_mass(SHIP, given);
        println!("{name}: set_mass gave {result:?}");
        for _ in 0..20 {
            world.apply_force(SHIP, [10_000.0, 0.0, 0.0], None).unwrap();
            world.step();
        }
        println!("{name}: pushed +x with 10 kN for 1 s: {}", report(&world, SHIP));
    }
}

/// Falling onto the ground with both masses negative (so that the pull, mass times acceleration over mass, is still down), and with only the gravitational one.
#[test]
fn a_negative_inertial_mass_that_lands() {
    let hull = cube();
    let positive = hull.mass();
    for (name, inertial_sign, gravitational_ratio) in [
        ("both negative (falls as anything does)", -1.0, -1.0),
        ("inertial negative, gravitational positive (falls up)", -1.0, 1.0),
        ("gravitational negative only (rises)", 1.0, -1.0),
    ] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, free_settings());
        make_ground(&mut world, plain);
        add(&mut world, SHIP, &hull, BodyKind::Dynamic, resting([4.0, 3.0, 8.0], [0.0; 3]));
        let given = BodyMass {
            mass: positive.mass * inertial_sign,
            centre_of_mass: positive.centre_of_mass,
            inertia: positive.inertia.map(|row| row.map(|entry| entry * inertial_sign)),
        };
        let _ = world.set_mass(SHIP, given);
        let mut nan = false;
        let mut lowest = f64::MAX;
        for tick in 0..400 {
            world
                .apply_force(
                    SHIP,
                    [0.0, -GRAVITY * positive.mass * gravitational_ratio, 0.0],
                    None,
                )
                .unwrap();
            world.step();
            let state = world.state(SHIP).unwrap();
            let y = state.position.in_voxels()[1];
            if !y.is_finite() {
                nan = true;
                println!("{name}: not finite at tick {tick}");
                break;
            }
            lowest = lowest.min(y);
        }
        println!("{name}: nan {nan}, lowest {lowest:.3}, end {}", report(&world, SHIP));
    }
}

struct Solid;

impl physics::CollisionSource for Solid {
    fn collision_at(&mut self, voxel: voxel_space::VoxelCoordinate) -> physics::Collision {
        if voxel.y() >= 32 {
            physics::Collision::Full
        } else {
            physics::Collision::Empty
        }
    }
    fn brick_hint(&mut self, brick: BrickCoordinate) -> physics::BrickHint {
        if brick.y() >= 1 {
            physics::BrickHint::Solid
        } else {
            physics::BrickHint::Empty
        }
    }
}

fn make_ceiling(world: &mut BodyWorld) {
    for x in -1..3 {
        for z in -1..2 {
            for y in 0..3 {
                world.set_terrain_brick(BrickCoordinate::new(x, y, z), &mut Solid);
            }
        }
    }
}

fn given(hull: &Hull, inertial_sign: f64) -> BodyMass {
    let positive = hull.mass();
    BodyMass {
        mass: positive.mass * inertial_sign,
        centre_of_mass: positive.centre_of_mass,
        inertia: positive.inertia.map(|row| row.map(|entry| entry * inertial_sign)),
    }
}

/// What rises (a gravitational mass under zero, a plain inertial one) does at a ceiling, and a negative inertial one.
#[test]
fn rising_to_a_ceiling() {
    let hull = cube();
    for (name, inertial_sign, ratio) in [
        ("negative gravitational mass only", 1.0, -1.0),
        ("negative inertial mass, positive gravitational (also rises)", -1.0, 1.0),
    ] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, free_settings());
        make_ceiling(&mut world);
        add(&mut world, SHIP, &hull, BodyKind::Dynamic, resting([4.0, 3.0, 8.0], [0.0; 3]));
        let _ = world.set_mass(SHIP, given(&hull, inertial_sign));
        let mut highest: f64 = 0.0;
        for tick in 0..300 {
            world
                .apply_force(SHIP, [0.0, -GRAVITY * hull.kilograms() * ratio, 0.0], None)
                .unwrap();
            world.step();
            let y = world.state(SHIP).unwrap().position.in_voxels()[1];
            highest = highest.max(y);
            if tick % 50 == 49 {
                println!("{name}: tick {tick}: {}", report(&world, SHIP));
            }
        }
        println!("{name}: highest {highest:.3}; the ceiling's underside is at 32 and the cube is 2 high, so its bottom rests at 30");
    }
}

/// A body that moves meets one at rest: both positive, then a negative one at rest, then both negative.
#[test]
fn colliding_with_a_negative_mass() {
    let hull = cube();
    for (name, moving_sign, resting_sign) in [
        ("positive hits positive", 1.0, 1.0),
        ("positive hits negative", 1.0, -1.0),
        ("negative hits positive", -1.0, 1.0),
        ("negative hits negative", -1.0, -1.0),
    ] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, free_settings());
        add(&mut world, BodyId(1), &hull, BodyKind::Dynamic, resting([0.0, 50.0, 0.0], [10.0, 0.0, 0.0]));
        add(&mut world, BodyId(2), &hull, BodyKind::Dynamic, resting([10.0, 50.0, 0.0], [0.0; 3]));
        let _ = world.set_mass(BodyId(1), given(&hull, moving_sign));
        let _ = world.set_mass(BodyId(2), given(&hull, resting_sign));
        for _ in 0..40 {
            world.step();
        }
        let momentum = |id: BodyId, sign: f64| world.state(id).unwrap().linear_velocity[0] * 8000.0 * sign;
        println!(
            "{name}: first {}  second {}  total momentum {:.0} (it was {:.0})",
            report(&world, BodyId(1)),
            report(&world, BodyId(2)),
            momentum(BodyId(1), moving_sign) + momentum(BodyId(2), resting_sign),
            10.0 * 8000.0 * moving_sign
        );
    }
}
mod common;

/// A walker pulled upward (a negative gravitational mass, as the character code takes it: only the acceleration is given).
#[test]
fn a_walker_pulled_up_walks_on_the_ceiling() {
    use common::{FORWARD, STILL, Scene, eye, position, spawn};
    let mut scene = Scene::of(|voxel| voxel.y() >= 20);
    let mut body = spawn(16.5, 10.0, 16.5);
    body.reframe(position(16.5, 10.0, 16.5), [0.0; 3], [0.0, 0.0, 0.0, 1.0]);
    for tick in 0..300 {
        body.update_terrain(&mut scene);
        body.step_with_gravity(STILL, [0.0, 5.0, 0.0]);
        if tick % 60 == 59 {
            println!("tick {tick}: eye {:?} up {:?} grounded {} velocity {:?}", eye(&body), body.up(), body.is_grounded(), body.velocity());
        }
    }
    let before = eye(&body);
    for _ in 0..60 {
        body.update_terrain(&mut scene);
        body.step_with_gravity(FORWARD, [0.0, 5.0, 0.0]);
    }
    let after = eye(&body);
    println!("walked forward on the ceiling: eye {before:?} -> {after:?}, up {:?}", body.up());
}
