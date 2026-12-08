//! A rod on an axle is not stirred by what lands near it, and mechanisms stay whole when heaps land on them (`docs/decisions/joints-and-cars.md`, "What a joint does when
//! things hit").
//!
//! Both were reported from play (2026-12-07): a rod on an axle bounced the moment blocks broken off its end reached the ground, and once, with the game stalling, drooped almost
//! to the ground and came back. A step is cut where any two shapes first touch, which leaves pieces many times shorter than their neighbours, and a joint takes what it is apart by
//! out at a speed that is that over the length of the piece; a hinge or an axle was two balls half a voxel apart, which the solver converges on so badly that what was left of that
//! speed grew with each cut (0.29, 2.5, 13 and 52 radians a second in the three cuts of one step) and a long car sagged, by an amount that depended on how many steps the tick
//! was cut into. One revolute joint in their place converges. Chains of several cars were still taken apart, and are held by solving all joints exactly
//! after each piece of a cut step (`bodies/joint_correction.rs`; `docs/history/chain-probe.md`).

mod block_bodies;

use block_bodies::{DENSITY, add_block};
use physics::{
    BodyId, BodyKind, BodySettings, BodyState, BodyWorld, BrickHint, Collision, CollisionSource,
    CouplingId, CouplingOptions, MassMoments, PivotPair, SolverDials,
};
use voxel_space::{
    BRICK_EDGE_LENGTH, BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition,
};

const ANCHOR: BodyId = BodyId(1);
/// The cars of a chain are numbered from here, and the coupling of each to the one before it by its place in the chain.
const FIRST_CAR: u64 = 100;
/// The first of the cubes that fall.
const FIRST_FALLING: u64 = 500;
/// How high the anchor is above the ground.
const HEIGHT: f64 = 60.0;
/// What the game asks of the solver for a car that is coupled (`JointSettings::extra_substeps`).
const COUPLED_DIALS: SolverDials = SolverDials {
    extra_substeps: 4,
    extra_passes: 0,
};

/// Terrain: every voxel below the height 0 is a whole cube.
struct Floor;

impl CollisionSource for Floor {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < 0 {
            Collision::Full
        } else {
            Collision::Empty
        }
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        if brick.y() < 0 {
            BrickHint::Solid
        } else {
            BrickHint::Empty
        }
    }
}

/// A row of voxels along x from the origin of its body.
struct Row(i128);

impl CollisionSource for Row {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if (0..self.0).contains(&voxel.x()) && voxel.y() == 0 && voxel.z() == 0 {
            Collision::Full
        } else {
            Collision::Empty
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Joint {
    /// Two pivots along the cars.
    Axle,
    /// Two pivots across them.
    Hinge,
    Ball,
    /// A ball that is made rigid, as `/joint immobilize` does.
    Rigid,
}

const EVERY_JOINT: [Joint; 4] = [Joint::Axle, Joint::Hinge, Joint::Ball, Joint::Rigid];

fn add_row(world: &mut BodyWorld, id: BodyId, kind: BodyKind, length: i128, state: BodyState) {
    world.add_body(id, state, kind).unwrap();
    let mass = MassMoments::sum((0..length).map(|x| MassMoments::of_voxel([x, 0, 0], DENSITY)))
        .properties()
        .expect("a row has a mass");
    world.set_mass(id, mass).unwrap();
    for brick in 0..=(length - 1) / BRICK_EDGE_LENGTH as i128 {
        world
            .set_brick(id, BrickCoordinate::new(brick, 0, 0), &mut Row(length))
            .unwrap();
    }
}

fn at(position: [f64; 3]) -> BodyState {
    BodyState {
        position: WorldPosition::from_voxels(position),
        orientation: Orientation::IDENTITY,
        linear_velocity: [0.0; 3],
        angular_velocity: [0.0; 3],
    }
}

/// A chain of `cars` cars of `length` voxels held out level from a fixed anchor, each coupled to the one before it with the ends half a voxel apart (as the bars of two joint
/// blocks are), over flat ground. Each car turns at `spin` about its own length.
fn a_chain(joint: Joint, cars: u64, length: i128, spin: f64) -> BodyWorld {
    a_chain_under(joint, cars, length, spin, with_a_pull())
}

fn with_a_pull() -> BodySettings {
    BodySettings {
        gravity: [0.0, -10.0, 0.0],
        ..BodySettings::default()
    }
}

fn a_chain_under(
    joint: Joint,
    cars: u64,
    length: i128,
    spin: f64,
    settings: BodySettings,
) -> BodyWorld {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings);
    let bricks_along = i128::from(cars) * (length + 1) / BRICK_EDGE_LENGTH as i128 + 3;
    for x in -2..bricks_along {
        for z in -2..3 {
            world.set_terrain_brick(BrickCoordinate::new(x, -1, z), &mut Floor);
        }
    }
    add_row(
        &mut world,
        ANCHOR,
        BodyKind::Fixed,
        1,
        at([-0.5, HEIGHT, 0.0]),
    );
    // Where the next coupling is along the car before it, in that car's own coordinates: a quarter of a voxel past its far end.
    let (mut before, mut end_of_before) = (ANCHOR, 1.25);
    for car in 0..cars {
        let id = BodyId(FIRST_CAR + car);
        let state = BodyState {
            angular_velocity: [spin, 0.0, 0.0],
            ..at([1.0 + (length as f64 + 0.5) * car as f64, HEIGHT, 0.0])
        };
        add_row(&mut world, id, BodyKind::Dynamic, length, state);
        let pivot = |along: f64, across: f64| PivotPair {
            first: [end_of_before + along, 0.5, 0.5 + across],
            second: [along - 0.25, 0.5, 0.5 + across],
        };
        let pivots = match joint {
            Joint::Axle => vec![pivot(0.25, 0.0), pivot(-0.25, 0.0)],
            Joint::Hinge => vec![pivot(0.0, 0.25), pivot(0.0, -0.25)],
            Joint::Ball | Joint::Rigid => vec![pivot(0.0, 0.0)],
        };
        let coupling = CouplingId(car);
        world
            .couple(coupling, before, id, &pivots, CouplingOptions::default())
            .unwrap();
        if joint == Joint::Rigid {
            world.make_rigid(coupling).unwrap();
        }
        world.set_solver_dials(id, COUPLED_DIALS).unwrap();
        world.set_can_sleep(id, false).unwrap();
        (before, end_of_before) = (id, length as f64 + 0.25);
    }
    world
}

/// Cubes of two voxels a side that come down on the ground well to the side of the chain, one after another.
fn drop_beside(world: &mut BodyWorld, count: u64, height: f64) {
    for number in 0..count {
        let place = [
            10.0 + 3.0 * (number % 4) as f64,
            height + 1.7 * number as f64,
            20.0 + 3.0 * (number / 4) as f64,
        ];
        add_block(world, FIRST_FALLING + number, 2, place, [0.0; 3]);
    }
}

/// Cubes that come down on the chain itself, from its far end toward the anchor.
fn drop_onto(world: &mut BodyWorld, count: u64, far_end: f64, above: f64) {
    for number in 0..count {
        let place = [
            far_end - 2.0 - 2.5 * number as f64,
            HEIGHT + 3.0 + above + 3.0 * number as f64,
            0.2,
        ];
        add_block(world, FIRST_FALLING + number, 2, place, [0.0; 3]);
    }
}

fn length_of(vector: [f64; 3]) -> f64 {
    vector.iter().map(|part| part * part).sum::<f64>().sqrt()
}

/// Whether any cube that fell is moving upward or has stopped near the ground: that something landed.
fn something_landed(world: &BodyWorld, count: u64) -> bool {
    (0..count).any(|number| {
        let state = world.state(BodyId(FIRST_FALLING + number)).unwrap();
        state
            .position
            .relative_to(WorldPosition::from_voxels([0.0; 3]))[1]
            < 0.5
    })
}

/// A car held out level by an axle and spinning on it: is it still there, as it was? Apart by under a thousand-millionth of a voxel, level as near, and turning as it was set to and
/// in no other way.
fn assert_held_as_it_was(world: &BodyWorld, spin: f64, when: &str) {
    let apart = world.pivot_gap(CouplingId(0)).unwrap();
    assert!(apart < 1e-9, "{when}: the joint is apart by {apart}");
    let level = out_of_level(world, 0);
    assert!(
        level.abs() < 1e-9,
        "{when}: the car is out of level by {level}"
    );
    let turn = world.state(BodyId(FIRST_CAR)).unwrap().angular_velocity;
    assert!(
        (turn[0] - spin).abs() < 1e-9 && turn[1].abs() < 1e-9 && turn[2].abs() < 1e-9,
        "{when}: the car turns at {turn:?}, not at {spin} about its length alone"
    );
}

#[test]
fn a_cube_that_lands_beside_a_rod_on_an_axle_does_not_stir_it() {
    // (The cube lands at forty moments of a step, so that some of them are cut short.)
    for length in [4, 16, 48] {
        for moment in 0..40 {
            let height = 2.0 + 0.173 * f64::from(moment);
            let mut world = a_chain(Joint::Axle, 1, length, 3.0);
            drop_beside(&mut world, 1, height);
            for tick in 0..60 {
                world.step();
                let when = format!("a rod of {length}, a cube from {height} voxels, tick {tick}");
                assert_held_as_it_was(&world, 3.0, &when);
            }
            assert!(
                something_landed(&world, 1),
                "the cube from {height} voxels never reached the ground"
            );
        }
    }
}

/// The widest any coupling of the chain was apart and the fastest any car turned, over `ticks`.
fn worst_over(world: &mut BodyWorld, cars: u64, ticks: usize) -> (f64, f64) {
    let (mut widest, mut fastest): (f64, f64) = (0.0, 0.0);
    for _ in 0..ticks {
        world.step();
        for car in 0..cars {
            widest = widest.max(world.pivot_gap(CouplingId(car)).unwrap());
            let state = world.state(BodyId(FIRST_CAR + car)).unwrap();
            fastest = fastest.max(length_of(state.angular_velocity));
        }
        // (A mechanism that has come apart is not stepped on: its cars go so fast that a tick takes seconds.)
        if widest > 1.0 || fastest > 1000.0 {
            break;
        }
    }
    (widest, fastest)
}

/// Twelve cubes come down beside or on chains of every kind of joint, each of `shapes` (how many cars, of what length). Those in which a coupling came apart by more than a
/// hundredth of a voxel or a car was set spinning wildly.
fn what_a_heap_pulls_apart(shapes: &[(u64, i128)], settings: BodySettings) -> Vec<String> {
    let mut wrong = Vec::new();
    for joint in EVERY_JOINT {
        let spin = if joint == Joint::Axle { 3.0 } else { 0.0 };
        for &(cars, length) in shapes {
            for onto in [false, true] {
                let mut world = a_chain_under(joint, cars, length, spin, settings);
                if onto {
                    drop_onto(&mut world, 12, cars as f64 * length as f64, 0.0);
                } else {
                    drop_beside(&mut world, 12, 50.0);
                }
                let (widest, fastest) = worst_over(&mut world, cars, 160);
                let broke = widest > 0.01 || fastest > 60.0;
                // (A run that broke was stopped early, maybe before anything landed.)
                assert!(
                    broke || onto || something_landed(&world, 12),
                    "nothing reached the ground"
                );
                if broke {
                    wrong.push(format!(
                        "{joint:?}, {cars} cars of {length}, heap {}: apart by {widest:.2e}, turning at {fastest:.1}",
                        if onto { "onto it" } else { "beside it" }
                    ));
                }
            }
        }
    }
    wrong
}

/// (With two balls for an axle or a hinge, one car came apart from its anchor by up to 69 voxels and turned at up to 1,886 radians a second.)
#[test]
fn a_heap_that_comes_down_on_a_car_on_one_joint_or_beside_it_does_not_pull_it_off() {
    let wrong = what_a_heap_pulls_apart(&[(1, 4), (1, 16), (1, 96)], with_a_pull());
    assert!(
        wrong.is_empty(),
        "
{}",
        wrong.join(
            "
"
        )
    );
}

#[test]
fn a_heap_that_comes_down_on_a_chain_of_cars_or_beside_it_does_not_pull_it_apart() {
    let wrong = what_a_heap_pulls_apart(&[(3, 8), (6, 8)], with_a_pull());
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The control of the test above: with the joints left as the impulse joints leave them, the same heaps take the same chains apart, by up to hundreds of voxels.
#[test]
fn without_the_joints_put_right_after_a_cut_a_heap_takes_chains_apart() {
    let settings = BodySettings {
        correct_joints_in_a_cut_step: false,
        ..with_a_pull()
    };
    let wrong = what_a_heap_pulls_apart(&[(6, 8)], settings);
    assert!(!wrong.is_empty(), "nothing came apart");
}

/// Cars of a very heavy and a very light material in turn (20 and 38,600 kg a voxel, the ends of what materials weigh), and cubes of the heavier rained on them: the case that
/// the softer joints and slacks that were tried let blow up.
#[test]
fn a_chain_of_very_unlike_cars_stays_whole_under_a_rain_of_blocks() {
    for joint in EVERY_JOINT {
        let mut world = a_chain(joint, 6, 8, if joint == Joint::Axle { 6.0 } else { 0.0 });
        for car in 0..6 {
            let density = if car % 2 == 0 { 38_600.0 } else { 20.0 };
            let mass = MassMoments::sum((0..8).map(|x| MassMoments::of_voxel([x, 0, 0], density)))
                .properties()
                .expect("a row has a mass");
            world.set_mass(BodyId(FIRST_CAR + car), mass).unwrap();
        }
        for number in 0..30_u64 {
            let place = [
                (number * 7 % 29) as f64 * 1.6 + 0.3,
                HEIGHT + 3.0 + (number * 11 % 25) as f64,
                0.4,
            ];
            add_block(&mut world, FIRST_FALLING + number, 1, place, [0.0; 3]);
        }
        let (widest, fastest) = worst_over(&mut world, 6, 160);
        assert!(
            widest < 0.5 && fastest < 300.0,
            "{joint:?}: apart by {widest}, turning at {fastest}"
        );
    }
}

/// The tick is one step of the solver here, so that a tick that was cut ends with a piece of a cut step: then every joint is closed, which the impulse joints alone leave
/// open under a hit. A cube goes into the middle car of a chain in free space, from the side, slowly enough that no tick is cut into more steps.
#[test]
fn after_a_step_that_was_cut_every_joint_is_closed() {
    for joint in EVERY_JOINT {
        let settings = BodySettings {
            substeps: 1,
            gravity: [0.0; 3],
            ..BodySettings::default()
        };
        let mut world = a_chain_under(joint, 3, 8, 0.0, settings);
        add_block(
            &mut world,
            FIRST_FALLING,
            2,
            // (Not a whole number of ticks' way: a touch at the very end of a step is not cut at.)
            [12.0, HEIGHT - 0.3, 4.3],
            [0.0, 0.0, -12.0],
        );
        let mut cut_ticks = 0;
        for tick in 0..40 {
            let (cuts, steps) = (world.cuts_made(), world.steps_taken());
            world.step();
            if world.cuts_made() == cuts || world.steps_taken() != steps + 1 {
                continue;
            }
            cut_ticks += 1;
            for coupling in 0..3 {
                let apart = world.pivot_gap(CouplingId(coupling)).unwrap();
                assert!(
                    apart < 1e-9,
                    "{joint:?}, tick {tick}: joint {coupling} is apart by {apart}"
                );
            }
        }
        assert!(cut_ticks > 0, "{joint:?}: no tick of one step was cut");
    }
}

/// Two joints between the same two bodies say some things twice. The solve leaves those out: a rod held at both ends, with cubes that cut steps on it, stays held.
#[test]
fn a_rod_held_at_both_ends_stays_held_while_blocks_land_on_it() {
    for off in [0.0, 0.001] {
        let mut world = a_chain(Joint::Axle, 1, 8, 3.0);
        let far = BodyId(2);
        add_row(&mut world, far, BodyKind::Fixed, 1, at([9.5, HEIGHT, 0.0]));
        // (The far end's axle, a millimetre off the line the second time.)
        let pivot = |along: f64| PivotPair {
            first: [8.25 + along, 0.5, 0.5],
            second: [along - 0.25, 0.5, 0.5 + off],
        };
        world
            .couple(
                CouplingId(1),
                BodyId(FIRST_CAR),
                far,
                &[pivot(0.25), pivot(-0.25)],
                CouplingOptions::default(),
            )
            .unwrap();
        drop_onto(&mut world, 3, 9.0, 0.0);
        let (mut widest, mut fastest): (f64, f64) = (0.0, 0.0);
        for _ in 0..160 {
            world.step();
            for coupling in 0..2 {
                widest = widest.max(world.pivot_gap(CouplingId(coupling)).unwrap());
            }
            let state = world.state(BodyId(FIRST_CAR)).unwrap();
            fastest = fastest.max(length_of(state.angular_velocity));
        }
        assert!(world.cuts_made() > 0, "no block landed on it");
        assert!(
            widest < 0.01 && fastest < 60.0,
            "{off} off: apart by {widest}, turning at {fastest}"
        );
    }
}

/// A column of rigid cubes with a heavy top that stands on the ground rests still: nothing is cut while it rests, so nothing is put right, and nothing rattles.
#[test]
fn a_rigid_column_with_a_heavy_top_rests_still_on_the_ground() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, with_a_pull());
    for x in -1..2 {
        for z in -1..2 {
            world.set_terrain_brick(BrickCoordinate::new(x, -1, z), &mut Floor);
        }
    }
    for cube in 0..4_u64 {
        let place = [10.0, 0.01 + 2.5 * cube as f64, 10.0];
        add_block(&mut world, FIRST_CAR + cube, 2, place, [0.0; 3]);
        world
            .set_can_sleep(BodyId(FIRST_CAR + cube), false)
            .unwrap();
    }
    for cube in 0..3 {
        let pivot = PivotPair {
            first: [1.0, 2.25, 1.0],
            second: [1.0, -0.25, 1.0],
        };
        let (below, above) = (BodyId(FIRST_CAR + cube), BodyId(FIRST_CAR + cube + 1));
        world
            .couple(
                CouplingId(cube),
                below,
                above,
                &[pivot],
                CouplingOptions::default(),
            )
            .unwrap();
        world.make_rigid(CouplingId(cube)).unwrap();
    }
    let heavy = MassMoments::sum(
        (0..8).map(|n| MassMoments::of_voxel([n % 2, n / 2 % 2, n / 4], 100.0 * DENSITY)),
    )
    .properties()
    .expect("a cube has a mass");
    world.set_mass(BodyId(FIRST_CAR + 3), heavy).unwrap();
    for _ in 0..600 {
        world.step();
    }
    for tick in 0..200 {
        world.step();
        let top = world.state(BodyId(FIRST_CAR + 3)).unwrap();
        let (speed, turn) = (
            length_of(top.linear_velocity),
            length_of(top.angular_velocity),
        );
        assert!(
            speed < 1e-6 && turn < 1e-6,
            "tick {tick}: the top goes at {speed} and turns at {turn}"
        );
    }
}

/// How far a car's own length is from level, as the height one voxel along it gains.
fn out_of_level(world: &BodyWorld, car: u64) -> f64 {
    let [x, y, z, w] = world
        .state(BodyId(FIRST_CAR + car))
        .unwrap()
        .orientation
        .components();
    2.0 * (x * y + z * w)
}

#[test]
fn an_axle_holds_a_long_car_level_however_many_steps_a_tick_is_cut_into() {
    // A car of 48 voxels held out from the anchor by one axle, which is the most a joint half a voxel long is asked. Far away a cube is fast every third tick, so that the
    // ticks are cut into 24 steps and 3 in turn.
    let stranger = BodyId(FIRST_FALLING);
    let where_it_is = [0.0, 4000.0, 900.0];
    let mut world = a_chain(Joint::Axle, 1, 48, 3.0);
    add_block(&mut world, stranger.0, 1, where_it_is, [0.0; 3]);
    for tick in 0..120 {
        let speed = if tick % 3 == 0 { 380.0 } else { 0.0 };
        let state = BodyState {
            linear_velocity: [speed, 0.0, 0.0],
            ..at(where_it_is)
        };
        world.set_state(stranger, state).unwrap();
        world.step();
        assert_held_as_it_was(&world, 3.0, &format!("tick {tick}"));
    }
}

/// An axle spins without limit, so it must hold the same whichever way round its cars are, and it is coupled with the lines up to ten degrees apart and the ends up to 0.3 of a
/// voxel apart, which the solver closes.
#[test]
fn an_axle_coupled_crooked_comes_into_line_however_the_cars_are_rolled_about_it() {
    // (Sines and cosines of half the angles.)
    let half_of = |degrees: f64| {
        let half = degrees / 2.0 * std::f64::consts::PI / 180.0;
        (libm::sin(half), libm::cos(half))
    };
    let tilt = half_of(9.0);
    for eighth in 0..8 {
        let (sine, cosine) = half_of(45.0 * f64::from(eighth));
        // The roll about x, then the tilt about z.
        let components = [
            tilt.1 * sine,
            tilt.0 * sine,
            tilt.0 * cosine,
            tilt.1 * cosine,
        ];
        for spin in [0.0, 3.0] {
            let mut world = BodyWorld::new(
                BrickCoordinate::ORIGIN,
                BodySettings {
                    gravity: [0.0; 3],
                    ..BodySettings::default()
                },
            );
            add_row(
                &mut world,
                ANCHOR,
                BodyKind::Fixed,
                1,
                at([-0.5, 20.0, 0.0]),
            );
            let car = BodyId(FIRST_CAR);
            let state = BodyState {
                orientation: Orientation::from_components(components).unwrap(),
                angular_velocity: [spin, 0.0, 0.0],
                ..at([1.1, 20.1, 0.1])
            };
            add_row(&mut world, car, BodyKind::Dynamic, 16, state);
            let pivot = |along: f64| PivotPair {
                first: [1.25 + along, 0.5, 0.5],
                second: [along - 0.25, 0.5, 0.5],
            };
            world
                .couple(
                    CouplingId(0),
                    ANCHOR,
                    car,
                    &[pivot(0.25), pivot(-0.25)],
                    CouplingOptions::default(),
                )
                .unwrap();
            world.set_solver_dials(car, COUPLED_DIALS).unwrap();
            for _ in 0..40 {
                world.step();
            }
            let apart = world.pivot_gap(CouplingId(0)).unwrap();
            assert!(
                apart < 1e-4,
                "rolled by {eighth} eighths, spin {spin}: apart by {apart}"
            );
            let turn = world.state(car).unwrap().angular_velocity;
            assert!(
                turn[1].abs() < 1e-3 && turn[2].abs() < 1e-3,
                "rolled by {eighth} eighths, spin {spin}: turning across the axle at {turn:?}"
            );
        }
    }
}
