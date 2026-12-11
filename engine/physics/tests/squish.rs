//! Voxels that give way (`Surface::squish`, `bodies/squish.rs`; the plan, and the numbers a probe found, in `docs/specs/squishy-blocks-spec.md`).
//!
//! The pull is 5 voxels a second a second and a voxel of a hull weighs 1,000, so a cube 2 voxels high puts 10,000 newtons, the load a sag is stated for, on each face it rests on.

mod surface_bodies;

use physics::{
    BodyId, BodyKind, BodySettings, BodyWorld, ContactGhost, CouplingId, CouplingOptions,
    PivotPair, Side, Squish, Surface,
};
use surface_bodies::{GRAVITY, Hull, SHIP, add, make_ground, plain, resting, run, settings};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

const SPONGE: Squish = Squish {
    depth: 500,
    sag: 130,
    damping: 1500,
    tilt_damping: 0,
    ..Squish::NONE
};
const RUBBER: Squish = Squish {
    depth: 500,
    sag: 130,
    damping: 500,
    tilt_damping: 0,
    ..Squish::NONE
};
const WATERBED: Squish = Squish {
    depth: 800,
    sag: 200,
    damping: 80,
    tilt_damping: 50,
    ..Squish::NONE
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
fn a_cube_dropped_on_a_waterbed_comes_to_rest_level_at_its_sag() {
    // From a voxel up it goes to the bottom and tips a little on the way back. It came to rest two degrees off level: once it leaned, all its springs were gathered
    // into one at its middle (`bodies/squish.rs`, `gather`).
    let mut world = on(waterbed, &block(2, 2), [4.0, 1.0, 8.0], [0.0; 3]);
    run(&mut world, 1200);
    for corner in [[0.0, 0.0], [2.0, 0.0], [0.0, 2.0], [2.0, 2.0]] {
        let depth = -place(&world, SHIP, [corner[0], 0.0, corner[1]])[1];
        assert_near(depth, 0.20, 0.02, &format!("the corner at {corner:?}"));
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
    // Hard ground stops it within a tick. Sponge pushes hardest as it is struck, by its damping; rubber less, and a waterbed, which is deep enough not to be struck
    // at its bottom from this high.
    let hard = hardest_push(plain);
    assert!(hard > 12.0, "hard ground: {hard:.2} times the weight");
    let sponge = hardest_push(sponge);
    assert!(sponge < 7.0, "sponge: {sponge:.2} times the weight");
    let rubber = hardest_push(rubber);
    assert!(rubber < 4.5, "rubber: {rubber:.2} times the weight");
    let waterbed = hardest_push(waterbed);
    assert!(waterbed < 4.5, "a waterbed: {waterbed:.2} times the weight");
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

/// Rubber but for the 2 by 2 under the middle of a box 6 across at (4, 8).
fn hard_in_the_middle(voxel: VoxelCoordinate) -> Surface {
    if (6..8).contains(&voxel.x()) && (10..12).contains(&voxel.z()) {
        Surface::ORDINARY
    } else {
        giving(RUBBER)
    }
}

/// Rubber but for one voxel under the middle.
fn one_hard_voxel(voxel: VoxelCoordinate) -> Surface {
    if voxel.x() == 6 && voxel.z() == 10 {
        Surface::ORDINARY
    } else {
        giving(RUBBER)
    }
}

/// Rubber but for a strip a voxel wide that goes under the middle, along z.
fn hard_strip(voxel: VoxelCoordinate) -> Surface {
    if voxel.x() == 6 {
        Surface::ORDINARY
    } else {
        giving(RUBBER)
    }
}

#[test]
fn a_hard_block_under_the_middle_of_a_ship_holds_it_up_out_of_soft_ground() {
    // The corners of the ship, where the solver puts its contact points, are all over rubber.
    for (ground, what) in [
        (hard_in_the_middle as Ground, "2 by 2 in the middle"),
        (one_hard_voxel, "one voxel"),
        (hard_strip, "a strip across"),
    ] {
        for from in [0.0, 1.0] {
            let mut world = on(ground, &block(6, 4), [4.0, from, 8.0], [0.0; 3]);
            run(&mut world, 600);
            let middle = -place(&world, SHIP, [2.5, 0.0, 2.5])[1];
            assert!(
                middle < 0.02,
                "{what}, from {from}: {middle:.4} into the hard block"
            );
            assert!(
                fastest(&world, SHIP) < 0.01,
                "{what}, from {from}: still moving"
            );
        }
    }
}

#[test]
fn a_ship_that_is_heavier_to_one_side_of_a_hard_block_rests_level_and_still() {
    // A tray 6 across with a wall 6 high along its west edge, whose middle is west of the hard 2 by 2. A real one would lean into the rubber on that side; this one is
    // held as on hard ground (`surfaces.rs`), which is wrong but quiet. What was tried to make it lean rocked for ever.
    let tray = Hull::default()
        .with([0, 0, 0], [6, 1, 6], Surface::ORDINARY)
        .with([0, 1, 0], [1, 7, 6], Surface::ORDINARY);
    let mut world = on(hard_in_the_middle, &tray, [4.0, 0.0, 8.0], [0.0; 3]);
    run(&mut world, 600);
    for x in [0.0, 2.0, 6.0] {
        let depth = -place(&world, SHIP, [x, 0.0, 3.0])[1];
        assert!(depth.abs() < 0.02, "at {x}: {depth:.4}");
    }
    assert!(fastest(&world, SHIP) < 0.01, "still moving");
}

#[test]
fn a_ship_that_slides_off_soft_ground_over_a_hard_block_is_not_thrown() {
    // It is a quarter of a voxel into the rubber when the block comes under it, and is lifted out onto it.
    fn hard_further_on(voxel: VoxelCoordinate) -> Surface {
        if (12..14).contains(&voxel.x()) && (10..12).contains(&voxel.z()) {
            Surface::ORDINARY
        } else {
            giving(RUBBER)
        }
    }
    let mut world = on(
        hard_further_on,
        &block(6, 4),
        [2.0, -0.26, 8.0],
        [5.0, 0.0, 0.0],
    );
    let (mut highest, mut fastest_up): (f64, f64) = (f64::MIN, 0.0);
    for _ in 0..200 {
        world.step();
        highest = highest.max(place(&world, SHIP, [3.0, 0.0, 3.0])[1]);
        fastest_up = fastest_up.max(world.state(SHIP).unwrap().linear_velocity[1]);
    }
    assert!(highest < 0.3, "it rose to {highest:.3}");
    assert!(fastest_up < 2.0, "it went up at {fastest_up:.2}");
    assert!(fastest(&world, SHIP) < 0.01, "still moving");
}

#[test]
fn a_soft_ship_rests_on_the_hard_blocks_under_its_middle() {
    // The same the other way about: the ground is hard and the ship's bottom is rubber but for the 2 by 2 in its middle.
    let ship = Hull::default()
        .with([0, 0, 0], [6, 4, 6], giving(RUBBER))
        .with([2, 0, 2], [4, 1, 4], Surface::ORDINARY);
    let mut world = on(plain, &ship, [4.0, 0.0, 8.0], [0.0; 3]);
    run(&mut world, 600);
    let middle = -place(&world, SHIP, [3.0, 0.0, 3.0])[1];
    assert!(middle < 0.02, "{middle:.4} into the ground");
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

/// How deep the middle of the bottom of a box is when it falls asleep, set down on the ground: it must do so within two minutes.
fn sleeps_at(ground: Ground, wide: i128, high: i128) -> f64 {
    let mut world = on(ground, &block(wide, high), [4.0, 0.0, 8.0], [0.0; 3]);
    for _ in 0..2400 {
        world.step();
        if world.is_asleep(SHIP) {
            let half = wide as f64 / 2.0;
            return -place(&world, SHIP, [half, 0.0, half])[1];
        }
    }
    panic!("not asleep after two minutes");
}

#[test]
fn a_ship_does_not_fall_asleep_while_it_still_creeps_on_a_spring() {
    // So damped that it takes seconds to come the last of the way, slowly enough for Rapier's own rule to call it still when a quarter of it is left.
    fn treacle(_: VoxelCoordinate) -> Surface {
        giving(Squish {
            sag: 300,
            damping: 4000,
            ..SPONGE
        })
    }
    assert_near(
        sleeps_at(treacle, 2, 2),
        0.30,
        0.04,
        "on a very damped block",
    );
    assert_near(sleeps_at(sponge, 6, 4), 0.26, 0.02, "a hull on sponge");
    assert_near(
        sleeps_at(waterbed, 6, 4),
        0.40,
        0.02,
        "a hull on a waterbed",
    );
}

/// How deep a cube is in a sheet of rubber that is in another world, the two meeting through a contact ghost that is made again every `remade` ticks (0: never): the least
/// and the most of the last two and a half seconds of ten.
fn in_the_rubber_of_another_world(remade: usize) -> (f64, f64) {
    const SHEET: BodyId = BodyId(2);
    let sheet = Hull::default().with([0, 0, 0], [8, 2, 8], giving(RUBBER));
    let mut below = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut below, plain);
    add(
        &mut below,
        SHEET,
        &sheet,
        BodyKind::Dynamic,
        resting([2.0, 0.0, 4.0], [0.0; 3]),
    );
    let mut above = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    add(
        &mut above,
        SHIP,
        &block(2, 2),
        BodyKind::Dynamic,
        resting([4.0, 2.0, 7.0], [0.0; 3]),
    );
    let make = |below: &BodyWorld, above: &BodyWorld| {
        let mut ghost = ContactGhost::new(BrickCoordinate::ORIGIN, settings());
        ghost
            .add_body_from(Side(0), below, SHEET, below.state(SHEET).unwrap())
            .unwrap();
        ghost
            .add_body_from(Side(1), above, SHIP, above.state(SHIP).unwrap())
            .unwrap();
        ghost
    };
    let mut ghost = make(&below, &above);
    let (mut least, mut most) = (f64::MAX, f64::MIN);
    for tick in 0..200 {
        if remade > 0 && tick % remade == 0 {
            ghost = make(&below, &above);
        }
        ghost
            .refresh(SHEET, &below, below.state(SHEET).unwrap())
            .unwrap();
        ghost
            .refresh(SHIP, &above, above.state(SHIP).unwrap())
            .unwrap();
        ghost.step(below.steps_this_tick());
        below.step();
        above.step();
        if let Some(correction) = ghost.correction(SHEET) {
            below.apply_correction(SHEET, &correction).unwrap();
        }
        if let Some(correction) = ghost.correction(SHIP) {
            above.apply_correction(SHIP, &correction).unwrap();
        }
        if tick >= 150 {
            let sunk =
                place(&below, SHEET, [3.0, 2.0, 4.0])[1] - place(&above, SHIP, [1.0, 0.0, 1.0])[1];
            least = least.min(sunk);
            most = most.max(sunk);
        }
    }
    (least, most)
}

#[test]
fn a_ship_rests_on_the_soft_blocks_of_a_ship_in_another_world() {
    // 0.127 in one world. Through a ghost it rests somewhat deeper: the ghost has no ground in it, so what is damped there is not what is damped where the sheet is held up.
    for remade in [0, 20] {
        let (least, most) = in_the_rubber_of_another_world(remade);
        assert!(
            least > 0.12 && most < 0.17,
            "ghost remade every {remade} ticks: between {least:.4} and {most:.4} in"
        );
    }
}

#[test]
fn a_ship_on_soft_ground_that_moves_is_carried_along() {
    // The ground of a planet in a frame that it moves through is a body that is moved by its speed alone.
    const SLAB: BodyId = BodyId(2);
    for velocity in [[3.0, 0.0, 0.0], [40.0, 0.0, 10.0], [0.0, 2.0, 0.0]] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        let slab = Hull::default().with([0, 0, 0], [20, 2, 20], giving(RUBBER));
        add(
            &mut world,
            SLAB,
            &slab,
            BodyKind::Kinematic,
            resting([0.0, -2.0, 0.0], velocity),
        );
        add(
            &mut world,
            SHIP,
            &block(2, 2),
            BodyKind::Dynamic,
            resting([9.0, 0.0, 9.0], velocity),
        );
        run(&mut world, 400);
        let ground = world.state(SLAB).unwrap().position.in_voxels();
        let ship = world.state(SHIP).unwrap().position.in_voxels();
        assert_near(ground[1] + 2.0 - ship[1], 0.13, 0.02, "how far in");
        assert!(
            (ship[0] - ground[0] - 9.0).abs() < 0.01 && (ship[2] - ground[2] - 9.0).abs() < 0.01,
            "at {velocity:?} it slipped to {ship:?}, the ground at {ground:?}"
        );
    }
}

#[test]
fn ships_that_are_joined_rest_level_across_on_soft_ground() {
    // A cube and a column twice its weight, held rigidly side by side along x: the pair leans toward the column, and not to either side. (With the two left to pass
    // through each other it leaned sideways, which the way the springs were gathered did: `bodies/squish.rs`, `gather`.)
    const COLUMN: BodyId = BodyId(2);
    let pivot = |y: f64, z: f64| PivotPair {
        first: [2.0, y, z],
        second: [0.0, y, z],
    };
    for contacts_between_bodies in [false, true] {
        let mut world = on(rubber, &block(2, 2), [4.0, 0.0, 8.0], [0.0; 3]);
        let column = Hull::default().with([0, 0, 0], [2, 4, 2], Surface::ORDINARY);
        add(
            &mut world,
            COLUMN,
            &column,
            BodyKind::Dynamic,
            resting([6.0, 0.0, 8.0], [0.0; 3]),
        );
        world
            .couple(
                CouplingId(1),
                SHIP,
                COLUMN,
                &[pivot(0.0, 0.0), pivot(2.0, 0.0), pivot(0.0, 2.0)],
                CouplingOptions {
                    contacts_between_bodies,
                },
            )
            .unwrap();
        run(&mut world, 600);
        for (id, x) in [(SHIP, 0.0), (COLUMN, 0.0), (COLUMN, 2.0)] {
            let [near, far] = [0.0, 2.0].map(|z| -place(&world, id, [x, 0.0, z])[1]);
            assert!(
                (near - far).abs() < 0.01,
                "meeting {contacts_between_bodies}: {near:.4} on one side and {far:.4} on the other"
            );
        }
        // 24 t on 8 faces is one and a half times the standard weight on each, under the middle of the pair.
        let middle = -place(&world, COLUMN, [0.0, 0.0, 1.0])[1];
        assert_near(middle, 0.195, 0.05, "the middle of the pair");
    }
}

#[test]
fn nothing_goes_through_a_wall_that_is_soft_as_deep_as_a_block_may_be() {
    // A plate one voxel thick that gives 0.9 of it, and a cube let fall on it from twelve up.
    const PLATE: BodyId = BodyId(2);
    let deep = Squish {
        depth: Squish::DEEPEST,
        ..RUBBER
    };
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    let plate = Hull::default().with([0, 0, 0], [10, 1, 10], giving(deep));
    add(
        &mut world,
        PLATE,
        &plate,
        BodyKind::Fixed,
        resting([0.0, -1.0, 0.0], [0.0; 3]),
    );
    add(
        &mut world,
        SHIP,
        &block(2, 2),
        BodyKind::Dynamic,
        resting([4.0, 12.0, 4.0], [0.0; 3]),
    );
    run(&mut world, 600);
    let depth = -world.state(SHIP).unwrap().position.in_voxels()[1];
    assert_near(depth, 0.13, 0.03, "on top of the plate");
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
    assert_eq!(scene(), 15_575_872_371_473_670_866);
}

// The three kinds of phase 5: each is one more number on a block, and a block that does not say it is as it was (the pin above).

/// Rubber that comes back out eight times slower than it went in.
const FOAM: Squish = Squish {
    slow_return: 8000,
    ..RUBBER
};
/// Rubber that is twice as stiff 0.6 of a block down, and may go as deep as a block does.
const FIRMING: Squish = Squish {
    depth: 900,
    firming: 600,
    ..RUBBER
};
/// Rubber as deep as a block may be that pushes back with no more than one and a half times the weight of a cube of 2 (15,000 newtons a face, where 10,000 hold it up).
const CRUMPLE: Squish = Squish {
    depth: 900,
    crumple: 1500,
    ..RUBBER
};
const DEEP_RUBBER: Squish = Squish {
    depth: 900,
    ..RUBBER
};

fn foam(_: VoxelCoordinate) -> Surface {
    giving(FOAM)
}

fn firming(_: VoxelCoordinate) -> Surface {
    giving(FIRMING)
}

fn firming_none(_: VoxelCoordinate) -> Surface {
    giving(DEEP_RUBBER)
}

fn crumple(_: VoxelCoordinate) -> Surface {
    giving(CRUMPLE)
}

/// How deep a cube dropped from a voxel up goes, and how many ticks after that it takes to come back to within 0.02 of a voxel of where it rests (240, if it never does).
fn dip_and_return(ground: Ground, rest: f64) -> (f64, usize) {
    let mut world = on(ground, &block(2, 2), [4.0, 1.0, 8.0], [0.0; 3]);
    let mut lowest = (0.0, 0);
    let mut heights = Vec::new();
    for tick in 0..240 {
        world.step();
        let height = world.state(SHIP).unwrap().position.in_voxels()[1];
        heights.push(height);
        if height < lowest.0 {
            lowest = (height, tick);
        }
    }
    let back = heights[lowest.1..]
        .iter()
        .position(|&height| height >= -rest - 0.02)
        .unwrap_or(240);
    (-lowest.0, back)
}

#[test]
fn memory_foam_comes_back_much_slower_than_it_went_in_and_rests_where_rubber_does() {
    let (rubber_deepest, rubber_back) = dip_and_return(rubber, 0.13);
    let (foam_deepest, foam_back) = dip_and_return(foam, 0.13);
    assert!(
        rubber_back <= 25,
        "rubber came back in {rubber_back} ticks, and the test would say nothing"
    );
    assert!(
        foam_back >= 3 * rubber_back.max(1),
        "foam {foam_back} ticks to come back, rubber {rubber_back}"
    );
    // Going in it is no stiffer than rubber (the damper that holds it back acts on the way out only).
    assert!(
        (foam_deepest - rubber_deepest).abs() < 0.04,
        "foam went {foam_deepest:.3} deep, rubber {rubber_deepest:.3}"
    );
    assert_near(rests_at(foam, 2, 2), 0.13, 0.07, "foam at rest");
}

/// The depth at which the firming spring holds a load of `times` the standard: `depth * (1 + (depth / firming)^2) = times * sag`.
fn firm_law(times: f64, sag: f64, firming: f64) -> f64 {
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        if middle * (1.0 + (middle / firming) * (middle / firming)) < times * sag {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

#[test]
fn a_block_that_firms_as_it_is_pressed_sinks_by_less_than_its_sag_says_under_more_weight() {
    // Six across, so that the tallest does not topple. Under 10,000 newtons a face it is nearly rubber; under four times that it is held a good deal higher than rubber's 0.52.
    for (high, times) in [(2, 1.0), (4, 2.0), (8, 4.0)] {
        let wanted = firm_law(times, 0.13, 0.6);
        assert_near(
            rests_at(firming, 6, high),
            wanted,
            0.07,
            &format!("{times} times the load"),
        );
    }
    assert!(firm_law(4.0, 0.13, 0.6) < 0.4, "the test would say nothing");
    // The same block without the firming goes in as far as the plain spring does.
    assert_near(rests_at(firming_none, 6, 8), 0.52, 0.05, "without firming");
}

#[test]
fn a_block_that_crumples_never_pushes_back_harder_than_it_says_and_still_holds_a_weight_at_rest() {
    // One and a half times the weight is what a face may push with. It lands from 0.3 of a block on rubber as deep as a block may be: without the limit it pushes more than twice the weight.
    let landing = |ground: Ground| {
        let mut world = on(ground, &block(2, 2), [4.0, 0.3, 8.0], [0.0; 3]);
        let mut hardest: f64 = 0.0;
        for _ in 0..100 {
            let before = world.state(SHIP).unwrap().linear_velocity[1];
            world.step();
            let after = world.state(SHIP).unwrap().linear_velocity[1];
            hardest = hardest.max((after - before) / (0.05 * GRAVITY) + 1.0);
        }
        hardest
    };
    let unlimited = landing(firming_none);
    assert!(
        unlimited > 2.2,
        "without the limit it pushed {unlimited:.2} times the weight, and the test would say nothing"
    );
    let limited = landing(crumple);
    assert!(
        limited <= 1.55,
        "it pushed {limited:.2} times the weight, where 1.5 is the most"
    );
    // The weight at rest is two thirds of the most, so the limit does not touch it.
    assert_near(rests_at(crumple, 2, 2), 0.13, 0.07, "crumple at rest");
}

#[test]
fn the_three_kinds_together_make_a_scene_that_is_the_same_every_time_and_on_every_machine() {
    let scene = || {
        fn mixed(voxel: VoxelCoordinate) -> Surface {
            match voxel.x().rem_euclid(3) {
                0 => giving(FOAM),
                1 => giving(Squish {
                    crumple: 1500,
                    ..FIRMING
                }),
                _ => giving(CRUMPLE),
            }
        }
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, mixed);
        let mut spinning = resting([5.0, 1.5, 8.0], [1.0, 0.0, 0.5]);
        spinning.angular_velocity = [0.3, 0.2, 0.1];
        add(
            &mut world,
            BodyId(1),
            &block(4, 2),
            BodyKind::Dynamic,
            spinning,
        );
        run(&mut world, 300);
        world.state_hash()
    };
    assert_eq!(scene(), scene());
    assert_eq!(scene(), 5_382_415_743_901_898_009);
}
