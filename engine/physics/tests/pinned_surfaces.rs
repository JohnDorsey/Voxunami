//! A pinned scene of bodies on blocks that grip and bounce differently, none of them squishy. **What adds a kind of surface must leave this where it is, to the bit**
//! (`docs/specs/squishy-blocks-spec.md`: a world with no squishy block moves as it did before there were any). Windows and Linux must agree on the number.

mod surface_bodies;

use physics::{BodyId, BodyKind, BodyWorld, Surface};
use surface_bodies::{GROUND, Hull, add, make_ground, resting, run, settings};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

/// Strips eight voxels wide along x: ice, ordinary, rubber that grips, and ground that bounces.
fn strips(voxel: VoxelCoordinate) -> Surface {
    match voxel.x().div_euclid(8).rem_euclid(4) {
        0 => Surface {
            friction: 100,
            ..Surface::ORDINARY
        },
        1 => Surface::ORDINARY,
        2 => Surface {
            friction: 1200,
            ..Surface::ORDINARY
        },
        _ => Surface {
            restitution: 700,
            ..Surface::ORDINARY
        },
    }
}

#[test]
fn bodies_on_blocks_that_grip_and_bounce_move_as_they_always_have() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, strips);
    let cube = Hull::default().with([0, 0, 0], [2, 2, 2], Surface::ORDINARY);
    let slippery = Hull::default().with(
        [0, 0, 0],
        [4, 1, 4],
        Surface {
            friction: 200,
            ..Surface::ORDINARY
        },
    );
    let springy = Hull::default().with(
        [0, 0, 0],
        [2, 2, 2],
        Surface {
            restitution: 500,
            ..Surface::ORDINARY
        },
    );
    let legs = Hull::default()
        .with([0, 2, 0], [6, 3, 6], Surface::ORDINARY)
        .with([0, 0, 0], [1, 2, 1], Surface::ORDINARY)
        .with([5, 0, 0], [6, 2, 1], Surface::ORDINARY)
        .with([0, 0, 5], [1, 2, 6], Surface::ORDINARY)
        .with([5, 0, 5], [6, 2, 6], Surface::ORDINARY);
    // One slides across the strips, one is dropped on the bouncing strip with a plate that falls after it, and a table on legs lands turning.
    add(
        &mut world,
        BodyId(1),
        &cube,
        BodyKind::Dynamic,
        resting([1.0, 0.01, 4.0], [7.0, 0.0, 0.5]),
    );
    add(
        &mut world,
        BodyId(2),
        &springy,
        BodyKind::Dynamic,
        resting([27.0, 3.0, 6.0], [0.0; 3]),
    );
    add(
        &mut world,
        BodyId(3),
        &slippery,
        BodyKind::Dynamic,
        resting([26.0, 7.0, 5.0], [0.0; 3]),
    );
    let mut table = resting([12.0, 1.5, 12.0], [1.0, 0.0, 0.0]);
    table.angular_velocity = [0.4, 0.3, 0.2];
    add(&mut world, GROUND, &legs, BodyKind::Dynamic, table);
    // (The sliding cube comes to rest on the third strip, the springy one bounces, the plate ends on top of it and the table where it landed.)
    let mut fastest_rise: f64 = 0.0;
    for tick in 0..200 {
        run(&mut world, 1);
        if tick > 30 {
            fastest_rise = fastest_rise.max(world.state(BodyId(2)).unwrap().linear_velocity[1]);
        }
    }
    assert!(
        fastest_rise > 1.0,
        "the springy cube bounced: {fastest_rise}"
    );
    let slid = world.state(BodyId(1)).unwrap().position.in_voxels()[0];
    assert!(
        (8.0..24.0).contains(&slid),
        "the cube slid off the ice: {slid}"
    );
    assert_eq!(world.state_hash(), 10_243_051_603_665_630_767);
}
