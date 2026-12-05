//! Voxels with surfaces of their own (`Surface`): blocks of one body, and of the ground, that grip differently from each other.
//!
//! **What a pair rubs with.** Where neither voxel has a surface of its own, what it always did: the average of the two colliders' coefficients (a body's 0.6, terrain's 0.5, so
//! 0.55 on terrain and 0.6 on another body). Where either has one, the square root of the product of the two, taken over the voxels that touch, each place counting alike.
//!
//! A thing that slides from `speed` under the gravity `g` with the coefficient `mu` stops after `speed^2 / (2 mu g)`.

use std::collections::HashMap;
use std::sync::Arc;

use block_models::ShapeBox;
use physics::{
    BodyId, BodyKind, BodyMass, BodySettings, BodyState, BodyWorld, BrickHint, Collision,
    CollisionSource, MassMoments, Surface,
};
use voxel_space::{BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition};

const SHIP: BodyId = BodyId(1);
const GROUND: BodyId = BodyId(100);
const GRAVITY: f64 = 5.0;
const SPEED: f64 = 5.0;
/// The coefficients of the colliders of a body and of terrain: what a voxel with no surface of its own rubs with.
const OF_A_BODY: f64 = 0.6;
const OF_TERRAIN: f64 = 0.5;

fn surface(friction: u16) -> Surface {
    Surface { friction }
}

/// The voxels of a body, each with its surface.
#[derive(Clone, Default)]
struct Hull(HashMap<VoxelCoordinate, (Collision, Surface)>);

impl Hull {
    fn with(mut self, from: [i128; 3], to: [i128; 3], friction: Surface) -> Self {
        for x in from[0]..to[0] {
            for y in from[1]..to[1] {
                for z in from[2]..to[2] {
                    self.0
                        .insert(VoxelCoordinate::new(x, y, z), (Collision::Full, friction));
                }
            }
        }
        self
    }

    fn mass(&self) -> BodyMass {
        let mut voxels: Vec<&VoxelCoordinate> = self.0.keys().collect();
        voxels.sort();
        MassMoments::sum(
            voxels
                .into_iter()
                .map(|v| MassMoments::of_voxel([v.x(), v.y(), v.z()], 1000.0)),
        )
        .properties()
        .expect("the hull has mass")
    }
}

impl CollisionSource for Hull {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        self.0
            .get(&voxel)
            .map_or(Collision::Empty, |(collision, _)| collision.clone())
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        self.0
            .get(&voxel)
            .map_or(Surface::ORDINARY, |(_, surface)| *surface)
    }

    fn has_surfaces(&self) -> bool {
        true
    }
}

/// Ground whose top is at 0, with the surface a place on it has.
struct Ground(fn(VoxelCoordinate) -> Surface);

impl CollisionSource for Ground {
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

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        (self.0)(voxel)
    }

    fn has_surfaces(&self) -> bool {
        true
    }
}

fn plain(_: VoxelCoordinate) -> Surface {
    Surface::ORDINARY
}

fn slippery(_: VoxelCoordinate) -> Surface {
    surface(150)
}

fn settings() -> BodySettings {
    BodySettings {
        gravity: [0.0, -GRAVITY, 0.0],
        ..BodySettings::default()
    }
}

fn resting(position: [f64; 3], velocity: [f64; 3]) -> BodyState {
    BodyState {
        position: WorldPosition::from_voxels(position),
        orientation: Orientation::IDENTITY,
        linear_velocity: velocity,
        angular_velocity: [0.0; 3],
    }
}

fn ground_bricks() -> impl Iterator<Item = BrickCoordinate> {
    (-1..3).flat_map(|x| (-1..2).map(move |z| BrickCoordinate::new(x, -1, z)))
}

fn make_ground(world: &mut BodyWorld, surfaces: fn(VoxelCoordinate) -> Surface) {
    for brick in ground_bricks() {
        world.set_terrain_brick(brick, &mut Ground(surfaces));
    }
}

fn add(world: &mut BodyWorld, id: BodyId, hull: &Hull, kind: BodyKind, state: BodyState) {
    world.add_body(id, state, kind).unwrap();
    world
        .set_brick(id, BrickCoordinate::ORIGIN, &mut hull.clone())
        .unwrap();
    world.set_mass(id, hull.mass()).unwrap();
}

fn run(world: &mut BodyWorld, ticks: usize) {
    for _ in 0..ticks {
        world.step();
    }
}

fn along(world: &BodyWorld) -> f64 {
    world.state(SHIP).unwrap().position.in_voxels()[0]
}

/// Where a ship that slides starts: inside one brick of the ground, away from its seams (where the boxes of two bricks reach a twentieth of a voxel into one another,
/// and so a sliver of a ship that lies against a seam has a patch of its own, which takes a share of the weight that a sliver would not: see `bodies/surfaces.rs`).
const START: [f64; 3] = [4.0, 0.0, 8.0];

/// How far a ship slides along the ground before it stops, set going at [`SPEED`] where it lies.
fn slide_on_terrain(hull: &Hull, ground: fn(VoxelCoordinate) -> Surface) -> f64 {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, ground);
    add(
        &mut world,
        SHIP,
        hull,
        BodyKind::Dynamic,
        resting(START, [SPEED, 0.0, 0.0]),
    );
    run(&mut world, 400);
    let state = world.state(SHIP).unwrap();
    assert!(
        state.linear_velocity[0].abs() < 1e-3,
        "still going at {:?}",
        state.linear_velocity
    );
    along(&world) - START[0]
}

fn expected(coefficient: f64) -> f64 {
    SPEED * SPEED / (2.0 * coefficient * GRAVITY)
}

/// The coefficient of two voxels of which one has a surface of its own (both in thousandths or the collider's).
fn pair(first: f64, second: f64) -> f64 {
    (first * second).sqrt()
}

#[track_caller]
fn assert_slid(distance: f64, coefficient: f64) {
    let wanted = expected(coefficient);
    assert!(
        (distance - wanted).abs() < 0.02 * wanted,
        "slid {distance}, where a coefficient of {coefficient} gives {wanted}"
    );
}

/// A flat ship, 4 by 1 by 4.
fn plate(friction: Surface) -> Hull {
    Hull::default().with([0, 0, 0], [4, 1, 4], friction)
}

#[test]
fn ordinary_surfaces_rub_as_the_colliders_always_did() {
    assert_slid(
        slide_on_terrain(&plate(Surface::ORDINARY), plain),
        (OF_A_BODY + OF_TERRAIN) / 2.0,
    );
}

#[test]
fn a_source_whose_surfaces_are_all_ordinary_gives_the_same_bits_as_one_with_none() {
    /// The same blocks from a source that says nothing of surfaces.
    struct Silent(Hull);
    impl CollisionSource for Silent {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            self.0.collision_at(voxel)
        }
    }
    let hull = plate(Surface::ORDINARY);
    let hash = |silent: bool| {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, plain);
        world
            .add_body(
                SHIP,
                resting([0.0, 0.5, 0.0], [SPEED, 0.0, 1.0]),
                BodyKind::Dynamic,
            )
            .unwrap();
        if silent {
            world
                .set_brick(SHIP, BrickCoordinate::ORIGIN, &mut Silent(hull.clone()))
                .unwrap();
        } else {
            world
                .set_brick(SHIP, BrickCoordinate::ORIGIN, &mut hull.clone())
                .unwrap();
        }
        world.set_mass(SHIP, hull.mass()).unwrap();
        run(&mut world, 100);
        world.state_hash()
    };
    assert_eq!(hash(true), hash(false));
}

#[test]
fn a_ships_own_surface_decides_how_far_it_slides_on_terrain() {
    for friction in [150, 1500] {
        assert_slid(
            slide_on_terrain(&plate(surface(friction)), plain),
            pair(f64::from(friction) / 1000.0, OF_TERRAIN),
        );
    }
}

#[test]
fn the_grounds_surface_decides_how_far_a_ship_slides_on_it() {
    assert_slid(
        slide_on_terrain(&plate(Surface::ORDINARY), slippery),
        pair(OF_A_BODY, 0.15),
    );
    assert_slid(
        slide_on_terrain(&plate(surface(1500)), slippery),
        pair(1.5, 0.15),
    );
}

#[test]
fn blocks_of_one_ship_that_grip_differently_count_by_the_share_of_the_bottom_they_are() {
    // Half and half, side by side.
    let halves = Hull::default()
        .with([0, 0, 0], [4, 1, 2], surface(150))
        .with([0, 0, 2], [4, 1, 4], surface(1500));
    assert_slid(
        slide_on_terrain(&halves, plain),
        (pair(0.15, OF_TERRAIN) + pair(1.5, OF_TERRAIN)) / 2.0,
    );
    // A patch of 4 in the middle of 16, which no corner of the bottom is on.
    let patch = plate(surface(1500)).with([1, 0, 1], [3, 1, 3], surface(150));
    assert_slid(
        slide_on_terrain(&patch, plain),
        (4.0 * pair(0.15, OF_TERRAIN) + 12.0 * pair(1.5, OF_TERRAIN)) / 16.0,
    );
}

#[test]
fn a_ship_across_a_seam_of_the_ground_has_each_part_rub_as_it_is() {
    // Half and half, with the halves on either side of the seam at z = 0.
    let halves = Hull::default()
        .with([0, 0, 0], [4, 1, 2], surface(150))
        .with([0, 0, 2], [4, 1, 4], surface(1500));
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, plain);
    add(
        &mut world,
        SHIP,
        &halves,
        BodyKind::Dynamic,
        resting([4.0, 0.0, -2.0], [SPEED, 0.0, 0.0]),
    );
    run(&mut world, 400);
    assert_slid(
        along(&world) - 4.0,
        (pair(0.15, OF_TERRAIN) + pair(1.5, OF_TERRAIN)) / 2.0,
    );
}

#[test]
fn only_the_blocks_that_touch_count() {
    // Two slippery runners along the sides of a grippy deck, which does not reach the ground between them.
    let sledge = Hull::default()
        .with([0, 0, 0], [4, 1, 1], surface(150))
        .with([0, 0, 3], [4, 1, 4], surface(150))
        .with([0, 1, 0], [4, 2, 4], surface(1500));
    assert_slid(slide_on_terrain(&sledge, plain), pair(0.15, OF_TERRAIN));
}

#[test]
fn a_block_that_fills_part_of_its_cell_has_a_surface_too() {
    let mut slabs = Hull::default();
    for x in 0..4 {
        for z in 0..4 {
            slabs.0.insert(
                VoxelCoordinate::new(x, 0, z),
                (
                    Collision::Partial(Arc::from(vec![ShapeBox {
                        min: [0, 0, 0],
                        max: [8, 4, 8],
                    }])),
                    surface(150),
                ),
            );
        }
    }
    assert_slid(slide_on_terrain(&slabs, plain), pair(0.15, OF_TERRAIN));
}

/// A ground that is a body (a planet), with the surface given, and a ship set going on it.
fn slide_on_a_body(ship: &Hull, ground: Surface) -> f64 {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    let floor = Hull::default().with([0, 0, 0], [32, 1, 8], ground);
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
        ship,
        BodyKind::Dynamic,
        resting([0.0; 3], [SPEED, 0.0, 0.0]),
    );
    run(&mut world, 400);
    along(&world)
}

#[test]
fn ships_rub_on_each_other_by_the_surfaces_of_both() {
    assert_slid(
        slide_on_a_body(&plate(Surface::ORDINARY), Surface::ORDINARY),
        OF_A_BODY,
    );
    assert_slid(
        slide_on_a_body(&plate(surface(150)), Surface::ORDINARY),
        pair(0.15, OF_A_BODY),
    );
    assert_slid(
        slide_on_a_body(&plate(surface(1500)), surface(150)),
        pair(1.5, 0.15),
    );
}

/// Gravity that leans enough to move what grips by less than 0.3 and not what grips by more.
fn leaning() -> BodySettings {
    BodySettings {
        gravity: [1.5, -GRAVITY, 0.0],
        ..BodySettings::default()
    }
}

#[test]
fn a_block_changed_for_one_that_grips_less_lets_a_ship_that_sleeps_slide_and_changed_back_holds_it()
{
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, leaning());
    make_ground(&mut world, plain);
    let hull = plate(Surface::ORDINARY);
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([0.0; 3], [0.0; 3]),
    );
    run(&mut world, 200);
    assert!(world.is_asleep(SHIP));
    let rested = along(&world);
    // The ship's own blocks are changed: the same cubes, slippery.
    world
        .set_brick(SHIP, BrickCoordinate::ORIGIN, &mut plate(surface(50)))
        .unwrap();
    run(&mut world, 40);
    let slid = along(&world);
    assert!(slid > rested + 0.5, "from {rested} to {slid}");
    // And changed back: it comes to a stop.
    world
        .set_brick(SHIP, BrickCoordinate::ORIGIN, &mut hull.clone())
        .unwrap();
    run(&mut world, 200);
    let stopped = along(&world);
    run(&mut world, 40);
    assert!(
        (along(&world) - stopped).abs() < 1e-3,
        "still going: {stopped} to {}",
        along(&world)
    );
}

#[test]
fn ground_made_slippery_under_a_ship_that_sleeps_lets_it_slide() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, leaning());
    make_ground(&mut world, plain);
    add(
        &mut world,
        SHIP,
        &plate(Surface::ORDINARY),
        BodyKind::Dynamic,
        resting([0.0; 3], [0.0; 3]),
    );
    run(&mut world, 200);
    assert!(world.is_asleep(SHIP));
    let rested = along(&world);
    make_ground(&mut world, |_| surface(50));
    run(&mut world, 40);
    assert!(
        along(&world) > rested + 0.5,
        "{rested} to {}",
        along(&world)
    );
}

#[test]
fn a_ground_that_is_a_body_made_slippery_under_a_ship_that_sleeps_lets_it_slide() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, leaning());
    let floor = |friction| Hull::default().with([0, 0, 0], [32, 1, 8], friction);
    add(
        &mut world,
        GROUND,
        &floor(Surface::ORDINARY),
        BodyKind::Fixed,
        resting([-4.0, -1.0, -2.0], [0.0; 3]),
    );
    add(
        &mut world,
        SHIP,
        &plate(Surface::ORDINARY),
        BodyKind::Dynamic,
        resting([0.0; 3], [0.0; 3]),
    );
    run(&mut world, 200);
    assert!(world.is_asleep(SHIP));
    let rested = along(&world);
    world
        .set_brick(GROUND, BrickCoordinate::ORIGIN, &mut floor(surface(50)))
        .unwrap();
    run(&mut world, 40);
    assert!(
        along(&world) > rested + 0.5,
        "{rested} to {}",
        along(&world)
    );
}

#[test]
fn surfaces_go_with_the_colliders_that_are_taken_from_a_body_and_given_to_another() {
    let hull = plate(surface(150));
    let mut first = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    add(
        &mut first,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([0.0; 3], [0.0; 3]),
    );
    let colliders = first.take_colliders(SHIP).unwrap();
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, plain);
    world
        .add_body(
            SHIP,
            resting([0.0; 3], [SPEED, 0.0, 0.0]),
            BodyKind::Dynamic,
        )
        .unwrap();
    world.give_colliders(SHIP, colliders).unwrap();
    world.set_mass(SHIP, hull.mass()).unwrap();
    run(&mut world, 400);
    assert_slid(along(&world), pair(0.15, OF_TERRAIN));
}

#[test]
fn a_frame_that_moves_keeps_the_surfaces_of_the_ground_where_they_are() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, slippery);
    let hull = plate(Surface::ORDINARY);
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([0.0; 3], [SPEED, 0.0, 0.0]),
    );
    world.recentre(BrickCoordinate::new(7, -3, 2));
    run(&mut world, 400);
    assert_slid(along(&world), pair(OF_A_BODY, 0.15));
}

#[test]
fn the_same_calls_with_surfaces_give_the_same_bits_on_every_machine() {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, |voxel| {
        if voxel.x().rem_euclid(3) == 0 {
            surface(150)
        } else {
            Surface::ORDINARY
        }
    });
    let hull = plate(surface(900)).with([1, 0, 1], [3, 1, 3], surface(50));
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        resting([0.0, 1.0, 0.0], [SPEED, 0.0, 1.0]),
    );
    run(&mut world, 120);
    assert_eq!(world.state_hash(), PINNED);
}

const PINNED: u64 = 12_356_475_024_252_720_852;
