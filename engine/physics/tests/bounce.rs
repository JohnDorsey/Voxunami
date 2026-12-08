//! Bounce: voxels with a restitution of their own (`Surface::restitution`, thousandths), which the world makes by an impulse of its own after each piece of a step, with Rapier's
//! restitution left at zero (`bodies/surfaces.rs`; the probe that chose this is in `docs/decisions/players-and-ships.md`, "Probed, not built: bounce").
//!
//! A body that hits at `speed` leaves at `e * speed`, where `e` is the larger of the restitutions of the two sides, averaged over the places of the contact that touch.
//! A body that lands flat does not turn.

mod surface_bodies;

use physics::{BodyId, BodyKind, BodySettings, BodyWorld, Surface};
use surface_bodies::{
    GRAVITY, GROUND, Hull, SHIP, add, make_ground, plain, resting, run, settings,
};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

/// A surface that bounces with this restitution, in thousandths, and rubs as an ordinary one.
fn bouncy(restitution: u16) -> Surface {
    Surface {
        restitution,
        ..Surface::ORDINARY
    }
}

/// Ground whose every place bounces by 600 thousandths.
fn springy(_: VoxelCoordinate) -> Surface {
    bouncy(600)
}

/// Ground whose half, at x under 8, bounces by 800 thousandths.
fn half_springy(voxel: VoxelCoordinate) -> Surface {
    if voxel.x().rem_euclid(16) < 8 {
        bouncy(800)
    } else {
        Surface::ORDINARY
    }
}

fn velocity(world: &BodyWorld, id: BodyId) -> [f64; 3] {
    world.state(id).unwrap().linear_velocity
}

fn turn(world: &BodyWorld, id: BodyId) -> f64 {
    world
        .state(id)
        .unwrap()
        .angular_velocity
        .iter()
        .fold(0.0, |most: f64, part| most.max(part.abs()))
}

/// What a body that is set going down at `speed` from a hand above the ground does at its first hit: how much of its speed it leaves with, and the most it turns in the four
/// ticks that follow.
fn first_bounce(
    hull: &Hull,
    ground: fn(VoxelCoordinate) -> Surface,
    speed: f64,
    at: [f64; 3],
) -> (f64, f64) {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, ground);
    add(
        &mut world,
        SHIP,
        hull,
        BodyKind::Dynamic,
        resting(at, [0.0, -speed, 0.0]),
    );
    let (mut hit, mut rebound, mut turned, mut since): (f64, f64, f64, Option<usize>) =
        (0.0, 0.0, 0.0, None);
    for _ in 0..150 {
        let was = velocity(&world, SHIP)[1];
        world.step();
        let now = velocity(&world, SHIP)[1];
        // The tick of the hit is the one in which a body going down is going up by more than the pull gives.
        if since.is_none() && was < 0.0 && now > was + 0.5 {
            hit = was;
            since = Some(0);
        }
        if let Some(ticks) = since {
            if ticks < 4 {
                turned = turned.max(turn(&world, SHIP));
            }
            rebound = rebound.max(now);
            since = Some(ticks + 1);
        }
    }
    assert!(hit < 0.0, "it never hit");
    (rebound / -hit, turned)
}

const AT: [f64; 3] = [4.0, 0.3, 8.0];

fn cube() -> Hull {
    Hull::default().with([0, 0, 0], [2, 2, 2], Surface::ORDINARY)
}

fn cube_of(surface: Surface) -> Hull {
    Hull::default().with([0, 0, 0], [2, 2, 2], surface)
}

fn flat_plate() -> Hull {
    Hull::default().with([0, 0, 0], [8, 1, 8], Surface::ORDINARY)
}

fn plate_on_legs() -> Hull {
    Hull::default()
        .with([0, 2, 0], [6, 3, 6], Surface::ORDINARY)
        .with([0, 0, 0], [1, 2, 1], Surface::ORDINARY)
        .with([5, 0, 0], [6, 2, 1], Surface::ORDINARY)
        .with([0, 0, 5], [1, 2, 6], Surface::ORDINARY)
        .with([5, 0, 5], [6, 2, 6], Surface::ORDINARY)
}

#[track_caller]
fn assert_bounced_by(ratio: f64, restitution: f64) {
    // (A little less than the restitution at low speeds: the pull takes some of the speed off in the piece of the hit.)
    assert!(
        (restitution - 0.05..=restitution + 0.02).contains(&ratio),
        "left with {ratio} of its speed, where the restitution is {restitution}"
    );
}

#[test]
fn a_body_of_blocks_that_bounce_leaves_the_ground_with_their_restitution_of_its_speed_and_does_not_turn()
 {
    for (hull, name) in [
        (|e| cube_of(bouncy(e)), "a cube"),
        (
            |e| Hull::default().with([0, 0, 0], [8, 1, 8], bouncy(e)),
            "a flat plate",
        ),
        (
            |e| {
                let legs = bouncy(e);
                Hull::default()
                    .with([0, 2, 0], [6, 3, 6], legs)
                    .with([0, 0, 0], [1, 2, 1], legs)
                    .with([5, 0, 0], [6, 2, 1], legs)
                    .with([0, 0, 5], [1, 2, 6], legs)
                    .with([5, 0, 5], [6, 2, 6], legs)
            },
            "a plate on four legs",
        ),
    ] as [(fn(u16) -> Hull, &str); 3]
    {
        for restitution in [300, 600, 900] {
            for speed in [5.0, 20.0, 60.0] {
                let (ratio, turned) =
                    first_bounce(&hull(restitution), plain, speed, [3.0, 0.3, 8.0]);
                assert_bounced_by(ratio, f64::from(restitution) / 1000.0);
                assert!(
                    turned < 0.01,
                    "{name}, {restitution}, {speed}: turned at {turned}"
                );
            }
        }
    }
}

#[test]
fn blocks_that_do_not_bounce_do_not() {
    let (ratio, _) = first_bounce(&cube(), plain, 20.0, AT);
    assert!(ratio < 0.01, "{ratio}");
}

#[test]
fn the_ground_alone_can_bounce_a_body_and_so_can_the_body_alone_and_the_greater_of_two_counts() {
    // Ground only.
    let (ratio, _) = first_bounce(&cube(), springy, 20.0, AT);
    assert_bounced_by(ratio, 0.6);
    // Body only.
    let (ratio, _) = first_bounce(&cube_of(bouncy(600)), plain, 20.0, AT);
    assert_bounced_by(ratio, 0.6);
    // Both: the greater, not the product.
    let (ratio, _) = first_bounce(&cube_of(bouncy(300)), springy, 20.0, AT);
    assert_bounced_by(ratio, 0.6);
    let (ratio, _) = first_bounce(&cube_of(bouncy(900)), springy, 20.0, AT);
    assert_bounced_by(ratio, 0.9);
}

#[test]
fn a_restitution_over_the_whole_of_the_speed_is_taken_as_the_whole_of_it() {
    let (ratio, _) = first_bounce(&cube_of(bouncy(3000)), plain, 20.0, AT);
    assert!((0.93..=1.02).contains(&ratio), "{ratio}");
}

#[test]
fn a_restitution_over_the_whole_is_cut_before_the_places_of_a_contact_are_averaged() {
    // Half the places with 3,000 are half the places with 1,000: a half, and not the whole that the average of 3,000 and none would be cut to.
    fn over(voxel: VoxelCoordinate) -> Surface {
        if voxel.x().rem_euclid(16) < 8 {
            bouncy(3000)
        } else {
            Surface::ORDINARY
        }
    }
    let (ratio, _) = first_bounce(&flat_plate(), over, 20.0, [4.0, 0.3, 8.0]);
    assert!((ratio - 0.5).abs() < 0.07, "{ratio}");
}

#[test]
fn a_contact_that_is_half_on_blocks_that_bounce_bounces_by_half_of_theirs() {
    // A flat plate of 8 across at x from 4 to 12 over ground of which x under 8 (of each 16) bounces by 0.8: half the places, so 0.4.
    let (ratio, turned) = first_bounce(&flat_plate(), half_springy, 20.0, [4.0, 0.3, 8.0]);
    assert!((ratio - 0.4).abs() < 0.07, "{ratio}");
    // (The impulse is at the middle of the contact, which the half that bounces and the half that does not weigh alike, so a plate that lands flat still does not turn much.)
    assert!(turned < 0.3, "{turned}");
}

#[test]
fn a_slow_touch_does_not_bounce() {
    let (ratio, _) = {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, springy);
        add(
            &mut world,
            SHIP,
            &cube(),
            BodyKind::Dynamic,
            resting([4.0, 0.0, 8.0], [0.0, -0.5, 0.0]),
        );
        let mut highest: f64 = 0.0;
        for _ in 0..40 {
            world.step();
            highest = highest.max(velocity(&world, SHIP)[1]);
        }
        (highest, 0.0)
    };
    assert!(ratio < 0.05, "a speed of 0.5 came back at {ratio}");
}

#[test]
fn two_bodies_that_meet_part_with_the_restitution_of_their_closing_speed_and_keep_their_momentum() {
    let airless = BodySettings {
        gravity: [0.0; 3],
        ..settings()
    };
    for restitution in [500, 1000] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, airless);
        let light = Hull::default().with([0, 0, 0], [2, 2, 2], bouncy(restitution));
        let heavy = Hull::default().with([0, 0, 0], [4, 4, 4], Surface::ORDINARY);
        // (Their middles are in a line along x, so that the hit is not off to one side, which turns both.)
        add(
            &mut world,
            SHIP,
            &light,
            BodyKind::Dynamic,
            resting([0.0, 20.0, 0.0], [30.0, 0.0, 0.0]),
        );
        add(
            &mut world,
            GROUND,
            &heavy,
            BodyKind::Dynamic,
            resting([10.0, 19.0, -1.0], [-10.0, 0.0, 0.0]),
        );
        let masses = [light.kilograms(), heavy.kilograms()];
        let momentum = |world: &BodyWorld| {
            masses[0] * velocity(world, SHIP)[0] + masses[1] * velocity(world, GROUND)[0]
        };
        let before = momentum(&world);
        let mut separation: f64 = 0.0;
        for _ in 0..80 {
            world.step();
            separation = separation.max(velocity(&world, GROUND)[0] - velocity(&world, SHIP)[0]);
        }
        let wanted = 40.0 * f64::from(restitution) / 1000.0;
        assert!(
            (separation - wanted).abs() < 0.03 * wanted,
            "{restitution}: parted at {separation}, wanted {wanted}"
        );
        assert!(
            (momentum(&world) - before).abs() < 1e-6 * before.abs(),
            "momentum {before} became {}",
            momentum(&world)
        );
        assert!(turn(&world, SHIP) < 0.01 && turn(&world, GROUND) < 0.01);
    }
}

#[test]
fn a_ground_that_is_a_body_bounces_a_ship_too() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    let floor = Hull::default().with([0, 0, 0], [32, 1, 8], bouncy(700));
    add(
        &mut world,
        GROUND,
        &floor,
        BodyKind::Fixed,
        resting([-4.0, -1.0, -2.0], [0.0; 3]),
    );
    add(
        &mut world,
        SHIP,
        &cube(),
        BodyKind::Dynamic,
        resting([4.0, 0.3, 1.0], [0.0, -20.0, 0.0]),
    );
    let mut highest: f64 = 0.0;
    for _ in 0..30 {
        world.step();
        highest = highest.max(velocity(&world, SHIP)[1]);
    }
    assert_bounced_by(highest / 20.3, 0.7);
}

#[test]
fn bodies_that_come_to_rest_on_ground_that_bounces_do_sleep_and_in_the_place_they_would_without() {
    let mut heights = Vec::new();
    for ground in [plain as fn(VoxelCoordinate) -> Surface, springy] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, ground);
        for number in 0..5_u64 {
            let hull = Hull::default().with([0, 0, 0], [1, 1, 1], bouncy(900));
            add(
                &mut world,
                BodyId(number + 1),
                &hull,
                BodyKind::Dynamic,
                resting([4.0, 0.3 + number as f64 * 1.001, 8.0], [0.0; 3]),
            );
        }
        run(&mut world, 200);
        assert!(
            (1..=5).all(|number| world.is_asleep(BodyId(number))),
            "the stack is not asleep"
        );
        heights.push(
            (1..=5)
                .map(|number| world.state(BodyId(number)).unwrap().position.in_voxels()[1])
                .collect::<Vec<_>>(),
        );
    }
    for (with, without) in heights[1].iter().zip(&heights[0]) {
        assert!((with - without).abs() < 0.01, "{heights:?}");
    }
}

#[test]
fn a_body_that_lands_on_a_corner_never_comes_away_with_more_energy_than_it_had() {
    for restitution in [600, 1000] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, plain);
        let hull = cube_of(bouncy(restitution));
        let mass = hull.kilograms();
        // A cube of 2, turned a third of a radian about x and z, so that one corner comes down first.
        let (half, axis) = (0.17_f64, [1.0, 0.0, 1.0]);
        let (sine, cosine) = (libm::sin(half), libm::cos(half));
        let norm = 2.0_f64.sqrt();
        let state = physics::BodyState {
            position: voxel_space::WorldPosition::from_voxels([4.0, 2.0, 8.0]),
            orientation: voxel_space::Orientation::from_components([
                axis[0] / norm * sine,
                0.0,
                axis[2] / norm * sine,
                cosine,
            ])
            .unwrap(),
            linear_velocity: [0.0, -15.0, 0.0],
            angular_velocity: [0.0; 3],
        };
        world.add_body(SHIP, state, BodyKind::Dynamic).unwrap();
        world
            .set_brick(SHIP, BrickCoordinate::ORIGIN, &mut hull.clone())
            .unwrap();
        world.set_mass(SHIP, hull.mass()).unwrap();
        // Energy the cube has: the motion of its centre, its turning (as a cube of 2: inertia mass * 8 / 12 about any axis), and its height, which is measured by the lowest of
        // its centre.
        let energy = |world: &BodyWorld| {
            let state = world.state(SHIP).unwrap();
            let [x, y, z, w] = state.orientation.components();
            // The centre is (1, 1, 1) from the origin, turned.
            let centre_height = state.position.in_voxels()[1]
                + (2.0 * (x * y + z * w) + 1.0 - 2.0 * (x * x + z * z) + 2.0 * (y * z - x * w));
            let linear: f64 = state.linear_velocity.iter().map(|part| part * part).sum();
            let angular: f64 = state.angular_velocity.iter().map(|part| part * part).sum();
            0.5 * mass * linear
                + 0.5 * (mass * 8.0 / 12.0) * angular
                + mass * GRAVITY * centre_height
        };
        let start = energy(&world);
        for tick in 0..200 {
            world.step();
            let now = energy(&world);
            assert!(
                now <= start * 1.05,
                "restitution {restitution}, tick {tick}: {now} against {start}"
            );
        }
    }
}

#[test]
fn the_same_calls_with_bounce_give_the_same_bits_on_every_machine() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, half_springy);
    add(
        &mut world,
        SHIP,
        &plate_on_legs(),
        BodyKind::Dynamic,
        resting([6.0, 1.0, 8.0], [3.0, -18.0, 1.0]),
    );
    add(
        &mut world,
        BodyId(2),
        &cube_of(bouncy(900)),
        BodyKind::Dynamic,
        resting([4.5, 14.0, 8.5], [0.0, -2.0, 0.0]),
    );
    run(&mut world, 200);
    assert_eq!(world.state_hash(), PINNED);
}

const PINNED: u64 = 13_368_776_492_141_211_060;
