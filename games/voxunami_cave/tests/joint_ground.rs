//! A structure built on the ground of a planet and joined to it by two joint blocks that face each other is made a car by `/joint unlock`, with no `/ship create`, and stays held to the ground by a
//! ball joint (`docs/decisions/joints-and-cars.md`, "A structure on the ground becomes a car with `/joint unlock`").

mod common;

use common::docking::{Look, PLAIN, Placed, a_planet_under_the_patch, blocks_of, ships, stone};
use common::joints::{
    Report, axle_block, axle_end_toward, ball_end_toward, hinge_block, hinge_end_toward,
    joint_block, pairs_the_world_has_as_coupled, turn_of_the_second_in_the_first, until_coupled,
    world_of,
};
use common::{Player, Scene, length, say, ship_id, tick_and_follow};
use server::GridView;
use voxel_space::{FaceDirection, GridId, VoxelCoordinate};
use voxunami_cave::content::CaveContent;

/// The top of the ground of the patch is the voxel at this height of the planet (`a_planet_under_the_patch`).
const GROUND: i128 = 63_679;

/// A planet with the ground that it makes, and on it at x 1, z 6 two joint blocks facing each other (the lower one's ball end up, the upper one's down) with three stones on the upper one:
/// the structure. A player flies beside it. The planet is ship 0.
fn a_structure_on_the_ground() -> (Scene, Player, GridId, Report) {
    a_structure_joined_to_the_ground_by(
        joint_block(),
        ball_end_toward(FaceDirection::PositiveY),
        ball_end_toward(FaceDirection::NegativeY),
    )
}

/// The same structure, joined to the ground by these two blocks as they are turned (the lower looks up and the upper looks down).
fn a_structure_joined_to_the_ground_by(
    block: u32,
    lower: Look,
    upper: Look,
) -> (Scene, Player, GridId, Report) {
    a_planet_with(vec![
        ([1, GROUND + 1, 6], block, lower),
        ([1, GROUND + 2, 6], block, upper),
        ([1, GROUND + 3, 6], stone(), PLAIN),
        ([2, GROUND + 3, 6], stone(), PLAIN),
        ([1, GROUND + 3, 7], stone(), PLAIN),
    ])
}

/// The planet, with these blocks built on it (voxels of the planet) and a player flying beside them.
fn a_planet_with(blocks: Vec<Placed>) -> (Scene, Player, GridId, Report) {
    let (mut scene, report) = Scene::reporting();
    let centre = a_planet_under_the_patch(&mut scene);
    let planet = ship_id(0);
    let mut player = scene
        .rig
        .join([3.0, centre + GROUND as f64 + 6.0, 6.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    let content = CaveContent::new();
    let (block_channel, state_channel, orientation_channel) = (
        content.block_channel(),
        content.state_channel(),
        content.orientation_channel(),
    );
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        for ([x, y, z], block, look) in blocks {
            let at = VoxelCoordinate::new(x, y, z);
            view.set(state_channel, at, look.state).unwrap();
            view.set(orientation_channel, at, look.orientation).unwrap();
            view.set(block_channel, at, block).unwrap();
        }
    });
    tick_and_follow(&mut scene, &mut player, 3);
    (scene, player, planet, Box::new(report))
}

fn block_of_the_planet(scene: &mut Scene, at: [i128; 3]) -> u32 {
    let found = std::sync::Arc::new(std::sync::Mutex::new(u32::MAX));
    let slot = std::sync::Arc::clone(&found);
    let channel = CaveContent::new().block_channel();
    scene.run(move |world| {
        *slot.lock().unwrap() = world
            .grid(ship_id(0))
            .unwrap()
            .get(channel, VoxelCoordinate::new(at[0], at[1], at[2]))
            .unwrap();
    });
    std::mem::take(&mut *found.lock().unwrap())
}

#[test]
fn unlock_cuts_the_structure_that_is_not_ground_out_of_the_planet_as_a_car_and_leaves_the_ground_end()
 {
    let (mut scene, mut player, planet, _report) = a_structure_on_the_ground();
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(
        reply.contains("unlocked ship 0: ship 1 is cut out of it"),
        "{reply}"
    );
    let cars: Vec<GridId> = ships(&scene)
        .into_iter()
        .filter(|id| *id != planet)
        .collect();
    assert_eq!(cars.len(), 1, "one car, made of the structure: {cars:?}");
    let car = blocks_of(&scene, cars[0]);
    assert_eq!(
        car.len(),
        4,
        "the upper joint and the three stones: {car:?}"
    );
    assert!(car.values().any(|(block, ..)| *block == joint_block()));
    // The planet keeps the lower joint (the ground end) and its ground, and the cells of the car are air.
    assert_eq!(
        block_of_the_planet(&mut scene, [1, GROUND + 1, 6]),
        joint_block()
    );
    for at in [
        [1, GROUND + 2, 6],
        [1, GROUND + 3, 6],
        [2, GROUND + 3, 6],
        [1, GROUND + 3, 7],
    ] {
        assert_eq!(block_of_the_planet(&mut scene, at), 0, "{at:?}");
    }
    assert_ne!(block_of_the_planet(&mut scene, [1, GROUND, 6]), 0);
}

#[test]
fn a_pair_of_joint_ends_with_both_sides_on_the_ground_is_not_unlocked() {
    // Two joints side by side on the ground, facing each other, each with a stone on it that stands on the ground: neither side would leave.
    let (mut scene, mut player, planet, _report) = a_planet_with(vec![
        (
            [1, GROUND + 1, 6],
            joint_block(),
            ball_end_toward(FaceDirection::PositiveX),
        ),
        (
            [2, GROUND + 1, 6],
            joint_block(),
            ball_end_toward(FaceDirection::NegativeX),
        ),
    ]);
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(
        reply.contains("could not unlock") && reply.contains("ground"),
        "{reply}"
    );
    assert_eq!(ships(&scene), vec![planet], "nothing left the planet");
    assert_eq!(
        block_of_the_planet(&mut scene, [1, GROUND + 1, 6]),
        joint_block()
    );
    assert_eq!(
        block_of_the_planet(&mut scene, [2, GROUND + 1, 6]),
        joint_block()
    );
}

#[test]
fn when_neither_side_stands_on_the_ground_the_smaller_one_is_the_car() {
    // A pair over the ground, in the air: five stones on the lower joint and one on the upper.
    let mut blocks = vec![
        (
            [1, GROUND + 11, 6],
            joint_block(),
            ball_end_toward(FaceDirection::PositiveY),
        ),
        (
            [1, GROUND + 12, 6],
            joint_block(),
            ball_end_toward(FaceDirection::NegativeY),
        ),
        ([1, GROUND + 13, 6], stone(), PLAIN),
    ];
    for y in 6..11 {
        blocks.push(([1, GROUND + y, 6], stone(), PLAIN));
    }
    let (mut scene, mut player, planet, _report) = a_planet_with(blocks);
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(reply.contains("unlocked"), "{reply}");
    let cars: Vec<GridId> = ships(&scene)
        .into_iter()
        .filter(|id| *id != planet)
        .collect();
    assert_eq!(cars.len(), 1, "{cars:?}");
    assert_eq!(
        blocks_of(&scene, cars[0]).len(),
        2,
        "the upper joint and its stone (the smaller side)"
    );
    assert_eq!(
        block_of_the_planet(&mut scene, [1, GROUND + 11, 6]),
        joint_block()
    );
    assert_eq!(block_of_the_planet(&mut scene, [1, GROUND + 7, 6]), stone());
}

#[test]
fn the_car_is_coupled_to_the_end_in_the_ground_and_stays_joined_to_it_as_it_swings() {
    let (mut scene, mut player, planet, report) = a_structure_on_the_ground();
    say(&mut scene, &mut player, "/joint unlock");
    let car = ships(&scene).into_iter().find(|id| *id != planet).unwrap();
    until_coupled(&mut scene, &mut player, &report, 1, 300);
    assert_eq!(
        pairs_the_world_has_as_coupled(&mut scene),
        [(planet, car)].into_iter().collect()
    );
    // The planet's own pull is on the structure, which stands on its joint: it tips and swings about the ball, and the ball stays where it was joined (the two pivots are one place).
    tick_and_follow(&mut scene, &mut player, 200);
    let pivot_of_the_car = world_of(&scene, car, [0.5, 0.0, 0.5]);
    let pivot_of_the_planet = world_of(&scene, planet, [1.5, GROUND as f64 + 2.0, 6.5]);
    let apart = common::length(common::joints::minus(pivot_of_the_car, pivot_of_the_planet));
    assert!(
        apart < 1e-6,
        "the pivots are {apart} voxels apart: the car is not held to the ground end"
    );
    let upright = scene
        .rig
        .server
        .world()
        .grids()
        .get(car)
        .unwrap()
        .pose
        .rotation_matrix()[1][1];
    assert!(
        upright < 0.9,
        "the car has not tipped over (a ball turns freely): its up is {upright} of the way up"
    );
}

/// A structure on the ground, made a car and coupled to the ground end (the planet is ship 0, the car ship 1).
fn a_car_joined_to_the_ground() -> (Scene, Player, GridId, GridId, Report) {
    let (mut scene, mut player, planet, report) = a_structure_on_the_ground();
    say(&mut scene, &mut player, "/joint unlock");
    let car = ships(&scene).into_iter().find(|id| *id != planet).unwrap();
    until_coupled(&mut scene, &mut player, &report, 1, 300);
    (scene, player, planet, car, report)
}

/// How far up the up of the car looks: 1 when it stands as it was built.
fn uprightness(scene: &Scene, car: GridId) -> f64 {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(car)
        .unwrap()
        .pose
        .rotation_matrix()[1][1]
}

#[test]
fn a_car_that_is_immobilized_on_the_ground_stands_where_it_is_and_one_that_is_mobilized_tips_over()
{
    let (mut scene, mut player, _planet, car, _report) = a_car_joined_to_the_ground();
    let reply = say(&mut scene, &mut player, "/joint immobilize 0");
    assert!(reply.contains("immobilized"), "{reply}");
    let before = uprightness(&scene, car);
    tick_and_follow(&mut scene, &mut player, 200);
    assert!(
        (uprightness(&scene, car) - before).abs() < 1e-3,
        "a rigid joint holds the car: {before} then {}",
        uprightness(&scene, car)
    );
    let reply = say(&mut scene, &mut player, "/joint mobilize");
    assert!(reply.contains("mobilized"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 200);
    assert!(
        uprightness(&scene, car) < 0.9,
        "it tips over when it is let turn"
    );
}

#[test]
fn decoupling_a_car_from_the_ground_lets_it_go_and_it_is_not_coupled_again_while_it_is_held_apart()
{
    let (mut scene, mut player, _planet, car, report) = a_car_joined_to_the_ground();
    let reply = say(&mut scene, &mut player, "/joint decouple");
    assert!(reply.contains("decoupled"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 100);
    assert_eq!(report().couplings, 0);
    assert!(pairs_the_world_has_as_coupled(&mut scene).is_empty());
    // It is free: the pivots go apart as it falls.
    let pivot_of_the_car = world_of(&scene, car, [0.5, 0.0, 0.5]);
    let pivot_of_the_planet = world_of(&scene, ship_id(0), [1.5, GROUND as f64 + 2.0, 6.5]);
    assert!(
        common::length(common::joints::minus(pivot_of_the_car, pivot_of_the_planet)) > 0.05,
        "the car is still where it was joined"
    );
}

#[test]
fn a_car_joined_to_the_ground_is_joined_again_by_the_bodies_after_the_world_is_saved_and_loaded() {
    let (scene, _player, planet, car, _report) = a_car_joined_to_the_ground();
    let (mut scene, report) = scene.restarted_reporting();
    // (A planet comes out of its file in the tick after the world is loaded; the bodies couple the ends that are together and are saved as a pair.)
    scene.ticks(60);
    assert_eq!(report().couplings, 1, "the bodies have the joint again");
    assert_eq!(
        pairs_the_world_has_as_coupled(&mut scene),
        [(planet, car)].into_iter().collect()
    );
    scene.ticks(100);
    let pivot_of_the_car = world_of(&scene, car, [0.5, 0.0, 0.5]);
    let pivot_of_the_planet = world_of(&scene, planet, [1.5, GROUND as f64 + 2.0, 6.5]);
    assert!(
        common::length(common::joints::minus(pivot_of_the_car, pivot_of_the_planet)) < 1e-6,
        "the car is held to the ground end again"
    );
}

#[test]
fn a_car_joined_to_the_ground_is_put_away_when_no_one_is_near_and_is_joined_again_when_someone_comes_back()
 {
    let (mut scene, mut player, planet, car, report) = a_car_joined_to_the_ground();
    let (eyes_x, eyes_y, eyes_z) = (3.0, GROUND as f64 - 63_680.0 + 6.0 + 399.0, 6.0);
    // Ships are kept by their distance from the players (the scenes keep them wherever they are, and the car is put in a file when nobody is within 300 voxels).
    scene
        .rig
        .server
        .set_ship_settings(server::ShipSettings::new(100.0, 300.0).unwrap());
    tick_and_follow(&mut scene, &mut player, 5);
    assert_eq!(report().couplings, 1, "nobody has gone");
    // A stone is built on the planet far from the car, and the player goes there: the planet's box reaches from the car to that stone, so the player is inside it, and what
    // is near the planet is not near the car (a car coupled to the ground is kept by its own distance).
    let stone_block = stone();
    let (block_channel, state_channel, orientation_channel) = (
        CaveContent::new().block_channel(),
        CaveContent::new().state_channel(),
        CaveContent::new().orientation_channel(),
    );
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        let at = VoxelCoordinate::new(5_000, GROUND, 6);
        view.set(state_channel, at, 0).unwrap();
        view.set(orientation_channel, at, 0).unwrap();
        view.set(block_channel, at, stone_block).unwrap();
    });
    player.send_command(&format!("/tp 5000 {} {eyes_z}", eyes_y + 1.0));
    tick_and_follow(&mut scene, &mut player, 200);
    assert_eq!(
        report().couplings,
        0,
        "the car's joint is gone with its body"
    );
    assert_eq!(
        pairs_the_world_has_as_coupled(&mut scene),
        [(planet, car)].into_iter().collect(),
        "the pair is remembered"
    );
    // Back.
    player.send_command(&format!("/tp {eyes_x} {eyes_y} {eyes_z}"));
    tick_and_follow(&mut scene, &mut player, 300);
    assert_eq!(report().couplings, 1, "joined again");
    let pivot_of_the_car = world_of(&scene, car, [0.5, 0.0, 0.5]);
    let pivot_of_the_planet = world_of(&scene, planet, [1.5, GROUND as f64 + 2.0, 6.5]);
    assert!(
        common::length(common::joints::minus(pivot_of_the_car, pivot_of_the_planet)) < 1e-6,
        "the car is held to the ground end again"
    );
}

#[test]
fn when_the_ground_end_is_dug_out_the_coupling_and_its_ball_are_gone_and_the_car_is_free() {
    let (mut scene, mut player, planet, car, report) = a_car_joined_to_the_ground();
    tick_and_follow(&mut scene, &mut player, 3);
    let balls = |scene: &Scene| {
        scene
            .rig
            .server
            .world()
            .entities()
            .iter()
            .filter(|entity| entity.kind == grid_bodies::joint_ball_kind())
            .count()
    };
    assert_eq!(balls(&scene), 1);
    let content = CaveContent::new();
    let (block_channel, state_channel, orientation_channel) = (
        content.block_channel(),
        content.state_channel(),
        content.orientation_channel(),
    );
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        let at = VoxelCoordinate::new(1, GROUND + 1, 6);
        view.set(block_channel, at, 0).unwrap();
        view.set(state_channel, at, 0).unwrap();
        view.set(orientation_channel, at, 0).unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 5);
    assert_eq!(report().couplings, 0, "no end, no coupling");
    assert_eq!(balls(&scene), 0, "and no ball");
    assert!(pairs_the_world_has_as_coupled(&mut scene).is_empty());
    let _ = car;
}

#[test]
fn a_ship_made_over_the_ground_end_is_pulled_to_it_and_coupled_and_the_planet_does_not_move() {
    // One joint block on the ground (ball end up), and a car of a joint (ball end down) and a stone, made two voxels over it and weightless in the planet's pull.
    let (mut scene, mut player, planet, report) = a_planet_with(vec![(
        [1, GROUND + 1, 6],
        joint_block(),
        ball_end_toward(FaceDirection::PositiveY),
    )]);
    // (The planet pulls with next to nothing, so that the pull of the ends, which is 10 kN at most, is what moves the car.)
    scene.run(move |world| {
        let mut terrain = world.data().grids().get(planet).unwrap().terrain.unwrap();
        terrain.mass = 1.0;
        world.set_grid_terrain(planet, terrain).unwrap();
    });
    let planet_before = scene.rig.server.world().grids().get(planet).unwrap().pose;
    let centre = 399.0 - 63_680.0;
    common::docking::make(
        &mut scene,
        common::joints::pose(1.0, centre + 63_681.0 + 1.0, 6.0),
        false,
        vec![
            (
                [0, 0, 0],
                joint_block(),
                ball_end_toward(FaceDirection::NegativeY),
            ),
            ([0, 1, 0], stone(), PLAIN),
        ],
    );
    let car = ship_id(1);
    until_coupled(&mut scene, &mut player, &report, 1, 600);
    assert_eq!(
        pairs_the_world_has_as_coupled(&mut scene),
        [(planet, car)].into_iter().collect()
    );
    let planet_after = scene.rig.server.world().grids().get(planet).unwrap().pose;
    assert_eq!(planet_before, planet_after, "the ground did not move");
    tick_and_follow(&mut scene, &mut player, 100);
    let pivot_of_the_car = world_of(&scene, car, [0.5, 0.0, 0.5]);
    let pivot_of_the_planet = world_of(&scene, planet, [1.5, GROUND as f64 + 2.0, 6.5]);
    assert!(
        common::length(common::joints::minus(pivot_of_the_car, pivot_of_the_planet)) < 1e-6,
        "the car is held to the ground end"
    );
}

#[test]
fn lock_writes_the_car_back_into_the_planet_and_unlock_makes_the_same_car_again() {
    let (mut scene, mut player, planet, car, report) = a_car_joined_to_the_ground();
    let car_blocks = blocks_of(&scene, car);
    let reply = say(&mut scene, &mut player, "/joint lock");
    assert!(reply.contains("locking"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 60);
    assert_eq!(report().locks_made, 1);
    assert_eq!(
        ships(&scene),
        vec![planet],
        "the car is part of the planet again"
    );
    assert_eq!(
        block_of_the_planet(&mut scene, [1, GROUND + 2, 6]),
        joint_block()
    );
    for at in [[1, GROUND + 3, 6], [2, GROUND + 3, 6], [1, GROUND + 3, 7]] {
        assert_eq!(block_of_the_planet(&mut scene, at), stone(), "{at:?}");
    }
    // The ground end is still there, and nothing is coupled.
    assert_eq!(
        block_of_the_planet(&mut scene, [1, GROUND + 1, 6]),
        joint_block()
    );
    assert!(pairs_the_world_has_as_coupled(&mut scene).is_empty());
    // And a car again with the unlock: the same blocks.
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(reply.contains("unlocked"), "{reply}");
    let again = ships(&scene)
        .into_iter()
        .find(|id| *id != planet)
        .expect("a car");
    assert_eq!(blocks_of(&scene, again), car_blocks);
}

#[test]
fn the_joint_to_the_ground_has_one_ball_aboard_the_planet_that_is_the_rigid_colour_when_it_is_immobilized()
 {
    let (mut scene, mut player, planet, _car, _report) = a_car_joined_to_the_ground();
    let balls = |scene: &Scene| -> Vec<(GridId, bool)> {
        scene
            .rig
            .server
            .world()
            .entities()
            .iter()
            .filter(|entity| entity.kind == grid_bodies::joint_ball_kind())
            .map(|entity| {
                let rigid = entity
                    .components
                    .get::<grid_bodies::JointRigid>()
                    .expect("the component can be read")
                    .expect("a ball has it")
                    .0;
                (entity.pose.grid, rigid)
            })
            .collect()
    };
    tick_and_follow(&mut scene, &mut player, 3);
    assert_eq!(balls(&scene), vec![(planet, false)]);
    say(&mut scene, &mut player, "/joint immobilize 0");
    tick_and_follow(&mut scene, &mut player, 3);
    assert_eq!(balls(&scene), vec![(planet, true)]);
}

#[test]
fn two_joint_ends_that_face_each_other_on_the_ground_have_a_rigid_ball_before_anything_is_said_or_done()
 {
    let (mut scene, mut player, planet, _report) = a_structure_on_the_ground();
    tick_and_follow(&mut scene, &mut player, 3);
    let balls: Vec<_> = scene
        .rig
        .server
        .world()
        .entities()
        .iter()
        .filter(|entity| entity.kind == grid_bodies::joint_ball_kind())
        .map(|entity| {
            (
                entity.pose.grid,
                entity
                    .components
                    .get::<grid_bodies::JointRigid>()
                    .expect("the component can be read")
                    .expect("a ball has it")
                    .0,
            )
        })
        .collect();
    assert_eq!(balls, vec![(planet, true)]);
}

#[test]
fn two_hinge_ends_that_face_each_other_on_the_ground_have_a_rigid_cylinder_and_no_ball_and_the_car_cut_out_of_them_is_coupled_as_a_hinge()
 {
    let (mut scene, mut player, planet, report) = a_structure_joined_to_the_ground_by(
        hinge_block(),
        hinge_end_toward(FaceDirection::PositiveY, FaceDirection::PositiveX),
        hinge_end_toward(FaceDirection::NegativeY, FaceDirection::PositiveX),
    );
    let drawn = |scene: &Scene, kind: namespaced_id::NamespacedId| -> Vec<(GridId, bool)> {
        scene
            .rig
            .server
            .world()
            .entities()
            .iter()
            .filter(|entity| entity.kind == kind)
            .map(|entity| {
                (
                    entity.pose.grid,
                    entity
                        .components
                        .get::<grid_bodies::JointRigid>()
                        .expect("the component can be read")
                        .expect("it has the mark")
                        .0,
                )
            })
            .collect()
    };
    tick_and_follow(&mut scene, &mut player, 3);
    assert_eq!(
        drawn(&scene, grid_bodies::joint_hinge_kind()),
        vec![(planet, true)]
    );
    assert!(drawn(&scene, grid_bodies::joint_ball_kind()).is_empty());
    // Cut out as a car, it is coupled to the ground end as a hinge, whose cylinder is aboard the planet still, and turns now.
    say(&mut scene, &mut player, "/joint unlock");
    until_coupled(&mut scene, &mut player, &report, 1, 300);
    tick_and_follow(&mut scene, &mut player, 3);
    assert_eq!(report().hinges, 1);
    assert_eq!(
        drawn(&scene, grid_bodies::joint_hinge_kind()),
        vec![(planet, false)]
    );
    assert!(drawn(&scene, grid_bodies::joint_ball_kind()).is_empty());
}

/// How far the car's turn, in the axes of the ground, is from a turn about x (the entries that join x to y or to z, the greatest), and how far it has tipped about x (the sine of the angle).
fn turn_off_the_line_and_tip(scene: &Scene, car: GridId) -> (f64, f64) {
    let turn = turn_of_the_second_in_the_first(scene, ship_id(0), car);
    let off = [(0, 1), (0, 2), (1, 0), (2, 0)]
        .into_iter()
        .map(|(row, column)| turn[row][column].abs())
        .fold(0.0, f64::max);
    (off, turn[2][1].abs())
}

/// The structure joined by two blocks, cut out by `/joint unlock` and left to stand on its joint under the planet's pull for ten seconds: how it turned (`turn_off_the_line_and_tip`).
fn how_the_structure_turns_on_its_joint(block: u32, lower: Look, upper: Look) -> (f64, f64) {
    let (mut scene, mut player, planet, report) =
        a_structure_joined_to_the_ground_by(block, lower, upper);
    say(&mut scene, &mut player, "/joint unlock");
    let car = ships(&scene).into_iter().find(|id| *id != planet).unwrap();
    until_coupled(&mut scene, &mut player, &report, 1, 300);
    tick_and_follow(&mut scene, &mut player, 200);
    turn_off_the_line_and_tip(&scene, car)
}

#[test]
fn a_car_cut_out_of_the_ground_by_two_hinges_tips_about_the_line_of_the_hinges_and_no_other_and_by_two_balls_about_every_axis()
 {
    let (off, tip) = how_the_structure_turns_on_its_joint(
        hinge_block(),
        hinge_end_toward(FaceDirection::PositiveY, FaceDirection::PositiveX),
        hinge_end_toward(FaceDirection::NegativeY, FaceDirection::PositiveX),
    );
    assert!(tip > 0.1, "the structure tipped about the line by {tip}");
    assert!(
        off < 0.02,
        "a hinge on the ground turns about its line only: {off}"
    );
    // The control, which is what makes the test a test: the same structure on balls turns about the other axes as well (the stones are off the ball in x and in z).
    let (ball_off, _) = how_the_structure_turns_on_its_joint(
        joint_block(),
        ball_end_toward(FaceDirection::PositiveY),
        ball_end_toward(FaceDirection::NegativeY),
    );
    assert!(ball_off > 0.05, "{ball_off}");
}

#[test]
fn a_car_cut_out_of_the_ground_by_two_axles_spins_about_the_upright_and_nothing_else() {
    let (mut scene, mut player, planet, report) = a_structure_joined_to_the_ground_by(
        axle_block(),
        axle_end_toward(FaceDirection::PositiveY),
        axle_end_toward(FaceDirection::NegativeY),
    );
    say(&mut scene, &mut player, "/joint unlock");
    let car = ships(&scene).into_iter().find(|id| *id != planet).unwrap();
    until_coupled(&mut scene, &mut player, &report, 1, 300);
    assert_eq!(report().axles, 1);
    scene.run(move |world| {
        world
            .set_grid_velocity(car, [0.0; 3], [0.5, 0.8, 0.5])
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 40);
    let turn = turn_of_the_second_in_the_first(&scene, planet, car);
    let off = [(0, 1), (1, 0), (1, 2), (2, 1)]
        .into_iter()
        .map(|(row, column)| turn[row][column].abs())
        .fold(0.0, f64::max);
    assert!(
        off < 0.02,
        "an axle on the ground turns about its line only: {turn:?}"
    );
    assert!(
        turn[0][2].abs() > 0.1 || turn[0][0] < 0.9,
        "and it does turn: {turn:?}"
    );
}

/// A rod of stones held out level from a pillar by an axle, as a player makes it: the pillar and the rod joined by two axle blocks that face each other, then `/joint unlock`.
/// The rod, coupled, is returned with the player and the planet.
fn a_rod_held_out_on_an_axle(rod: i128) -> (Scene, Player, GridId, Report) {
    const UP: i128 = 12;
    let level = GROUND + UP;
    let mut blocks: Vec<Placed> = (1..UP)
        .map(|y| ([1, GROUND + y, 6], stone(), PLAIN))
        .collect();
    blocks.push((
        [1, level, 6],
        axle_block(),
        axle_end_toward(FaceDirection::PositiveX),
    ));
    blocks.push((
        [2, level, 6],
        axle_block(),
        axle_end_toward(FaceDirection::NegativeX),
    ));
    blocks.extend((3..3 + rod).map(|x| ([x, level, 6], stone(), PLAIN)));
    let (mut scene, mut player, planet, report) = a_planet_with(blocks);
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(reply.contains("unlocked"), "{reply}");
    until_coupled(&mut scene, &mut player, &report, 1, 300);
    tick_and_follow(&mut scene, &mut player, 20);
    (scene, player, planet, report)
}

/// The ship that has the axle block: the rod, whatever number it has (a ship that is cut in two gives both parts numbers of their own).
fn the_rod(scene: &Scene, planet: GridId) -> GridId {
    ships(scene)
        .into_iter()
        .filter(|id| *id != planet)
        .find(|id| {
            blocks_of(scene, *id)
                .values()
                .any(|(block, ..)| *block == axle_block())
        })
        .expect("the rod is there")
}

/// Reported from play (2026-12-07): blocks broken off the end of a rod on an axle fall as ships of their own, and the moment they reached the ground the rod bounced on its
/// axle, up and down, which an axle does not allow (52 radians a second across it in one tick, and 2 degrees off level, in this scene).
#[test]
fn a_rod_on_an_axle_does_not_stir_when_the_blocks_broken_off_its_end_reach_the_ground() {
    let (mut scene, mut player, planet, report) = a_rod_held_out_on_an_axle(16);
    let rod = the_rod(&scene, planet);
    let far_end = blocks_of(&scene, rod)
        .keys()
        .max_by_key(|voxel| voxel.x())
        .copied()
        .unwrap();
    let cut = VoxelCoordinate::new(far_end.x() - 3, far_end.y(), far_end.z());
    let content = CaveContent::new();
    let (channel, air) = (content.block_channel(), content.blocks.air);
    scene.run(move |world| {
        world.grid(rod).unwrap().set(channel, cut, air).unwrap();
    });
    let height = |scene: &Scene, id: GridId| {
        let some_block = *blocks_of(scene, id).keys().next().unwrap();
        world_of(
            scene,
            id,
            [
                some_block.x() as f64 + 0.5,
                some_block.y() as f64 + 0.5,
                some_block.z() as f64 + 0.5,
            ],
        )[1]
    };
    let mut broken_off_at = None;
    let mut fallen: f64 = 0.0;
    for tick in 0..100 {
        tick_and_follow(&mut scene, &mut player, 1);
        let rod = the_rod(&scene, planet);
        let ship = scene.rig.server.world().grids().get(rod).unwrap();
        let turn = ship.pose.rotation_matrix();
        let spin = ship.angular_velocity;
        // The rod lies along its own x, which is the world's: how far its length is from that, and how fast it turns about the other two.
        let out_of_line = libm::hypot(turn[1][0], turn[2][0]);
        let across = libm::hypot(spin[1], spin[2]);
        assert!(
            out_of_line < 1e-5 && across < 1e-3,
            "tick {tick} after the break: the rod is {out_of_line} out of line and turns at {across} across its axle"
        );
        if let Some(piece) = ships(&scene)
            .into_iter()
            .find(|id| *id != planet && *id != rod)
        {
            let start = *broken_off_at.get_or_insert_with(|| height(&scene, piece));
            fallen = fallen.max(start - height(&scene, piece));
        }
    }
    assert!(
        fallen > 8.0,
        "what was broken off fell only {fallen} voxels: it did not reach the ground"
    );
    assert_eq!((report().couplings, report().axles), (1, 1));
}

/// A rod of four blocks held two voxels over the ground between two pillars: an axle at each end of the rod, facing an axle on top of a pillar, both pairs locked as built (the rod is blocks of the
/// planet until it is unlocked).
fn a_rod_between_two_pillars() -> (Scene, Player, GridId, Report) {
    let mut blocks: Vec<Placed> = Vec::new();
    for x in [1, 6] {
        blocks.push(([x, GROUND + 1, 6], stone(), PLAIN));
        blocks.push(([x, GROUND + 2, 6], stone(), PLAIN));
    }
    for (x, end) in [
        (1, FaceDirection::PositiveX),
        (2, FaceDirection::NegativeX),
        (5, FaceDirection::PositiveX),
        (6, FaceDirection::NegativeX),
    ] {
        blocks.push(([x, GROUND + 3, 6], axle_block(), axle_end_toward(end)));
    }
    for x in [3, 4] {
        blocks.push(([x, GROUND + 3, 6], stone(), PLAIN));
    }
    a_planet_with(blocks)
}

/// The rod cut out of the pillars, coupled at both ends.
fn a_rod_on_two_axles() -> (Scene, Player, GridId, Report) {
    let (mut scene, mut player, planet, report) = a_rod_between_two_pillars();
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(reply.contains("cut out of it"), "{reply}");
    until_coupled(&mut scene, &mut player, &report, 2, 100);
    (scene, player, planet, report)
}

#[test]
fn a_rod_is_held_to_the_ground_by_an_axle_at_each_of_its_ends() {
    let (mut scene, mut player, planet, report) = a_rod_on_two_axles();
    let rod = ship_id(1);
    assert_eq!(blocks_of(&scene, rod).len(), 4, "the rod and nothing else");
    assert_eq!((report().couplings, report().axles), (2, 2));
    // (The ends of the rod, in its own voxels: it is four blocks along x from its own origin.)
    let ends = [0.0, 4.0].map(|x| [x, 0.5, 0.5]);
    let at_first = ends.map(|end| world_of(&scene, rod, end));
    scene.run(move |world| {
        world
            .set_grid_velocity(rod, [0.0; 3], [2.0, 0.0, 0.0])
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 100);
    let spin = scene
        .rig
        .server
        .world()
        .grids()
        .get(rod)
        .unwrap()
        .angular_velocity;
    assert!(spin[0] > 1.9, "it spins on: {spin:?}");
    for (end, before) in ends.into_iter().zip(at_first) {
        let now = world_of(&scene, rod, end);
        let moved = length([0, 1, 2].map(|axis| now[axis] - before[axis]));
        assert!(moved < 0.01, "an end of the rod moved {moved} voxels");
    }
    assert_eq!((report().couplings, report().couplings_made), (2, 2));
    assert_eq!(
        pairs_the_world_has_as_coupled(&mut scene),
        [(planet, rod)].into()
    );
}

/// How far each end of the rod of `a_rod_on_two_axles` is from the ground end it was cut from.
fn ends_off_their_ground_ends(scene: &Scene, planet: GridId, rod: GridId) -> [f64; 2] {
    [(0.0, 2.0), (4.0, 6.0)].map(|(on_the_rod, on_the_planet)| {
        let end = world_of(scene, rod, [on_the_rod, 0.5, 0.5]);
        let ground = world_of(scene, planet, [on_the_planet, GROUND as f64 + 3.5, 6.5]);
        length([0, 1, 2].map(|axis| end[axis] - ground[axis]))
    })
}

fn spin_of(scene: &Scene, ship: GridId) -> f64 {
    length(
        scene
            .rig
            .server
            .world()
            .grids()
            .get(ship)
            .unwrap()
            .angular_velocity,
    )
}

fn set_spinning(scene: &mut Scene, ship: GridId) {
    scene.run(move |world| {
        world
            .set_grid_velocity(ship, [0.0; 3], [2.0, 0.0, 0.0])
            .unwrap();
    });
}

/// Which of the two ground ends of the rod are coupled to it, by where the cylinders of the joints are aboard the planet: the one at x = 2 and the one at x = 6.
fn axles_drawn_at(scene: &Scene, planet: GridId) -> [bool; 2] {
    [2.0, 6.0].map(|x| {
        scene.rig.server.world().entities().iter().any(|entity| {
            entity.kind == grid_bodies::joint_axle_kind()
                && entity.pose.grid == planet
                && entity.pose.position.in_voxels() == [x, GROUND as f64 + 3.5, 6.5]
        })
    })
}

#[test]
fn decouple_parts_the_one_joint_nearest_the_player_and_the_other_goes_on_holding() {
    // (The eyes are first at x = 3, nearer the pivot at x = 2, and then at x = 7, nearer the one at x = 6.)
    for (eyes_x, left) in [(None, [false, true]), (Some(7.0), [true, false])] {
        let (mut scene, mut player, planet, report) = a_rod_on_two_axles();
        let rod = ship_id(1);
        if let Some(x) = eyes_x {
            player.send_command(&format!(
                "/tp {x} {} 6",
                399.0 - 63_680.0 + GROUND as f64 + 6.0
            ));
            tick_and_follow(&mut scene, &mut player, 5);
        }
        let reply = say(&mut scene, &mut player, "/joint decouple");
        assert!(
            reply.contains("decoupled one of 2 joints of ships 0 and 1"),
            "{reply}"
        );
        // (The ends are still together, and are not taken again however long they stay.)
        tick_and_follow(&mut scene, &mut player, 100);
        assert_eq!((report().couplings, report().couplings_parted), (1, 1));
        assert_eq!(report().couplings_made, 2);
        assert_eq!(axles_drawn_at(&scene, planet), left);
        assert_eq!(
            pairs_the_world_has_as_coupled(&mut scene),
            [(planet, rod)].into()
        );
        // A second time parts the other, and the ships are not coupled.
        let reply = say(&mut scene, &mut player, "/joint decouple");
        assert!(reply.contains("decoupled ships 0 and 1"), "{reply}");
        tick_and_follow(&mut scene, &mut player, 3);
        assert_eq!((report().couplings, report().couplings_parted), (0, 2));
        assert_eq!(report().couplings_made, 2);
        assert!(pairs_the_world_has_as_coupled(&mut scene).is_empty());
    }
}

#[test]
fn a_joint_that_was_decoupled_is_made_again_when_one_of_its_blocks_is_broken_and_put_back() {
    let (mut scene, mut player, planet, report) = a_rod_on_two_axles();
    say(&mut scene, &mut player, "/joint decouple");
    tick_and_follow(&mut scene, &mut player, 10);
    assert_eq!(axles_drawn_at(&scene, planet), [false, true]);
    let content = CaveContent::new();
    let (block_channel, state_channel, orientation_channel) = (
        content.block_channel(),
        content.state_channel(),
        content.orientation_channel(),
    );
    let at = VoxelCoordinate::new(1, GROUND + 3, 6);
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        view.set(block_channel, at, 0).unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 5);
    let (axle, look) = (axle_block(), axle_end_toward(FaceDirection::PositiveX));
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        view.set(state_channel, at, look.state).unwrap();
        view.set(orientation_channel, at, look.orientation).unwrap();
        view.set(block_channel, at, axle).unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 20);
    assert_eq!((report().couplings, report().couplings_made), (2, 3));
}

/// A car of two stones between two ball ends that look down, made over two ball ends on the ground of a planet of next to no pull, with its first end on the first of them and itself turned up about that end by
/// `degrees`.
fn a_car_over_two_ground_ends(degrees: f64) -> (Scene, Player, GridId, Report) {
    a_car_over_two_ground_ends_with(degrees, Vec::new())
}

/// The same with these built on the planet too.
fn a_car_over_two_ground_ends_with(
    degrees: f64,
    also: Vec<Placed>,
) -> (Scene, Player, GridId, Report) {
    let mut ground: Vec<Placed> = [1, 4]
        .map(|x| {
            (
                [x, GROUND + 1, 6],
                joint_block(),
                ball_end_toward(FaceDirection::PositiveY),
            )
        })
        .to_vec();
    ground.extend(also);
    let (mut scene, player, planet, report) = a_planet_with(ground);
    scene.run(move |world| {
        let mut terrain = world.data().grids().get(planet).unwrap().terrain.unwrap();
        terrain.mass = 1.0;
        world.set_grid_terrain(planet, terrain).unwrap();
    });
    let down = || ball_end_toward(FaceDirection::NegativeY);
    let angle = degrees.to_radians();
    let (sine, cosine) = (libm::sin(angle), libm::cos(angle));
    // (The car's first pivot, (0.5, 0, 0.5) in its own voxels, is put on the ground end's, at (1.5, GROUND + 2, 6.5) of the planet, and 399 - 63,680 is where the planet's centre is: see above.)
    let pivot = [1.5, 399.0 - 63_680.0 + GROUND as f64 + 2.0, 6.5];
    let at = [
        pivot[0] - 0.5 * cosine,
        pivot[1] - 0.5 * sine,
        pivot[2] - 0.5,
    ];
    let half = angle / 2.0;
    let turn =
        voxel_space::Orientation::from_components([0.0, 0.0, libm::sin(half), libm::cos(half)])
            .unwrap();
    common::docking::make(
        &mut scene,
        voxel_space::GridPose::new(
            voxel_space::WorldPosition::new(voxel_space::BrickCoordinate::ORIGIN, at),
            turn,
        ),
        false,
        vec![
            ([0, 0, 0], joint_block(), down()),
            ([1, 0, 0], stone(), PLAIN),
            ([2, 0, 0], stone(), PLAIN),
            ([3, 0, 0], joint_block(), down()),
        ],
    );
    (scene, player, planet, report)
}

#[test]
fn a_second_pair_of_ends_that_cannot_come_together_does_not_keep_another_ship_from_being_pulled_to_the_ground()
 {
    // A stone on the second ground end holds the car up, so that its second end stays a voxel off and goes on being pulled; and another car is over a third ground end, farther from it than that.
    let (mut scene, mut player, _planet, report) = a_car_over_two_ground_ends_with(
        30.0,
        vec![
            ([4, GROUND + 2, 6], stone(), PLAIN),
            (
                [9, GROUND + 1, 6],
                joint_block(),
                ball_end_toward(FaceDirection::PositiveY),
            ),
        ],
    );
    tick_and_follow(&mut scene, &mut player, 100);
    assert_eq!(report().couplings, 1, "held up by the stone");
    common::docking::make(
        &mut scene,
        common::joints::pose(9.0, 399.0 - 63_680.0 + GROUND as f64 + 5.0, 6.0),
        false,
        vec![
            (
                [0, 0, 0],
                joint_block(),
                ball_end_toward(FaceDirection::NegativeY),
            ),
            ([0, 1, 0], stone(), PLAIN),
        ],
    );
    until_coupled(&mut scene, &mut player, &report, 2, 600);
}

#[test]
fn the_second_pair_of_ends_of_a_car_that_is_coupled_by_one_is_pulled_together() {
    let (mut scene, mut player, planet, report) = a_car_over_two_ground_ends(30.0);
    let car = ship_id(1);
    let apart = |scene: &Scene| {
        let end = world_of(scene, car, [3.5, 0.0, 0.5]);
        let ground = world_of(scene, planet, [4.5, GROUND as f64 + 2.0, 6.5]);
        length([0, 1, 2].map(|axis| end[axis] - ground[axis]))
    };
    tick_and_follow(&mut scene, &mut player, 2);
    assert_eq!(report().couplings, 1, "coupled by the end that is there");
    assert!(
        apart(&scene) > 1.0,
        "and the other is up: {}",
        apart(&scene)
    );
    until_coupled(&mut scene, &mut player, &report, 2, 600);
    tick_and_follow(&mut scene, &mut player, 20);
    assert!(apart(&scene) < 0.01, "{}", apart(&scene));
}

#[test]
fn a_rod_on_two_axles_is_held_at_both_again_after_the_world_is_saved_and_loaded() {
    let (mut scene, mut player, planet, _report) = a_rod_on_two_axles();
    let rod = ship_id(1);
    set_spinning(&mut scene, rod);
    tick_and_follow(&mut scene, &mut player, 20);
    drop(player);
    let (mut scene, report) = scene.restarted_reporting();
    scene.ticks(100);
    assert_eq!((report().couplings, report().axles), (2, 2));
    let off = ends_off_their_ground_ends(&scene, planet, rod);
    assert!(off.iter().all(|off| *off < 0.01), "{off:?}");
}

#[test]
fn when_one_ground_end_of_a_rod_on_two_axles_is_dug_out_the_other_goes_on_holding_it() {
    let (mut scene, mut player, planet, report) = a_rod_on_two_axles();
    let rod = ship_id(1);
    let content = CaveContent::new();
    let block_channel = content.block_channel();
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        view.set(block_channel, VoxelCoordinate::new(6, GROUND + 3, 6), 0)
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 100);
    assert_eq!((report().couplings, report().axles), (1, 1));
    assert_eq!(
        pairs_the_world_has_as_coupled(&mut scene),
        [(planet, rod)].into()
    );
    // (An axle at one end holds a level rod level: it turns about its length and nothing else.)
    let [held, _] = ends_off_their_ground_ends(&scene, planet, rod);
    assert!(held < 0.01, "{held}");
}

#[test]
fn a_ground_end_built_at_the_free_end_of_a_spinning_rod_is_coupled_to_it() {
    let (mut scene, mut player, planet, report) = a_rod_on_two_axles();
    let rod = ship_id(1);
    let content = CaveContent::new();
    let (block_channel, state_channel, orientation_channel) = (
        content.block_channel(),
        content.state_channel(),
        content.orientation_channel(),
    );
    let at = VoxelCoordinate::new(6, GROUND + 3, 6);
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        view.set(block_channel, at, 0).unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 5);
    set_spinning(&mut scene, rod);
    tick_and_follow(&mut scene, &mut player, 23);
    assert_eq!(report().couplings, 1);
    let (axle, look) = (axle_block(), axle_end_toward(FaceDirection::NegativeX));
    scene.run(move |world| {
        let mut view = world.grid(planet).unwrap();
        view.set(state_channel, at, look.state).unwrap();
        view.set(orientation_channel, at, look.orientation).unwrap();
        view.set(block_channel, at, axle).unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 40);
    assert_eq!((report().couplings, report().axles), (2, 2));
    assert!(spin_of(&scene, rod) > 1.9, "{}", spin_of(&scene, rod));
    let off = ends_off_their_ground_ends(&scene, planet, rod);
    assert!(off.iter().all(|off| *off < 0.01), "{off:?}");
}

#[test]
fn a_rod_on_two_axles_is_immobilized_and_mobilized_as_one() {
    let (mut scene, mut player, _planet, report) = a_rod_on_two_axles();
    let rod = ship_id(1);
    set_spinning(&mut scene, rod);
    tick_and_follow(&mut scene, &mut player, 5);
    let reply = say(&mut scene, &mut player, "/joint immobilize 0");
    assert!(reply.contains("immobilized"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 20);
    assert!(spin_of(&scene, rod) < 1e-3, "{}", spin_of(&scene, rod));
    let reply = say(&mut scene, &mut player, "/joint mobilize");
    assert!(reply.contains("mobilized"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 3);
    set_spinning(&mut scene, rod);
    tick_and_follow(&mut scene, &mut player, 40);
    assert!(spin_of(&scene, rod) > 1.9, "{}", spin_of(&scene, rod));
    assert_eq!(report().couplings, 2);
}

#[test]
fn lock_writes_a_rod_on_two_axles_back_into_the_planet_and_unlock_cuts_it_out_at_both() {
    let (mut scene, mut player, planet, report) = a_rod_on_two_axles();
    let rod_blocks = blocks_of(&scene, ship_id(1));
    let reply = say(&mut scene, &mut player, "/joint lock");
    assert!(reply.contains("locking"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 60);
    assert_eq!(report().locks_made, 1);
    assert_eq!(ships(&scene), vec![planet]);
    assert_eq!(report().couplings, 0);
    let reply = say(&mut scene, &mut player, "/joint unlock");
    assert!(reply.contains("unlocked"), "{reply}");
    until_coupled(&mut scene, &mut player, &report, 2, 100);
    let again = ships(&scene)
        .into_iter()
        .find(|id| *id != planet)
        .expect("a car");
    assert_eq!(blocks_of(&scene, again), rod_blocks);
}
