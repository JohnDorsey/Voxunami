//! A body that slides on flat terrain goes over the seam between two bricks of it as over any other place, and still stops at what really is in its way.

mod surface_bodies;

use physics::{
    BodyId, BodyKind, BodySettings, BodyWorld, BrickHint, Collision, CollisionSource, Surface,
};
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

/// The seams that a slide goes over. In each, the ground or wall is flat and the way goes over a place where one box of the terrain ends and the next begins.
#[derive(Clone, Copy, Debug)]
enum Seam {
    /// Between two bricks of a floor, at x = 0.
    OfBricks,
    /// Between two boxes of one brick of a floor, at x = 8: a row of holes at the bottom of the brick splits it.
    InABrick,
    /// Between two bricks of a wall, at y = 0, that a body pressed to it goes down.
    OfAWall,
}

impl CollisionSource for Seam {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        let full = match self {
            Seam::OfBricks => voxel.y() < 0,
            Seam::InABrick => voxel.y() < 0 && !(voxel.y() == -32 && voxel.x() == 8),
            Seam::OfAWall => voxel.x() >= 0,
        };
        if full {
            Collision::Full
        } else {
            Collision::Empty
        }
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        match self {
            Seam::OfBricks if brick.y() < 0 => BrickHint::Solid,
            Seam::InABrick if brick.y() < 0 && (brick.x() != 0 || brick.y() != -1) => {
                BrickHint::Solid
            }
            Seam::InABrick if brick.y() < 0 => BrickHint::Unknown,
            Seam::OfAWall if brick.x() >= 0 => BrickHint::Solid,
            _ => BrickHint::Empty,
        }
    }
}

/// Slides a plate over a seam, pressed to the ground (or wall) by a pull of 5, and says whether it caught on it.
fn catches(seam: Seam, speed: f64, short: f64) -> bool {
    let pull = match seam {
        Seam::OfAWall => [5.0, 0.0, 0.0],
        _ => [0.0, -5.0, 0.0],
    };
    let mut world = BodyWorld::new(
        BrickCoordinate::ORIGIN,
        BodySettings {
            gravity: pull,
            ..settings()
        },
    );
    // The two bricks the way goes over, and no more: a thousand worlds are made for each case.
    let make_terrain = |world: &mut BodyWorld| {
        for a in -1..1 {
            let brick = match seam {
                Seam::OfAWall => BrickCoordinate::new(0, a, 0),
                _ => BrickCoordinate::new(a, -1, 0),
            };
            world.set_terrain_brick(brick, &mut { seam });
        }
    };
    make_terrain(&mut world);
    let (hull, state) = match seam {
        Seam::OfBricks => (
            plate(),
            resting([-4.0 - short, 0.0, 8.0], [speed, 0.0, 0.0]),
        ),
        Seam::InABrick => (plate(), resting([4.0 - short, 0.0, 8.0], [speed, 0.0, 0.0])),
        Seam::OfAWall => (
            Hull::default().with([0, 0, 0], [1, 4, 4], Surface::ORDINARY),
            resting([-1.0, short, 8.0], [0.0, -speed, 0.0]),
        ),
    };
    let across = match seam {
        Seam::OfAWall => 0,
        _ => 1,
    };
    let rest = state.position.in_voxels()[across];
    add(&mut world, SHIP, &hull, BodyKind::Dynamic, state);
    let mut last = speed;
    // Until well past the seam, or past the time it takes to get there.
    for tick in 0..((6.0 / speed / 0.05) as usize).clamp(6, 40) {
        // The terrain is made again under the slide, as it is when a block of it changes.
        if tick == 1 {
            make_terrain(&mut world);
        }
        world.step();
        let state = world.state(SHIP).unwrap();
        let velocity = state.linear_velocity;
        let now = libm::hypot(velocity[0], libm::hypot(velocity[1], velocity[2]));
        if last - now > 0.3
            || (state.position.in_voxels()[across] - rest).abs() > 0.02
            || velocity[across].abs() > 0.1
        {
            return true;
        }
        last = now;
    }
    false
}

/// The slides above start where the cut of a step at a first touch put the plate at the seam. Here they start at many places, a thousand at each speed, so that some steps end with
/// the front a hair past a face that is buried in the ground, which caught until contacts with such faces were left out.
#[test]
fn no_place_to_start_from_makes_a_slide_catch_on_a_seam() {
    let count_of = |seam: Seam, speed: f64| {
        let reach = (speed * speed / 11.0_f64).min(1.0);
        let count = (0..1000)
            .filter(|&phase| {
                let short = 0.07 + 0.5 * reach + 0.3 * reach * f64::from(phase) / 1000.0;
                catches(seam, speed, short)
            })
            .count();
        (count > 0).then(|| format!("{seam:?} at {speed}: {count} of 1000"))
    };
    // The nine cases at once: each is a thousand worlds.
    let caught: Vec<String> = std::thread::scope(|scope| {
        let cases: Vec<_> = [Seam::OfBricks, Seam::InABrick, Seam::OfAWall]
            .into_iter()
            .flat_map(|seam| [2.0, 5.0, 12.0].map(|speed| (seam, speed)))
            .map(|(seam, speed)| scope.spawn(move || count_of(seam, speed)))
            .collect();
        cases
            .into_iter()
            .filter_map(|case| case.join().expect("a case runs to its end"))
            .collect()
    });
    assert!(caught.is_empty(), "{caught:#?}");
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

/// A body that starts well inside the ground (a hit that went deep, or ground made where it stands) is held by contacts on faces that have ground beyond them: they must not be
/// left out as those of a graze are, or it falls out of the world.
#[test]
fn a_body_that_starts_deep_in_the_ground_does_not_fall_out_of_it() {
    let mut fell = Vec::new();
    for (size, deep) in [
        ([1, 1, 1], 0.9),
        ([1, 1, 1], 2.5),
        ([1, 1, 1], 8.0),
        ([4, 4, 4], 8.0),
        ([4, 1, 4], 8.0),
    ] {
        let length = f64::from(size[0]);
        // Over the seam by half, and a hair past it.
        for x in [-0.5 * length, 0.02 - length, 0.06 - length] {
            let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
            make_ground(&mut world, plain);
            let hull = Hull::default().with([0, 0, 0], size.map(i128::from), Surface::ORDINARY);
            add(
                &mut world,
                SHIP,
                &hull,
                BodyKind::Dynamic,
                resting([x, -deep, 8.0], [0.0; 3]),
            );
            for _ in 0..200 {
                world.step();
            }
            let height = world.state(SHIP).unwrap().position.in_voxels()[1];
            if height < -deep - 0.1 {
                fell.push(format!(
                    "{size:?}, {deep} deep, at x {x}: now at height {height:.2}"
                ));
            }
        }
    }
    assert!(fell.is_empty(), "{fell:#?}");
}

/// A ledge that is only just in the way is in the way: a plate that comes along with nothing under it, its bottom three hundredths below the top of a step, does not carry on into
/// the step (the step's face stops it and sends it up and over). The patch is as thin as one on a seam, but there is nothing beyond that face.
#[test]
fn a_plate_that_clips_the_top_of_a_ledge_does_not_go_into_it() {
    let mut world = BodyWorld::new(
        BrickCoordinate::ORIGIN,
        BodySettings {
            gravity: [0.0; 3],
            ..settings()
        },
    );
    for x in -1..2 {
        for y in -1..1 {
            world.set_terrain_brick(BrickCoordinate::new(x, y, 0), &mut Step { eighths: 8 });
        }
    }
    add(
        &mut world,
        SHIP,
        &plate(),
        BodyKind::Dynamic,
        resting([-4.5, 0.97, 8.0], [1.0, 0.0, 0.0]),
    );
    for _ in 0..40 {
        world.step();
    }
    let state = world.state(SHIP).unwrap();
    let [x, y, _] = state.position.in_voxels();
    assert!(
        x + 4.0 < 0.05 && state.linear_velocity[0] < 0.2,
        "the front is at {:.3} and the bottom at {y:.3}, going {:?}",
        x + 4.0,
        state.linear_velocity
    );
}
