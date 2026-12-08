//! A body that slides on flat terrain goes over the seam between two bricks of it as over any other place, and still stops at what really is in its way.

mod surface_bodies;

use physics::{BodyId, BodyKind, BodyWorld, BrickHint, Collision, CollisionSource, Surface};
use surface_bodies::{Hull, SHIP, add, make_ground, plain, resting, settings};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

/// A plate of 4 by 4 voxels, one high.
fn plate() -> Hull {
    Hull::default().with([0, 0, 0], [4, 1, 4], Surface::ORDINARY)
}

/// Where the corner of the plate starts along an axis of the way it goes, so that its front is short of the seam at 0 by `short`.
fn start(way: f64, short: f64) -> f64 {
    match way.signum() as i8 {
        _ if way == 0.0 => 8.0,
        1 => -4.0 - short,
        _ => short,
    }
}

/// Slides the plate at `speed` towards the seams at 0 in the way given, from `short` short of them, and says what went wrong, if anything did.
fn slide(way: [f64; 2], speed: f64, short: f64) -> Option<String> {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, plain);
    let length = libm::hypot(way[0], way[1]);
    let velocity = [speed * way[0] / length, 0.0, speed * way[1] / length];
    let state = resting([start(way[0], short), 0.0, start(way[1], short)], velocity);
    add(&mut world, SHIP, &plate(), BodyKind::Dynamic, state);
    let mut last = speed;
    for tick in 0..80 {
        world.step();
        let state = world.state(SHIP).unwrap();
        // Well past the seam is far enough: the ground ends.
        let [at_x, height, at_z] = state.position.in_voxels();
        if (way[0] != 0.0 && at_x * way[0].signum() > 12.0)
            || (way[1] != 0.0 && at_z * way[1].signum() > 12.0)
        {
            break;
        }
        let [x, y, z] = state.linear_velocity;
        let now = libm::hypot(x, z);
        // Friction takes under 0.2 of a speed in a tick (the coefficient is 0.55 and gravity 5): more than that is something in the way.
        if last - now > 0.3 || height.abs() > 0.02 || y.abs() > 0.1 {
            return Some(format!(
                "way {way:?}, speed {speed}, from {short:.3} short: at tick {tick} speed {last:.2} to {now:.2}, height {height:.3}, rising {y:.2}"
            ));
        }
        last = now;
    }
    None
}

#[test]
fn a_slide_over_a_seam_between_bricks_does_not_catch() {
    let ways = [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [1.0, 1.0],
        [1.0, 0.3],
    ];
    let mut wrong = Vec::new();
    for way in ways {
        for speed in [2.0, 3.0, 5.0, 8.0, 10.0, 12.0, 23.0, 40.0] {
            // Starting beyond the twentieth that the next brick's box reaches back over the seam, and near enough for friction not to stop the plate before it.
            let reach = (speed * speed / 11.0_f64).min(1.0);
            for phase in 0..8 {
                let short = 0.07 + 0.5 * reach + 0.3 * reach * f64::from(phase) / 8.0;
                wrong.extend(slide(way, speed, short));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} slides caught, the first:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(6)].join("\n")
    );
}

/// Flat ground, with a step up at x = 0 that is `eighths` eighths of a voxel high. The step begins where a brick does.
struct Step {
    eighths: u8,
}

impl CollisionSource for Step {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < 0 {
            return Collision::Full;
        }
        if voxel.y() > 0 || voxel.x() < 0 {
            return Collision::Empty;
        }
        if self.eighths == 8 {
            return Collision::Full;
        }
        Collision::Partial(
            [block_models::ShapeBox {
                min: [0, 0, 0],
                max: [8, self.eighths, 8],
            }]
            .into(),
        )
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        if brick.y() > 0 {
            BrickHint::Empty
        } else {
            BrickHint::Unknown
        }
    }
}

/// The cut at a first touch is still made for what is in the way, however low: the lowest step there is, an eighth of a voxel, and a whole one.
#[test]
fn a_step_where_a_brick_begins_is_still_met_at_the_moment_of_the_touch() {
    for eighths in [1, 8] {
        for speed in [10.0, 30.0] {
            let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
            for x in -1..2 {
                for y in -1..1 {
                    world.set_terrain_brick(BrickCoordinate::new(x, y, 0), &mut Step { eighths });
                }
            }
            add(
                &mut world,
                BodyId(1),
                &plate(),
                BodyKind::Dynamic,
                resting([-5.0, 0.0, 8.0], [speed, 0.0, 0.0]),
            );
            let mut deepest: f64 = -1.0;
            let before = world.cuts_made();
            let mut met = false;
            for _ in 0..40 {
                world.step();
                let state = world.state(BodyId(1)).unwrap();
                let front = state.position.in_voxels()[0] + 4.0;
                if !met && world.cuts_made() > before {
                    met = true;
                }
                if state.position.in_voxels()[1] < f64::from(eighths) / 8.0 - 0.05 {
                    deepest = deepest.max(front);
                }
            }
            assert!(met, "a step of {eighths} eighths at {speed}: no cut");
            assert!(
                deepest < 0.05,
                "a step of {eighths} eighths at {speed}: went {deepest:.3} into it"
            );
        }
    }
}
