//! **A jump of the date beside a planet that goes round and turns** (`docs/specs/time-warp-spec.md`, the turning carry). The planet is years on, or back, and elsewhere in
//! its turn; to whoever is near it, flying, aboard a ship or on its ground, nothing has happened: they are where they were against the ground, and are not thrown.

mod common;

use common::chains::a_chain;
use common::docking::make_all_going;
use common::moving_planet::{WANDERER, in_air, scene_with, wanderer_pack};
use common::{
    Player, Scene, carried_through, circular_speed, eyes_in_their_frame, length, make_ship, minus,
    player_pose, pose_at, put_aboard, ship_id, ship_over, ship_pose, ship_voxels, tick_and_follow,
    top_of_the_ground,
};
use server::GridView;
use voxel_space::{GridPose, LevelIndex, VoxelCoordinate, WorldPosition};
use voxunami_cave::aboard::in_voxels;
use voxunami_cave::content::CaveContent;

/// Turns once in 1,000 seconds about the level's x axis, so that what is over its +y is at its equator, and goes round the home planet as the wanderer of the other tests.
const MOTION: &str = r#""rail": {
    "spin": { "axis": [1, 0, 0], "period": 1000 },
    "orbit": { "around": "voxunami_cave:planet", "radius": 400000, "period": 20000 }
}"#;

/// Ticks of date: a quarter of a turn of the planet and more than a year of nothing else; far back; and a little.
const JUMPS: [i64; 3] = [5_000 + 20_000 * 1_000, -7_654_321, 40];

fn a_scene_by_a_spinning_planet() -> Scene {
    scene_with(&wanderer_pack(MOTION, 340, 8.0))
}

/// Where a place of the world (in voxels) is in the wanderer's own coordinates.
fn on_the_planet(scene: &Scene, place: [f64; 3]) -> [f64; 3] {
    let planet = ship_pose(scene, WANDERER);
    planet.direction_to_local(
        planet
            .position
            .displacement_to(WorldPosition::from_voxels(place))
            .in_voxels(),
    )
}

/// Where the eyes of the first player are, on the planet.
fn eyes_on_the_planet(scene: &Scene) -> [f64; 3] {
    let pose = player_pose(scene, 1);
    let world = scene.rig.server.world();
    let in_the_world = match pose.grid.root_level() {
        Some(_) => pose.position,
        None => world
            .grids()
            .get(pose.grid)
            .expect("the ship is there")
            .pose
            .local_to_world(pose.position)
            .expect("a place of the world"),
    };
    on_the_planet(scene, in_voxels(in_the_world))
}

fn jump(scene: &mut Scene, ticks: i64) {
    let before = ship_pose(scene, WANDERER);
    scene.run(move |world| world.set_date(world.data().sky_date() + ticks));
    assert_ne!(
        ship_pose(scene, WANDERER).position,
        before.position,
        "the planet is elsewhere"
    );
}

/// The height of the wanderer's ground where its own +y leaves it, in its own coordinates.
fn the_ground(scene: &mut Scene) -> i128 {
    top_of_the_ground(scene, WANDERER, 0, 0, 9_800..10_200)
}

/// A walker over the wanderer, `height` voxels from its middle in the world's +y, who has come into the world.
fn a_walker_over_the_planet(scene: &mut Scene, height: f64) -> Player {
    let planet = in_voxels(ship_pose(scene, WANDERER).position);
    let mut player = scene.rig.join_walking(
        [planet[0] + 0.5, planet[1] + height, planet[2] + 0.5],
        0.0,
        0.0,
    );
    for _ in 0..200 {
        if scene.rig.server.world().entities().iter().next().is_some() {
            break;
        }
        tick_and_follow(scene, &mut player, 1);
    }
    player
}

/// A walker who has come to rest on the wanderer's ground.
fn a_walker_on_the_ground(scene: &mut Scene) -> Player {
    scene.ticks(1);
    let ground = the_ground(scene) as f64;
    let mut player = a_walker_over_the_planet(scene, 12_000.0);
    put_aboard(scene, WANDERER, [0.5, ground + 4.0, 0.5]);
    tick_and_follow(scene, &mut player, 60);
    player
}

#[test]
fn a_walker_on_the_ground_of_a_planet_stays_where_they_stand_when_the_date_jumps() {
    let mut scene = a_scene_by_a_spinning_planet();
    let mut player = a_walker_on_the_ground(&mut scene);
    assert_eq!(
        player_pose(&scene, 1).grid,
        ship_id(WANDERER),
        "they stand on it"
    );
    let stood = eyes_in_their_frame(&scene, 1);
    for ticks in JUMPS {
        jump(&mut scene, ticks);
        tick_and_follow(&mut scene, &mut player, 20);
        assert_eq!(player_pose(&scene, 1).grid, ship_id(WANDERER), "{ticks}");
        let now = eyes_in_their_frame(&scene, 1);
        assert!(
            length(minus(now, stood)) < 0.1,
            "{ticks}: {now:?} against {stood:?}"
        );
    }
}

/// A deck held 2,000 voxels over the ground of the wanderer's +y, and a walker standing on it. The deck's number.
fn a_walker_on_a_held_deck(scene: &mut Scene) -> (Player, u64) {
    a_walker_on_a_held_deck_at(scene, 12_000.0)
}

/// A deck held in the wanderer's +y, `distance` voxels from its middle, and a walker standing on it. The deck's number.
fn a_walker_on_a_held_deck_at(scene: &mut Scene, distance: f64) -> (Player, u64) {
    scene.ticks(1);
    let mut player = a_walker_over_the_planet(scene, distance + 40.0);
    let deck = ship_over(
        scene,
        WANDERER,
        [-3.0, distance, -3.0],
        true,
        [0.0; 3],
        [6, 1, 6],
    );
    put_aboard(scene, deck, [3.0, 3.5, 3.0]);
    tick_and_follow(scene, &mut player, 40);
    assert_eq!(player_pose(scene, 1).grid, ship_id(deck), "aboard the deck");
    (player, deck)
}

/// The same scene twice, one of them with a jump of the date. (A held deck goes round with its planet but does not turn with it, so at the pace of play the ground turns
/// under it: what the jump must not change is where the deck is against the ground.)
#[test]
fn a_walker_on_a_deck_over_a_planet_stays_on_it_and_the_deck_over_its_ground_when_the_date_jumps() {
    let run = |ticks: Option<i64>| {
        let mut scene = a_scene_by_a_spinning_planet();
        let (mut player, deck) = a_walker_on_a_held_deck(&mut scene);
        match ticks {
            Some(ticks) => jump(&mut scene, ticks),
            None => scene.ticks(1),
        }
        tick_and_follow(&mut scene, &mut player, 20);
        assert_eq!(player_pose(&scene, 1).grid, ship_id(deck), "{ticks:?}");
        (
            eyes_in_their_frame(&scene, 1),
            on_the_planet(&scene, in_voxels(ship_pose(&scene, deck).position)),
        )
    };
    let (stood, over) = run(None);
    for ticks in JUMPS {
        let (now, above) = run(Some(ticks));
        assert!(
            length(minus(now, stood)) < 0.1,
            "{ticks}: {now:?} against {stood:?}"
        );
        // (A tick of the planet's turn comes into it: 3.8 voxels at 12,000 from the middle.)
        assert!(
            length(minus(above, over)) < 4.0,
            "{ticks}: the deck was over {over:?} and is over {above:?}"
        );
    }
}

/// The same scene twice, one of them with a jump of the date: what a walker falling in the air over the planet does is the same in both, against the ground.
#[test]
fn a_walker_falling_over_a_planet_falls_on_as_they_were_when_the_date_jumps() {
    let fall = |ticks: Option<i64>| {
        let mut scene = a_scene_by_a_spinning_planet();
        scene.ticks(1);
        let mut player = a_walker_over_the_planet(&mut scene, 12_000.0);
        tick_and_follow(&mut scene, &mut player, 20);
        match ticks {
            Some(ticks) => jump(&mut scene, ticks),
            None => scene.ticks(1),
        }
        tick_and_follow(&mut scene, &mut player, 20);
        assert!(
            player_pose(&scene, 1).grid.root_level().is_some(),
            "falling"
        );
        eyes_on_the_planet(&scene)
    };
    let still = fall(None);
    for ticks in JUMPS {
        let jumped = fall(Some(ticks));
        // (A tick of the planet's turn comes into it, at a fall of a few voxels a tick: a voxel and a half at 12,000 from the middle.)
        assert!(
            length(minus(jumped, still)) < 3.0,
            "{ticks}: {jumped:?} against {still:?}"
        );
    }
}

/// A raft of 4 by 4 stone put on the ground of the wanderer at rest against it (the speed of the planet, and of its turn there). Its number.
fn a_raft_on_the_ground(scene: &mut Scene) -> u64 {
    let ground = the_ground(scene) as f64;
    let raft = scene.rig.server.world().grids().iter().count() as u64;
    let content = CaveContent::new();
    scene.run(move |world| {
        let planet = world.data().grids().get(ship_id(WANDERER)).unwrap();
        let at = planet
            .pose
            .local_to_world(WorldPosition::from_voxels([-2.0, ground + 2.0, -2.0]))
            .unwrap();
        // At rest on the ground: the speed of the planet, and of its turn there.
        let arm = planet.pose.position.displacement_to(at).in_voxels();
        let turn = planet.angular_velocity;
        let speed = [
            planet.linear_velocity[0] + turn[1] * arm[2] - turn[2] * arm[1],
            planet.linear_velocity[1] + turn[2] * arm[0] - turn[0] * arm[2],
            planet.linear_velocity[2] + turn[0] * arm[1] - turn[1] * arm[0],
        ];
        let pose = GridPose::new(at, planet.pose.orientation);
        let grid = world.create_grid(LevelIndex::MAIN, pose).unwrap();
        world.set_grid_velocity(grid, speed, turn).unwrap();
        let mut view = world.grid(grid).unwrap();
        for x in 0..4 {
            for z in 0..4 {
                view.set(
                    content.block_channel(),
                    VoxelCoordinate::new(x, 0, z),
                    content.blocks.stone,
                )
                .unwrap();
            }
        }
    });
    raft
}

/// A raft of 4 by 1 by 4 that has come to rest on the ground of the wanderer is on the same spot of it after a jump, and stays there.
#[test]
fn a_loose_ship_resting_on_the_ground_rests_there_still_when_the_date_jumps() {
    let mut scene = a_scene_by_a_spinning_planet();
    scene.ticks(1);
    let raft = a_raft_on_the_ground(&mut scene);
    scene.ticks(100);
    let rests = |scene: &Scene| on_the_planet(scene, in_voxels(ship_pose(scene, raft).position));
    let rested = rests(&scene);
    for ticks in JUMPS {
        jump(&mut scene, ticks);
        scene.ticks(40);
        let now = rests(&scene);
        assert!(
            length(minus(now, rested)) < 1.0,
            "{ticks}: {now:?} against {rested:?}"
        );
    }
}

/// A walker in the middle of a closed cabin that rides a rail round the wanderer: a jump takes the cabin far round its orbit, where it goes another way, and that is no
/// push to them.
#[test]
fn a_walker_aboard_a_ship_in_orbit_is_not_thrown_when_the_date_takes_the_ship_far_round() {
    const DISTANCE: f64 = 30_000.0;
    let mut scene = a_scene_by_a_spinning_planet();
    scene.ticks(1);
    let mut player = a_walker_over_the_planet(&mut scene, DISTANCE + 40.0);
    let cabin = scene.rig.server.world().grids().iter().count() as u64;
    let planet = in_voxels(ship_pose(&scene, WANDERER).position);
    make_ship(
        &mut scene,
        pose_at(planet[0], planet[1] + DISTANCE, planet[2]),
        true,
        [9, 9, 9],
        |at| at.iter().any(|&part| part == 0 || part == 8),
    );
    put_aboard(&mut scene, cabin, [4.5, 4.5, 4.5]);
    tick_and_follow(&mut scene, &mut player, 2);
    let speed = circular_speed(&scene, WANDERER, DISTANCE);
    carried_through(&mut scene, &mut player, 1, move |world, _| {
        let planet = world
            .data()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .linear_velocity;
        world.set_grid_held(ship_id(cabin), false).unwrap();
        world
            .set_grid_velocity(
                ship_id(cabin),
                [planet[0] + speed, planet[1], planet[2]],
                [0.0; 3],
            )
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 120);
    let on_a_rail = |scene: &Scene| {
        scene
            .rig
            .server
            .world()
            .grids()
            .get(ship_id(cabin))
            .is_some_and(|ship| ship.rail.is_some())
    };
    assert!(on_a_rail(&scene), "the cabin rides a rail");
    assert_eq!(player_pose(&scene, 1).grid, ship_id(cabin), "aboard it");
    let before = eyes_in_their_frame(&scene, 1);
    tick_and_follow(&mut scene, &mut player, 20);
    let stood = eyes_in_their_frame(&scene, 1);
    let drifted = length(minus(stood, before));
    for ticks in [3_000, 7_000, -2_000] {
        jump(&mut scene, ticks);
        tick_and_follow(&mut scene, &mut player, 20);
        assert_eq!(player_pose(&scene, 1).grid, ship_id(cabin), "{ticks}");
        let now = eyes_in_their_frame(&scene, 1);
        assert!(
            length(minus(now, stood)) < 0.5 + 4.0 * drifted,
            "{ticks}: {now:?} against {stood:?}, drifting {drifted} a second"
        );
    }
}

/// A chain of cars coupled by their joint ends that a planet carries, which the physics keeps in a frame of its own that goes with the planet: a jump takes the chain
/// with the planet's ground, whole, and it goes on as it was.
#[test]
fn a_jointed_chain_that_a_planet_carries_stays_together_over_its_ground_when_the_date_jumps() {
    let run = |ticks: Option<i64>| {
        // (In air: a chain that falls there is carried, and is not put on a rail.)
        let mut scene = scene_with(&wanderer_pack(&in_air(MOTION), 340, 8.0));
        scene.ticks(1);
        let wanderer = in_voxels(ship_pose(&scene, WANDERER).position);
        let mut made = Vec::new();
        let mut along = 0.0;
        for (blocks, length) in a_chain() {
            made.push((
                pose_at(wanderer[0] + along, wanderer[1] + 12_000.0, wanderer[2]),
                blocks,
            ));
            along += length;
        }
        let first = scene.rig.server.world().grids().iter().count() as u64;
        let speed = scene
            .rig
            .server
            .world()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .linear_velocity;
        make_all_going(&mut scene, made, speed);
        scene.ticks(40);
        match ticks {
            Some(ticks) => jump(&mut scene, ticks),
            None => scene.ticks(1),
        }
        scene.ticks(40);
        (first..first + 3)
            .map(|car| on_the_planet(&scene, in_voxels(ship_pose(&scene, car).position)))
            .collect::<Vec<_>>()
    };
    let still = run(None);
    for ticks in JUMPS {
        let jumped = run(Some(ticks));
        for car in 0..3 {
            // (A tick of the planet's turn comes into it: 3.8 voxels at 12,000 from the middle.)
            assert!(
                length(minus(jumped[car], still[car])) < 4.0,
                "{ticks}, car {car}: {:?} against {:?}",
                jumped[car],
                still[car]
            );
            let apart = |cars: &[[f64; 3]]| length(minus(cars[car], cars[0]));
            assert!(
                (apart(&jumped) - apart(&still)).abs() < 0.05,
                "{ticks}, car {car}: {} from the first against {}",
                apart(&jumped),
                apart(&still)
            );
        }
    }
}

/// What a time warp does to what is on and near a planet: the same as the pace of play does, against the ground. The world goes on a thousand ticks of the sky for each tick of
/// play, the planet goes a quarter of the way round the home planet in a hundred ticks, and the walker, the deck, the raft and the walker who falls are where they would be.
#[test]
fn what_is_on_and_near_a_planet_is_where_it_would_be_at_the_pace_of_play_when_time_is_warped() {
    let run = |rate: u64| {
        let mut scene = a_scene_by_a_spinning_planet();
        scene.ticks(1);
        let mut on_the_ground = a_walker_on_the_ground(&mut scene);
        let ground_eyes = |scene: &Scene| eyes_in_their_frame(scene, 1);
        let (mut on_a_deck, deck) = {
            // (The second player: a deck of their own over the planet.)
            let planet = ship_voxels(&scene, WANDERER);
            let mut player = scene.rig.join_walking(
                [planet[0] + 0.5, planet[1] + 12_040.0, planet[2] + 0.5],
                0.0,
                0.0,
            );
            tick_and_follow(&mut scene, &mut player, 40);
            let deck = ship_over(
                &mut scene,
                WANDERER,
                [-3.0, 12_000.0, -3.0],
                true,
                [0.0; 3],
                [6, 1, 6],
            );
            (player, deck)
        };
        let raft = a_raft_on_the_ground(&mut scene);
        scene.ticks(60);
        let before = ground_eyes(&scene);
        scene.run(move |world| world.set_time_rate(rate));
        for _ in 0..100 {
            scene.ticks(1);
            on_the_ground.advance().unwrap();
            on_a_deck.advance().unwrap();
        }
        assert_eq!(
            scene.rig.server.time_rate_in_force(),
            rate,
            "nothing holds it back"
        );
        let sky = scene.rig.server.world().sky_date();
        (
            sky,
            length(minus(ground_eyes(&scene), before)),
            on_the_planet(&scene, in_voxels(ship_pose(&scene, deck).position)),
            on_the_planet(&scene, in_voxels(ship_pose(&scene, raft).position)),
        )
    };
    let (play_sky, play_walker, play_deck, play_raft) = run(1);
    for rate in [100, 1_000] {
        let (sky, walker, deck, raft) = run(rate);
        assert!(
            sky - play_sky > 99 * (rate.cast_signed() - 1),
            "the sky went on at {rate}"
        );
        assert!(
            walker < 0.2 && play_walker < 0.2,
            "{rate}: the walker on the ground moved {walker}"
        );
        assert!(
            length(minus(deck, play_deck)) < 6.0,
            "{rate}: the deck {deck:?} against {play_deck:?}"
        );
        assert!(
            length(minus(raft, play_raft)) < 2.0,
            "{rate}: the raft {raft:?} against {play_raft:?}"
        );
    }
}
