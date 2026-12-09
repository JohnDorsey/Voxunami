//! A large body that is deep in a ground of many boxes holds a manifold only for the boxes that it touches, and not for every box that a voxel's canonical shape reaches through the
//! solid (Parry's voxels against a compound of boxes made a manifold for each of those, nearly all with no point in them: 11,000 for one ship, 37 ms a piece of a step, and a ship that fell
//! onto hills and broke its way in was 230 ms a tick for twenty seconds).

mod surface_bodies;

use physics::{BodyKind, BodyWorld, BrickHint, Collision, CollisionSource, Surface};
use surface_bodies::{Hull, SHIP, add, resting, settings};
use voxel_space::{BrickCoordinate, VoxelCoordinate};

/// How high the ground is over a column of 2 by 2 voxels, from 2 to 7: a hill, and a boxy one.
fn height(x: i128, z: i128) -> i128 {
    let (a, b) = (x.div_euclid(2), z.div_euclid(2));
    (a * 7 + b * 13 + (a * b).rem_euclid(5)).rem_euclid(6) + 2
}

/// Hills as far as the eye can see, and ground below them.
struct Hills;

impl CollisionSource for Hills {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < height(voxel.x(), voxel.z()) {
            Collision::Full
        } else {
            Collision::Empty
        }
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        match brick.y() {
            ..0 => BrickHint::Solid,
            0 => BrickHint::Unknown,
            _ => BrickHint::Empty,
        }
    }
}

fn hills_with_a_ship_in_them(size: [i128; 3]) -> BodyWorld {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    for x in -1..3 {
        for z in -1..2 {
            for y in -1..=0 {
                world.set_terrain_brick(BrickCoordinate::new(x, y, z), &mut Hills);
            }
        }
    }
    let hull = Hull::default().with([0, 0, 0], size, Surface::ORDINARY);
    // (Its bottom is under the tops of most of the hills it is over, and the rest of it is over them.)
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([4.0, 2.0, 4.0], [0.0, 0.0, 0.0]),
    );
    world
}

#[test]
fn a_ship_in_hills_holds_a_manifold_for_the_boxes_it_touches_and_not_for_all_those_around_it() {
    let mut world = hills_with_a_ship_in_them([20, 6, 20]);
    let mut most = 0;
    for _ in 0..3 {
        world.step();
        most = most.max(world.contact_manifold_count());
    }
    // (Measured: 440 with the voxels tried only against the boxes near them (within a voxel), and 3,117 when tried against every box in the way of their canonical shapes.)
    assert!(most > 0, "the ship touches the hills");
    assert!(most < 1_000, "{most} manifolds");
}
