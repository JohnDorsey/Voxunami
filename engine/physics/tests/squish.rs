//! Voxels that give way (`Surface::squish`, `bodies/squish.rs`; the plan, and the numbers a probe found, in `docs/specs/squishy-blocks-spec.md`).
//!
//! The pull is 5 voxels a second a second and a voxel of a hull weighs 1,000, so a cube 2 voxels high puts 10,000 newtons, the load a sag is stated for, on each face it rests on.

mod surface_bodies;

use physics::{BodyId, BodyKind, BodySettings, BodyWorld, Squish, Surface};
use surface_bodies::{GRAVITY, Hull, SHIP, add, make_ground, plain, resting, run, settings};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

const SPONGE: Squish = Squish {
    depth: 500,
    sag: 130,
    damping: 1500,
    tilt_damping: 0,
};
const RUBBER: Squish = Squish {
    depth: 500,
    sag: 130,
    damping: 500,
    tilt_damping: 0,
};
const WATERBED: Squish = Squish {
    depth: 500,
    sag: 200,
    damping: 80,
    tilt_damping: 50,
};

fn giving(squish: Squish) -> Surface {
    Surface {
        squish,
        ..Surface::ORDINARY
    }
}

fn sponge(_: VoxelCoordinate) -> Surface {
    giving(SPONGE)
}

fn rubber(_: VoxelCoordinate) -> Surface {
    giving(RUBBER)
}

fn waterbed(_: VoxelCoordinate) -> Surface {
    giving(WATERBED)
}

/// Rubber four times as firm.
fn firm_rubber(_: VoxelCoordinate) -> Surface {
    giving(Squish { sag: 35, ..RUBBER })
}

/// Rubber west of x = 8, hard from there on.
fn half_rubber(voxel: VoxelCoordinate) -> Surface {
    if voxel.x() < 8 {
        giving(RUBBER)
    } else {
        Surface::ORDINARY
    }
}

type Ground = fn(VoxelCoordinate) -> Surface;

/// A box of hard voxels, `wide` along x and z.
fn block(wide: i128, high: i128) -> Hull {
    Hull::default().with([0, 0, 0], [wide, high, wide], Surface::ORDINARY)
}

/// Where a place of a body is in the world.
fn place(world: &BodyWorld, id: BodyId, local: [f64; 3]) -> [f64; 3] {
    let state = world.state(id).unwrap();
    let at = state.position.in_voxels();
    let [x, y, z, w] = state.orientation.components();
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let first = cross([x, y, z], local);
    let second = cross([x, y, z], first);
    [0, 1, 2].map(|i| at[i] + local[i] + 2.0 * (w * first[i] + second[i]))
}

fn fastest(world: &BodyWorld, id: BodyId) -> f64 {
    let state = world.state(id).unwrap();
    state
        .linear_velocity
        .iter()
        .chain(&state.angular_velocity)
        .fold(0.0, |most: f64, part| most.max(part.abs()))
}

fn on(ground: Ground, hull: &Hull, position: [f64; 3], velocity: [f64; 3]) -> BodyWorld {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, ground);
    add(
        &mut world,
        SHIP,
        hull,
        BodyKind::Dynamic,
        resting(position, velocity),
    );
    world
}

/// How deep the middle of the bottom of a box `wide` voxels across ends up, set down on the ground and left half a minute.
fn rests_at(ground: Ground, wide: i128, high: i128) -> f64 {
    let mut world = on(ground, &block(wide, high), [4.0, 0.0, 8.0], [0.0; 3]);
    run(&mut world, 600);
    assert!(
        fastest(&world, SHIP) < 0.01,
        "still moving at {}",
        fastest(&world, SHIP)
    );
    let half = wide as f64 / 2.0;
    -place(&world, SHIP, [half, 0.0, half])[1]
}

#[track_caller]
fn assert_near(found: f64, wanted: f64, part: f64, what: &str) {
    assert!(
        (found - wanted).abs() <= wanted * part,
        "{what}: {found:.4}, where {wanted:.4} is wanted within {:.0}%",
        part * 100.0
    );
}

#[test]
fn a_cube_sinks_by_the_sag_of_what_it_rests_on() {
    for (ground, sag, name) in [
        (sponge as Ground, 0.13, "sponge"),
        (rubber as Ground, 0.13, "rubber"),
        (waterbed as Ground, 0.20, "waterbed"),
    ] {
        assert_near(rests_at(ground, 2, 2), sag, 0.07, name);
    }
}

#[test]
fn more_weight_sinks_further_in_proportion_until_the_depth_of_the_block() {
    // Six across, so that the tallest does not topple.
    assert_near(rests_at(rubber, 6, 2), 0.13, 0.07, "10,000 newtons a face");
    assert_near(rests_at(rubber, 6, 4), 0.26, 0.07, "twice that");
    // Four times is 0.52, past the half voxel that the block gives.
    assert_near(rests_at(rubber, 6, 8), 0.50, 0.05, "four times: solid");
}

#[test]
fn a_ship_sinks_into_another_ships_soft_blocks_and_a_soft_ship_gives_way_on_hard_ground() {
    for soft_is_on_top in [false, true] {
        let skin = |soft: bool| {
            if soft {
                giving(RUBBER)
            } else {
                Surface::ORDINARY
            }
        };
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, plain);
        let base = Hull::default().with([0, 0, 0], [6, 2, 6], skin(!soft_is_on_top));
        let top = Hull::default().with([0, 0, 0], [2, 2, 2], skin(soft_is_on_top));
        add(
            &mut world,
            BodyId(2),
            &base,
            BodyKind::Dynamic,
            resting([2.0, 0.0, 6.0], [0.0; 3]),
        );
        add(
            &mut world,
            SHIP,
            &top,
            BodyKind::Dynamic,
            resting([4.0, 2.0, 8.0], [0.0; 3]),
        );
        run(&mut world, 600);
        let sunk =
            place(&world, BodyId(2), [3.0, 2.0, 3.0])[1] - place(&world, SHIP, [1.0, 0.0, 1.0])[1];
        // (A soft base also gives way to the ground, by its own weight and the cube's.)
        assert_near(
            sunk,
            0.13,
            0.1,
            if soft_is_on_top {
                "soft top"
            } else {
                "soft base"
            },
        );
    }
}

#[test]
fn what_is_stacked_on_a_ship_presses_it_into_soft_ground_too() {
    // A block of 288 t on a sheet of 36 t: 45,000 newtons on each of 36 faces.
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, firm_rubber);
    let sheet = Hull::default().with([0, 0, 0], [6, 1, 6], Surface::ORDINARY);
    let load = Hull::default().with([0, 0, 0], [6, 8, 6], Surface::ORDINARY);
    add(
        &mut world,
        SHIP,
        &sheet,
        BodyKind::Dynamic,
        resting([4.0, 0.0, 8.0], [0.0; 3]),
    );
    add(
        &mut world,
        BodyId(2),
        &load,
        BodyKind::Dynamic,
        resting([4.0, 1.0, 8.0], [0.0; 3]),
    );
    run(&mut world, 600);
    let depth = -place(&world, SHIP, [3.0, 0.0, 3.0])[1];
    assert_near(depth, 4.5 * 0.035, 0.1, "the sheet under its load");
}

#[test]
fn a_pad_with_no_damping_never_gives_back_more_than_it_was_given() {
    for (damping, from) in [(0, 1.0), (20, 3.0)] {
        fn bare(_: VoxelCoordinate) -> Surface {
            giving(Squish {
                damping: 0,
                sag: 90,
                ..RUBBER
            })
        }
        fn slight(_: VoxelCoordinate) -> Surface {
            giving(Squish {
                damping: 20,
                sag: 90,
                ..RUBBER
            })
        }
        let ground: Ground = if damping == 0 { bare } else { slight };
        let mut world = on(ground, &block(2, 2), [4.0, from, 8.0], [0.0; 3]);
        let mut highest: f64 = 0.0;
        for tick in 0..1200 {
            world.step();
            if tick > 40 {
                highest = highest.max(world.state(SHIP).unwrap().position.in_voxels()[1]);
            }
        }
        assert!(
            highest > 0.0,
            "damping {damping}: it never came back out of the pad"
        );
        assert!(
            highest <= from * 1.02,
            "damping {damping}: let go at {from}, it was later at {highest}"
        );
    }
}

/// The hardest push of a cube that lands from a voxel up, in times its weight, taken over a tick.
fn hardest_push(ground: Ground) -> f64 {
    let mut world = on(ground, &block(2, 2), [4.0, 1.0, 8.0], [0.0; 3]);
    let mut hardest: f64 = 0.0;
    for _ in 0..100 {
        let before = world.state(SHIP).unwrap().linear_velocity[1];
        world.step();
        let after = world.state(SHIP).unwrap().linear_velocity[1];
        hardest = hardest.max((after - before) / (0.05 * GRAVITY) + 1.0);
    }
    hardest
}

#[test]
fn a_landing_on_sponge_or_rubber_is_softer_than_on_hard_ground() {
    // Hard ground stops it within a tick. Sponge pushes hardest as it is struck, by its damping; rubber less. (A waterbed is not asked: from this high a cube goes to
    // the bottom of its half voxel, and lands there.)
    let hard = hardest_push(plain);
    assert!(hard > 12.0, "hard ground: {hard:.2} times the weight");
    let sponge = hardest_push(sponge);
    assert!(sponge < 7.0, "sponge: {sponge:.2} times the weight");
    let rubber = hardest_push(rubber);
    assert!(rubber < 4.5, "rubber: {rubber:.2} times the weight");
}

/// How many times a slab that is set rocking changes the way it turns, in ten seconds.
fn rocks(ground: Ground, sag: f64) -> usize {
    let slab = Hull::default().with([0, 0, 0], [6, 2, 2], Surface::ORDINARY);
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, ground);
    let mut state = resting([4.0, -sag, 8.0], [0.0; 3]);
    state.angular_velocity = [0.0, 0.0, 0.25];
    add(&mut world, SHIP, &slab, BodyKind::Dynamic, state);
    let (mut changes, mut way) = (0, 1.0);
    for _ in 0..200 {
        world.step();
        let turning = world.state(SHIP).unwrap().angular_velocity[2];
        if turning * way < -0.01 * 0.25 {
            changes += 1;
            way = -way;
        }
    }
    changes
}

#[test]
fn a_waterbed_lets_a_ship_rock_and_a_sponge_does_not() {
    let (waterbed, sponge) = (rocks(waterbed, 0.2), rocks(sponge, 0.13));
    assert!(sponge <= 1, "on sponge it turned back {sponge} times");
    assert!(
        waterbed >= 6,
        "on a waterbed it turned back only {waterbed} times"
    );
}

#[test]
fn a_ship_slides_to_a_stop_on_soft_ground() {
    for (ground, name) in [(sponge as Ground, "sponge"), (rubber as Ground, "rubber")] {
        let mut world = on(ground, &block(2, 2), [4.0, 0.0, 8.0], [3.0, 0.0, 0.0]);
        // (It rocks for some seconds after it has stopped sliding.)
        run(&mut world, 300);
        let slid = world.state(SHIP).unwrap().position.in_voxels()[0] - 4.0;
        assert!((0.6..2.0).contains(&slid), "{name}: slid {slid:.3}");
        assert!(fastest(&world, SHIP) < 0.01, "{name}: did not stop");
    }
}

#[test]
fn a_ship_holds_on_a_slope_of_soft_ground() {
    // 20 degrees: the pull leans along x.
    let (along, down) = (0.342_020_143_325_668_7, 0.939_692_620_785_908_4);
    for (ground, name) in [(sponge as Ground, "sponge"), (rubber as Ground, "rubber")] {
        let mut world = BodyWorld::new(
            BrickCoordinate::ORIGIN,
            BodySettings {
                gravity: [GRAVITY * along, -GRAVITY * down, 0.0],
                ..settings()
            },
        );
        make_ground(&mut world, ground);
        let plate = Hull::default().with([0, 0, 0], [4, 1, 4], Surface::ORDINARY);
        add(
            &mut world,
            SHIP,
            &plate,
            BodyKind::Dynamic,
            resting([4.0, 0.0, 8.0], [0.0; 3]),
        );
        run(&mut world, 100);
        let early = place(&world, SHIP, [2.0, 0.0, 2.0])[0];
        run(&mut world, 200);
        let crept = place(&world, SHIP, [2.0, 0.0, 2.0])[0] - early;
        assert!(crept.abs() < 0.1, "{name}: crept {crept:.3} in ten seconds");
    }
}

#[test]
fn a_ship_with_one_end_on_soft_ground_and_one_on_hard_leans_into_the_soft_and_settles() {
    let slab = Hull::default().with([0, 0, 0], [8, 1, 2], Surface::ORDINARY);
    let mut world = on(half_rubber, &slab, [4.0, 0.0, 8.0], [0.0; 3]);
    run(&mut world, 600);
    let soft_end = -place(&world, SHIP, [0.0, 0.0, 1.0])[1];
    let hard_end = -place(&world, SHIP, [8.0, 0.0, 1.0])[1];
    assert!((0.03..0.15).contains(&soft_end), "soft end {soft_end:.4}");
    assert!(hard_end.abs() < 0.01, "hard end {hard_end:.4}");
    assert!(fastest(&world, SHIP) < 0.01, "still moving");
}

/// How deep the two edges of a tray 4 by 4 end up that has a wall `high` along one of them: the edge under the wall, and the other.
fn tray_rests(high: i128) -> (f64, f64) {
    let tray = Hull::default()
        .with([0, 0, 0], [4, 1, 4], Surface::ORDINARY)
        .with([0, 1, 0], [1, 1 + high, 4], Surface::ORDINARY);
    let mut world = on(rubber, &tray, [4.0, 0.0, 8.0], [0.0; 3]);
    run(&mut world, 600);
    assert!(fastest(&world, SHIP) < 0.01, "wall {high}: still moving");
    (
        -place(&world, SHIP, [0.0, 0.0, 2.0])[1],
        -place(&world, SHIP, [4.0, 0.0, 2.0])[1],
    )
}

#[test]
fn a_ship_that_rests_tilted_is_held_over_all_it_covers() {
    // Springs spread over the 16 faces, each 76,900 newtons a voxel. With a wall 2 high the tray weighs 24 t, half a voxel to the wall's side of the middle: the springs
    // are 0.098 in on the whole, and the tilt that their spread holds that with makes it 0.18 under the wall and 0.015 at the other edge.
    let (heavy, light) = tray_rests(2);
    assert_near(heavy, 0.179, 0.08, "under a low wall");
    assert!((light - 0.015).abs() < 0.012, "the other edge: {light:.4}");
}

#[test]
fn a_ship_tilted_so_far_that_one_edge_is_out_is_held_by_what_is_still_in() {
    // A wall 4 high: 32 t, three quarters of a voxel off the middle, and more as it leans. The tray is 0.32 in under the wall and comes out of the ground 3.2 voxels
    // along: a wedge whose springs give the 160,000 newtons a third of the way along it.
    let (heavy, light) = tray_rests(4);
    assert_near(heavy, 0.322, 0.08, "under a high wall");
    assert!(
        (-0.12..-0.04).contains(&light),
        "the other edge: {light:.4}"
    );
}

/// How deep each of the four bottom corners of a box `wide` across ends up, set down with its first corner at (x, z).
fn corners_at_rest(wide: i128, x: f64, z: f64) -> [f64; 4] {
    let mut world = on(rubber, &block(wide, 4), [x, 0.02, z], [0.0; 3]);
    run(&mut world, 600);
    let w = wide as f64;
    [[0.0, 0.0], [w, 0.0], [0.0, w], [w, w]].map(|[x, z]| -place(&world, SHIP, [x, 0.0, z])[1])
}

#[test]
fn a_ship_that_lies_across_the_seams_of_the_ground_rests_level() {
    // The ground is made in bricks of 32, and the solver adds contact points along the seam between two: one voxel in from a side, the springs must not gather there.
    for (x, z, what) in [
        (4.0, 8.0, "inside one brick"),
        (4.0, -1.0, "across a seam along x"),
        (31.0, 8.0, "across a seam along z"),
        (31.0, -1.0, "across both"),
    ] {
        for corner in corners_at_rest(4, x, z) {
            assert_near(corner, 0.26, 0.07, what);
        }
    }
}

#[test]
fn a_block_that_gives_way_does_not_bounce_as_well() {
    fn bouncy_rubber(_: VoxelCoordinate) -> Surface {
        Surface {
            restitution: 900,
            ..giving(RUBBER)
        }
    }
    let hash = |ground: Ground| {
        let mut world = on(ground, &block(2, 2), [4.0, 2.0, 8.0], [0.0; 3]);
        run(&mut world, 100);
        world.state_hash()
    };
    assert_eq!(hash(bouncy_rubber), hash(rubber));
}

#[test]
fn a_soft_scene_is_the_same_every_time_and_on_every_machine() {
    let scene = || {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, half_rubber);
        add(
            &mut world,
            BodyId(1),
            &block(2, 2),
            BodyKind::Dynamic,
            resting([2.0, 1.0, 4.0], [3.0, 0.0, 0.5]),
        );
        add(
            &mut world,
            BodyId(2),
            &Hull::default().with([0, 0, 0], [3, 1, 3], giving(WATERBED)),
            BodyKind::Dynamic,
            resting([7.0, 0.5, 10.0], [0.0; 3]),
        );
        let mut spinning = resting([7.2, 3.0, 10.3], [0.0; 3]);
        spinning.angular_velocity = [0.3, 0.5, 0.2];
        add(
            &mut world,
            BodyId(3),
            &block(2, 1),
            BodyKind::Dynamic,
            spinning,
        );
        run(&mut world, 200);
        world.state_hash()
    };
    assert_eq!(scene(), scene());
    assert_eq!(scene(), 13_795_743_012_071_966_553);
}
