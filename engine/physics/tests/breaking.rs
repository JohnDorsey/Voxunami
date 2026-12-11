//! Voxels break under what they carry: a weight that crushes, a hit, and what goes on through what it breaks.
//!
//! The bodies weigh 1,000 a voxel and gravity is 5 (`surface_bodies`), so a column `h` voxels high at rest puts `250 h` through each face it stands on in a tick of a
//! twentieth of a second, and one that comes down at `v` voxels a second puts `1,000 h v`.

mod surface_bodies;

use std::collections::BTreeSet;

use physics::{
    BodyId, BodyKind, BodySettings, BodyWorld, Breaker, Collision, CollisionSource, Part, Squish,
    Surface,
};
use surface_bodies::{Hull, SHIP, add, make_ground, plain, resting, settings};
use voxel_space::{BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition};

const WALL: BodyId = BodyId(2);

/// Level ground below y = 0 but for what broke of it, with the surface a place on it has.
struct Dug<'a>(&'a BTreeSet<Part>, fn(VoxelCoordinate) -> Surface);

impl CollisionSource for Dug<'_> {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < 0 && !self.0.contains(&Part::Terrain(voxel)) {
            Collision::Full
        } else {
            Collision::Empty
        }
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        (self.1)(voxel)
    }

    fn has_surfaces(&self) -> bool {
        true
    }
}

/// Voxels that take what `takes` says, and the ones that broke.
struct Strengths {
    takes: fn(Part) -> Option<f64>,
    broken: BTreeSet<Part>,
    /// The surfaces of the ground, for when a brick of it is made again.
    ground: fn(VoxelCoordinate) -> Surface,
}

impl Strengths {
    fn new(takes: fn(Part) -> Option<f64>) -> Self {
        Self {
            takes,
            broken: BTreeSet::new(),
            ground: plain,
        }
    }

    fn of_body(&self, id: BodyId) -> usize {
        self.broken
            .iter()
            .filter(|part| matches!(part, Part::Body(body, _) if *body == id))
            .count()
    }
}

impl Breaker for Strengths {
    fn weakest(&self) -> f64 {
        100.0
    }

    fn takes(&mut self, part: Part) -> Option<f64> {
        (self.takes)(part)
    }

    fn broke(&mut self, part: Part) {
        assert!(self.broken.insert(part), "{part:?} broke twice");
    }

    fn remake_terrain(&mut self, bodies: &mut BodyWorld, brick: BrickCoordinate) {
        bodies.set_terrain_brick(brick, &mut Dug(&self.broken, self.ground));
    }
}

fn box_of(size: [i128; 3]) -> Hull {
    Hull::default().with([0, 0, 0], size, Surface::ORDINARY)
}

/// A world with level ground and one ship, still, at `height` above it, going down at `speed`.
fn over_the_ground(hull: &Hull, height: f64, speed: f64) -> BodyWorld {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, plain);
    add(
        &mut world,
        SHIP,
        hull,
        BodyKind::Dynamic,
        resting([3.0, height, 3.0], [0.0, -speed, 0.0]),
    );
    world
}

fn run(world: &mut BodyWorld, breaker: &mut Strengths, ticks: usize) {
    for _ in 0..ticks {
        world.step_breaking(breaker);
    }
}

#[test]
fn a_weight_at_rest_crushes_what_takes_less_than_it_and_not_what_takes_more() {
    // 4 high: 1,000 through each face every tick.
    let cube = box_of([4, 4, 4]);
    let mut strong = Strengths::new(|_| Some(1_300.0));
    run(&mut over_the_ground(&cube, 0.0, 0.0), &mut strong, 200);
    assert!(strong.broken.is_empty(), "{:?}", strong.broken);

    let mut weak = Strengths::new(|part| match part {
        Part::Body(..) => Some(700.0),
        Part::Terrain(_) => None,
    });
    run(&mut over_the_ground(&cube, 0.0, 0.0), &mut weak, 200);
    assert!(
        weak.of_body(SHIP) >= 16,
        "the bottom of it is crushed: {:?}",
        weak.broken
    );
}

#[test]
fn a_leg_that_carries_too_much_is_crushed_and_what_it_held_comes_to_rest() {
    // A block of 125 on a leg of one voxel: 126 times 250 through the leg, and a block lower it stands on 25 faces.
    let mut hull = Hull::default().with([2, 0, 2], [3, 1, 3], Surface::ORDINARY);
    hull = hull.with([0, 1, 0], [5, 6, 5], Surface::ORDINARY);
    let mut breaker = Strengths::new(|part| match part {
        Part::Body(..) => Some(20_000.0),
        Part::Terrain(_) => None,
    });
    let mut world = over_the_ground(&hull, 0.0, 0.0);
    run(&mut world, &mut breaker, 200);
    let leg = Part::Body(SHIP, VoxelCoordinate::new(2, 0, 2));
    assert_eq!(breaker.broken, BTreeSet::from([leg]));
    let state = world.state(SHIP).unwrap();
    assert!(
        (state.position.in_voxels()[1] + 1.0).abs() < 0.05,
        "it stands on what the leg held, a block lower: {:?}",
        state.position.in_voxels()
    );
}

#[test]
fn a_hit_breaks_what_takes_less_than_its_momentum_and_not_what_takes_more() {
    // 4 high at 20: 80,000 through each face.
    let cube = box_of([4, 4, 4]);
    let mut strong = Strengths::new(|_| Some(100_000.0));
    run(&mut over_the_ground(&cube, 1.0, 20.0), &mut strong, 40);
    assert!(strong.broken.is_empty(), "{:?}", strong.broken);

    let mut weak = Strengths::new(|part| match part {
        Part::Body(..) => Some(60_000.0),
        Part::Terrain(_) => None,
    });
    run(&mut over_the_ground(&cube, 1.0, 20.0), &mut weak, 40);
    assert!(weak.of_body(SHIP) >= 16, "{:?}", weak.broken);
}

#[test]
fn a_ship_5_tall_breaks_stone_by_landing_at_20_and_not_below() {
    // (The owner's choice of strengths, 2026-12-08: stone takes 2,000 kN, which is 100,000 in a tick, and 5 voxels of 1,000 bring that down at 20.)
    let broke = |speed: f64| {
        let mut breaker = Strengths::new(|_| Some(100_000.0));
        run(
            &mut over_the_ground(&box_of([5, 5, 5]), 0.5, speed),
            &mut breaker,
            40,
        );
        breaker.broken.len()
    };
    assert_eq!(broke(19.0), 0);
    assert!(broke(21.0) >= 25, "{}", broke(21.0));
}

/// A cube of 4 that comes at a wall `thick` voxels thick at `speed`, in space.
fn at_a_wall(thick: i128, speed: f64) -> BodyWorld {
    let mut world = BodyWorld::new(
        BrickCoordinate::ORIGIN,
        BodySettings {
            gravity: [0.0; 3],
            ..settings()
        },
    );
    add(
        &mut world,
        WALL,
        &box_of([thick, 12, 12]),
        BodyKind::Fixed,
        resting([0.0, 0.0, 0.0], [0.0; 3]),
    );
    add(
        &mut world,
        SHIP,
        &box_of([4, 4, 4]),
        BodyKind::Dynamic,
        resting([-7.3, 4.0, 4.0], [speed, 0.0, 0.0]),
    );
    world
}

/// Whether all of the wall that the ship comes at (it fills y and z from 4 to 8) broke in the first `thick` layers, and nothing farther than a voxel from it.
fn holed_where_the_ship_went(breaker: &Strengths, thick: i128) -> bool {
    let under = (0..thick).all(|x| {
        (4..8).all(|y| {
            (4..8).all(|z| {
                breaker
                    .broken
                    .contains(&Part::Body(WALL, VoxelCoordinate::new(x, y, z)))
            })
        })
    });
    under
        && breaker.broken.iter().all(|part| {
            matches!(part, Part::Body(WALL, voxel) if (3..9).contains(&voxel.y()) && (3..9).contains(&voxel.z()))
        })
}

/// Puts the ship a little to a side of where it was.
fn aside(world: &mut BodyWorld, by: f64) {
    let mut state = world.state(SHIP).unwrap();
    let [x, y, z] = state.position.in_voxels();
    state.position = WorldPosition::from_voxels([x, y + by, z + by]);
    world.set_state(SHIP, state).unwrap();
}

/// Only the wall breaks, and it takes this much.
fn weak_wall(part: Part) -> Option<f64> {
    matches!(part, Part::Body(WALL, _)).then_some(20_000.0)
}

#[test]
fn a_fast_ship_goes_on_through_a_thin_wall_that_it_breaks() {
    // 64,000 voxel masses at 100: 400,000 through each of 16 faces, of which the wall takes 20,000. (A ship that lies square to the wall's voxels takes a ring of them too, and
    // one that lies across them takes those it overlaps: either way it goes through without a turn.)
    for by in [0.0, 0.001, 0.3] {
        let mut world = at_a_wall(1, 100.0);
        aside(&mut world, by);
        let mut breaker = Strengths::new(weak_wall);
        run(&mut world, &mut breaker, 10);
        assert!(
            holed_where_the_ship_went(&breaker, 1),
            "{by}: {:?}",
            breaker.broken
        );
        let state = world.state(SHIP).unwrap();
        // It is slower by what the wall took: 20,000 from each of 16 faces of 64,000 voxel masses, 5 voxels a second.
        let speed = state.linear_velocity[0];
        assert!((94.0..=96.0).contains(&speed), "{by}: going {speed}");
        assert!(
            state.position.in_voxels()[0] > 30.0,
            "{by}: {:?}",
            state.position.in_voxels()
        );
        assert!(
            state.angular_velocity.iter().all(|turn| turn.abs() < 0.5),
            "{by}: {state:?}"
        );
    }
}

#[test]
fn it_goes_through_a_thick_wall_layer_after_layer_losing_speed_to_each() {
    for by in [0.0, 0.001, 0.3, 0.45] {
        let mut world = at_a_wall(12, 100.0);
        aside(&mut world, by);
        let mut breaker = Strengths::new(weak_wall);
        run(&mut world, &mut breaker, 20);
        assert!(
            holed_where_the_ship_went(&breaker, 12),
            "{by}: {} broke",
            breaker.broken.len()
        );
        let state = world.state(SHIP).unwrap();
        // 12 layers, 5 a layer.
        let speed = state.linear_velocity[0];
        assert!((38.0..=45.0).contains(&speed), "{by}: going {speed}");
        assert!(
            state.position.in_voxels()[0] > 12.0,
            "{by}: {:?}",
            state.position.in_voxels()
        );
        // (One that lies across the voxels meets them unevenly, and may come out with a turn: 2 radians a second was the most seen.)
        assert!(
            state.angular_velocity.iter().all(|turn| turn.abs() < 3.0),
            "{by}: {state:?}"
        );
    }
}

#[test]
fn a_ship_that_turns_as_it_goes_through_does_not_catch_on_the_rim_of_its_hole() {
    // A slow punch through 3 layers with a turn: the ship's edges come against the sides of the hole it made, where Parry makes contacts that carry all of its momentum. (Counted
    // as they are, these two came back out of the wall they had holed.)
    for by in [0.05, 0.9] {
        let mut world = at_a_wall(3, 30.0);
        aside(&mut world, by);
        let mut state = world.state(SHIP).unwrap();
        state.angular_velocity = [0.0, 1.0, 0.0];
        world.set_state(SHIP, state).unwrap();
        let mut breaker = Strengths::new(weak_wall);
        run(&mut world, &mut breaker, 30);
        let state = world.state(SHIP).unwrap();
        assert!(
            state.linear_velocity[0] > 8.0 && state.position.in_voxels()[0] > 8.0,
            "{by}: going {:?} at {:?}",
            state.linear_velocity,
            state.position.in_voxels()
        );
    }
}

#[test]
fn a_wall_that_takes_it_stops_the_ship_and_does_not_break() {
    let mut world = at_a_wall(2, 100.0);
    let mut breaker = Strengths::new(|_| Some(1.0e9));
    run(&mut world, &mut breaker, 20);
    assert!(breaker.broken.is_empty());
    assert!(world.state(SHIP).unwrap().linear_velocity[0] < 1.0);
}

#[test]
fn the_ground_breaks_and_what_hit_it_goes_into_it() {
    let mut breaker = Strengths::new(|part| matches!(part, Part::Terrain(_)).then_some(5_000.0));
    let mut world = over_the_ground(&box_of([4, 4, 4]), 3.0, 60.0);
    run(&mut world, &mut breaker, 60);
    assert!(breaker.broken.len() >= 32, "{} broke", breaker.broken.len());
    let height = world.state(SHIP).unwrap().position.in_voxels()[1];
    assert!(height < -1.5, "it is at {height}");
}

#[test]
fn nothing_that_does_not_break_changes_a_bit_of_what_happens() {
    let hull = box_of([3, 2, 5]);
    let mut plainly = over_the_ground(&hull, 6.0, 30.0);
    let mut asked = over_the_ground(&hull, 6.0, 30.0);
    let mut breaker = Strengths::new(|_| None);
    for tick in 0..60 {
        plainly.step();
        asked.step_breaking(&mut breaker);
        assert_eq!(plainly.state_hash(), asked.state_hash(), "tick {tick}");
    }
}

#[test]
fn the_same_hit_breaks_the_same_voxels_and_moves_the_same_bits() {
    let run_once = || {
        let mut world = over_the_ground(&box_of([4, 3, 4]), 4.0, 45.0);
        let mut breaker = Strengths::new(|part| match part {
            Part::Body(..) => Some(60_000.0),
            Part::Terrain(_) => Some(50_000.0),
        });
        run(&mut world, &mut breaker, 60);
        (breaker.broken, world.state_hash())
    };
    let (broken, hash) = run_once();
    assert!(!broken.is_empty());
    assert_eq!((broken, hash), run_once());
}

/// A cube of 5 that comes down at `speed` on a single block that stands on its own, in space.
fn onto_a_point(speed: f64) -> BodyWorld {
    let mut world = BodyWorld::new(
        BrickCoordinate::ORIGIN,
        BodySettings {
            gravity: [0.0; 3],
            ..settings()
        },
    );
    add(
        &mut world,
        WALL,
        &box_of([1, 1, 1]),
        BodyKind::Fixed,
        resting([2.0, 0.0, 2.0], [0.0; 3]),
    );
    add(
        &mut world,
        SHIP,
        &box_of([5, 5, 5]),
        BodyKind::Dynamic,
        resting([0.0, 1.4, 0.0], [0.0, -speed, 0.0]),
    );
    world
}

#[test]
fn a_ship_set_down_gently_on_a_point_breaks_nothing_though_its_momentum_is_more_than_a_block_takes()
{
    // 125,000 voxel masses: at 7.5 it brings 937,500 down on the one block, which takes 100,000. Under the safe speed of 8 nothing of it counts.
    let mut breaker = Strengths::new(|_| Some(100_000.0));
    run(&mut onto_a_point(7.5), &mut breaker, 20);
    assert!(breaker.broken.is_empty(), "{:?}", breaker.broken);
    // Over it, all of it does.
    let mut breaker = Strengths::new(|_| Some(100_000.0));
    run(&mut onto_a_point(8.5), &mut breaker, 20);
    assert!(!breaker.broken.is_empty());
}

/// Rock everywhere.
struct Rock;

impl CollisionSource for Rock {
    fn collision_at(&mut self, _: VoxelCoordinate) -> Collision {
        Collision::Full
    }
}

#[test]
fn a_ship_made_inside_rock_is_not_crushed_by_what_squeezes_it_from_every_side() {
    // A hollow room of 7, one voxel thick, made in solid rock: it is pushed on from every side, and none of that is a weight or a hit.
    let mut hull = Hull::default();
    for x in 0..7 {
        for y in 0..7 {
            for z in 0..7 {
                if [x, y, z].iter().any(|&along| along == 0 || along == 6) {
                    hull = hull.with([x, y, z], [x + 1, y + 1, z + 1], Surface::ORDINARY);
                }
            }
        }
    }
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    for x in -1..1 {
        for y in -1..1 {
            for z in -1..1 {
                world.set_terrain_brick(BrickCoordinate::new(x, y, z), &mut Rock);
            }
        }
    }
    add(
        &mut world,
        SHIP,
        &hull,
        BodyKind::Dynamic,
        // Across the seams of the bricks of rock, whose boxes reach a little into one another.
        resting([-3.0, -3.0, -3.0], [0.0; 3]),
    );
    let mut breaker = Strengths::new(|_| Some(100_000.0));
    run(&mut world, &mut breaker, 60);
    assert!(breaker.broken.is_empty(), "{} broke", breaker.broken.len());
}

/// Level ground below y = 0, and a block at `at`.
struct Placed {
    at: VoxelCoordinate,
}

impl CollisionSource for Placed {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < 0 || voxel == self.at {
            Collision::Full
        } else {
            Collision::Empty
        }
    }
}

#[test]
fn a_block_placed_where_a_ship_stands_pushes_it_aside_and_breaks_nothing() {
    let mut breaks = Vec::new();
    // In the middle of its bottom, at a corner of it, and in its side.
    for at in [[5, 0, 5], [3, 0, 3], [3, 1, 4]] {
        let mut world = over_the_ground(&box_of([5, 3, 5]), 0.0, 0.0);
        run(&mut world, &mut Strengths::new(|_| None), 20);
        let mut source = Placed {
            at: VoxelCoordinate::new(at[0], at[1], at[2]),
        };
        let (brick, _) = source.at.split();
        world.set_terrain_brick(brick, &mut source);
        let mut breaker = Strengths::new(|_| Some(100_000.0));
        run(&mut world, &mut breaker, 60);
        if !breaker.broken.is_empty() {
            breaks.push(format!("{at:?}: {} broke", breaker.broken.len()));
        }
    }
    assert!(breaks.is_empty(), "{breaks:?}");
}

#[test]
fn a_loose_block_far_from_where_its_grid_begins_is_cut_into_no_more_steps_than_it_goes() {
    // A piece broken off keeps the places of its voxels in the ship it was of, so its block may be far from the origin of its grid. How far its points go in a tick is
    // by its distance from the centre of mass, not from there.
    let steps = |at: i128| {
        let mut world = BodyWorld::new(
            BrickCoordinate::ORIGIN,
            BodySettings {
                gravity: [0.0; 3],
                ..settings()
            },
        );
        let block = Hull::default().with([at, 0, 0], [at + 1, 1, 1], Surface::ORDINARY);
        let mut state = resting([-(at as f64), 5.0, 5.0], [0.0; 3]);
        state.angular_velocity = [0.0, 40.0, 0.0];
        world.add_body(SHIP, state, BodyKind::Dynamic).unwrap();
        let brick = VoxelCoordinate::new(at, 0, 0).split().0;
        world.set_brick(SHIP, brick, &mut block.clone()).unwrap();
        world.set_mass(SHIP, block.mass()).unwrap();
        for _ in 0..10 {
            world.step();
        }
        world.steps_taken()
    };
    // At 40 radians a second a block of one turns 0.87 voxels from its middle at 35 voxels a second: the 3 steps of any tick are enough, for one 50 voxels from where its
    // coordinates begin as for any other. (Taken from there it turned at 2,000 voxels a second, and had 24; beside the beginning, by the box of its chunk of 8, at 500.)
    assert_eq!([steps(0), steps(50)], [30, 30]);
}

#[test]
fn an_edge_that_comes_down_shares_its_hit_among_the_voxels_along_it() {
    // A beam of 8 by 3 by 3, turned an eighth of a turn about its length, comes down on the ground along one edge at 12 voxels a second: 72,000 voxel masses at 12 are
    // 864,000. The edge covers no area to speak of, and lies on 8 voxels of the beam: a share of 108,000 each, where one face would have all of it.
    let breaks = |takes: fn(Part) -> Option<f64>| {
        let mut state = resting([3.0, 2.8, 3.0], [0.0, -12.0, 0.0]);
        let eighth = std::f64::consts::FRAC_PI_8;
        state.orientation =
            Orientation::from_components([libm::sin(eighth), 0.0, 0.0, libm::cos(eighth)]).unwrap();
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, plain);
        add(
            &mut world,
            SHIP,
            &box_of([8, 3, 3]),
            BodyKind::Dynamic,
            state,
        );
        let mut breaker = Strengths::new(takes);
        run(&mut world, &mut breaker, 20);
        breaker.of_body(SHIP)
    };
    assert_eq!(
        breaks(|part| matches!(part, Part::Body(..)).then_some(200_000.0)),
        0
    );
    // (And it is a hit: what takes less than its share breaks.)
    assert!(breaks(|part| matches!(part, Part::Body(..)).then_some(10_000.0)) >= 8);
}

/// The dev sponge, rubber and waterbed of Cave.
const SOFT: [(&str, Squish); 3] = [
    (
        "sponge",
        Squish {
            depth: 500,
            sag: 130,
            damping: 1500,
            tilt_damping: 0,
            ..Squish::NONE
        },
    ),
    (
        "rubber",
        Squish {
            depth: 500,
            sag: 130,
            damping: 500,
            tilt_damping: 0,
            ..Squish::NONE
        },
    ),
    (
        "waterbed",
        Squish {
            depth: 800,
            sag: 200,
            damping: 80,
            tilt_damping: 50,
            ..Squish::NONE
        },
    ),
];

/// A hull on ground that is soft all over, `height` above it and still, with what each voxel takes.
fn on_soft_ground(
    squish: Squish,
    hull: &Hull,
    height: f64,
    speed: f64,
    takes: fn(Part) -> Option<f64>,
    ticks: usize,
) -> Strengths {
    // (A function pointer cannot hold the squish, so the three there are and the firm one each have their own.)
    let ground: fn(VoxelCoordinate) -> Surface = match (squish.sag, squish.damping) {
        (130, 1500) => |_| giving(SOFT[0].1),
        (130, 500) => |_| giving(SOFT[1].1),
        (200, 80) => |_| giving(SOFT[2].1),
        (10, _) => |_| giving(FIRM),
        _ => panic!("no ground of {squish:?}"),
    };
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
    make_ground(&mut world, ground);
    add(
        &mut world,
        SHIP,
        hull,
        BodyKind::Dynamic,
        resting([3.0, height, 3.0], [0.0, -speed, 0.0]),
    );
    let mut breaker = Strengths::new(takes);
    breaker.ground = ground;
    run(&mut world, &mut breaker, ticks);
    breaker
}

fn giving(squish: Squish) -> Surface {
    Surface {
        squish,
        ..Surface::ORDINARY
    }
}

/// So firm that a hit on it is over in a few ticks, and as deep as a block may be.
const FIRM: Squish = Squish {
    depth: 900,
    sag: 10,
    damping: 300,
    tilt_damping: 0,
    ..Squish::NONE
};

fn ship_alone(part: Part) -> bool {
    matches!(part, Part::Body(..))
}

#[test]
fn a_weight_that_rests_on_soft_blocks_crushes_what_takes_less_than_it_and_not_what_takes_more() {
    // 4 high: 1,000 through each face every tick, all of it carried by the springs.
    let cube = box_of([4, 4, 4]);
    for (name, squish) in SOFT {
        let strong = on_soft_ground(squish, &cube, 0.0, 0.0, |_| Some(1_300.0), 400);
        assert!(strong.broken.is_empty(), "{name}: {:?}", strong.broken);

        let weak = on_soft_ground(
            squish,
            &cube,
            0.0,
            0.0,
            |part| ship_alone(part).then_some(700.0),
            400,
        );
        assert!(
            weak.of_body(SHIP) >= 16,
            "{name}: the bottom of it is crushed: {:?}",
            weak.broken
        );
    }
}

#[test]
fn the_soft_blocks_themselves_are_crushed_under_too_much() {
    let weak = on_soft_ground(
        SOFT[1].1,
        &box_of([4, 4, 4]),
        0.0,
        0.0,
        |part| (!ship_alone(part)).then_some(700.0),
        200,
    );
    assert!(weak.broken.len() >= 16, "{:?}", weak.broken);
    assert!(weak.broken.iter().all(|&part| !ship_alone(part)));
}

#[test]
fn what_the_springs_and_the_bottom_carry_between_them_is_counted_together() {
    // 12 high: 3,000 through each face every tick, of which rubber's springs hold no more than 1,900 before it is solid. Let settle first, so that it is the weight that
    // breaks or does not and not the bump of reaching the bottom.
    let settled = |takes: fn(Part) -> Option<f64>| {
        let ground: fn(VoxelCoordinate) -> Surface = |_| giving(SOFT[1].1);
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings());
        make_ground(&mut world, ground);
        let tower = box_of([4, 12, 4]);
        add(
            &mut world,
            SHIP,
            &tower,
            BodyKind::Dynamic,
            resting([3.0, 0.0, 3.0], [0.0; 3]),
        );
        world.set_can_sleep(SHIP, false).unwrap();
        for _ in 0..200 {
            world.step();
        }
        let mut breaker = Strengths::new(takes);
        breaker.ground = ground;
        run(&mut world, &mut breaker, 20);
        breaker
    };
    // The springs alone would put 1,900 through a face, and the bottom alone 1,100.
    let weak = settled(|part| ship_alone(part).then_some(2_700.0));
    assert!(weak.of_body(SHIP) >= 16, "{:?}", weak.broken);
    let strong = settled(|part| ship_alone(part).then_some(3_300.0));
    assert!(strong.broken.is_empty(), "{:?}", strong.broken);
}

#[test]
fn a_slow_landing_on_soft_blocks_breaks_nothing_that_the_weight_alone_would_not() {
    // (On hard ground only the weight counts below the safe speed, so a cushion must not make such a landing more dangerous, though its spring pushes several times the
    // weight while it stops what lands.) Dropped 1 and 5 voxels, which is 3 and 7 voxels a second.
    let cube = box_of([4, 4, 4]);
    for (name, squish) in SOFT {
        for height in [0.0, 1.0, 5.0] {
            let broken = on_soft_ground(squish, &cube, height, 0.0, |_| Some(1_300.0), 400).broken;
            assert!(broken.is_empty(), "{name} from {height}: {broken:?}");
        }
    }
}

#[test]
fn a_hit_on_soft_blocks_counts_what_they_push_with_while_they_stop_it() {
    // 4 high at 12, on ground that stops it within its depth over a few ticks: on hard ground 48,000 would go through each face at once.
    let cube = box_of([4, 4, 4]);
    let hit = |takes: fn(Part) -> Option<f64>| on_soft_ground(FIRM, &cube, 0.1, 12.0, takes, 40);
    let weak = hit(|part| ship_alone(part).then_some(10_000.0));
    assert!(weak.of_body(SHIP) >= 16, "{:?}", weak.broken);
    // And the cushion spreads it: what a hard landing would break is left whole.
    let strong = hit(|part| ship_alone(part).then_some(44_000.0));
    assert!(strong.broken.is_empty(), "{:?}", strong.broken);
    let mut hard = Strengths::new(|part| ship_alone(part).then_some(44_000.0));
    run(&mut over_the_ground(&cube, 0.1, 12.0), &mut hard, 40);
    assert!(hard.of_body(SHIP) >= 16, "{:?}", hard.broken);
}
