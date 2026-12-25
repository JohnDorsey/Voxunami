//! **A walker aboard a ship that rides a rail round a planet, past the sphere in which the planet carries what is near it.** The ship falls round the planet: its rail takes
//! the pull of that planet and no other, and moves with it. So must what the walker feels, or they are pushed by the pull of everything else less how the planet moves (here
//! the home planet's 0.26 voxels a second a second less the wanderer's 0.04: it goes round once in 20,000 seconds, which is not what the home planet's mass gives, and a pack
//! may say so).

mod common;

use common::chains::chain_over;
use common::moving_planet::{WANDERER, a_scene};
use common::{
    Player, PlayerExt, Scene, carried_through, circular_speed, eyes_in_their_frame, length,
    make_ship, minus, player_pose, pose_at, put_aboard, say, ship_id, ship_over, ship_voxels,
    tick_and_follow,
};

use game_shell::KeyCode;
use voxel_space::{EntityPose, GridId, GridPose, Orientation};

/// From the middle of the wanderer: past the 16,320 voxels it carries.
const DISTANCE: f64 = 30_000.0;

/// From the middle of the wanderer: over its ground and inside what it carries, where a ship rides a rail as well.
const LOW: f64 = 12_000.0;

/// Ticks in which a ship that was let go has gone on its rail (a second of quiet) and has been on it for a while.
const TICKS_TO_THE_RAIL_AND_ON: usize = 60;

/// A walker who has come into the world `DISTANCE` and a bit over the wanderer's +y.
fn a_walker_out_there(scene: &mut Scene) -> Player {
    scene.ticks(1);
    let mut place = ship_voxels(scene, WANDERER);
    place[1] += DISTANCE + 40.0;
    let mut player = scene.rig.join_walking(place, 0.0, 0.0);
    for _ in 0..200 {
        if scene.rig.server.world().entities().iter().next().is_some() {
            break;
        }
        tick_and_follow(scene, &mut player, 1);
    }
    player
}

/// A deck of 6 by 1 by 6, held `DISTANCE` over the wanderer. Its number.
fn a_deck(scene: &mut Scene) -> u64 {
    let offset = [-3.0, DISTANCE, -3.0];
    ship_over(scene, WANDERER, offset, true, [0.0; 3], [6, 1, 6])
}

/// Sets these ships free, each going round the wanderer at the speed of a circle at `DISTANCE`, along the world's +x.
fn let_go_into_orbit(
    scene: &Scene,
    ships: Vec<u64>,
) -> impl Fn(&mut server::ServerWorld, usize) + Clone + Send + 'static {
    let speed = circular_speed(scene, WANDERER, DISTANCE);
    move |world, _| {
        let mut velocity = world
            .data()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .linear_velocity;
        velocity[0] += speed;
        for &ship in &ships {
            world.set_grid_held(ship_id(ship), false).unwrap();
            world
                .set_grid_velocity(ship_id(ship), velocity, [0.0; 3])
                .unwrap();
        }
    }
}

fn is_on_a_rail(scene: &Scene, ship: u64) -> bool {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(ship))
        .is_some_and(|ship| ship.rail.is_some())
}

/// Ticks on, and asks after every one that the walker is aboard `ship` and where their eyes were in it.
fn stays_put(scene: &mut Scene, player: &mut Player, ship: u64, stood: [f64; 3]) {
    for tick in 0..TICKS_TO_THE_RAIL_AND_ON {
        tick_and_follow(scene, player, 1);
        assert_eq!(player_pose(scene, 1).grid, ship_id(ship), "tick {tick}");
        let now = eyes_in_their_frame(scene, 1);
        assert!(
            length(minus(now, stood)) < 0.01,
            "tick {tick}: {now:?} against {stood:?}"
        );
    }
}

#[test]
fn a_walker_on_an_open_deck_is_still_standing_there_after_the_deck_goes_on_its_rail() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = a_deck(&mut scene);
    put_aboard(&mut scene, deck, [3.0, 3.5, 3.0]);
    tick_and_follow(&mut scene, &mut player, 40);
    let go = let_go_into_orbit(&scene, vec![deck]);
    carried_through(&mut scene, &mut player, 1, go);
    assert!(!is_on_a_rail(&scene, deck), "not yet on a rail");
    let stood = eyes_in_their_frame(&scene, 1);
    stays_put(&mut scene, &mut player, deck, stood);
    assert!(is_on_a_rail(&scene, deck), "the deck rides a rail");
}

#[test]
fn a_walker_in_a_cabin_is_not_moved_when_the_cabin_goes_on_its_rail() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let cabin = scene.rig.server.world().grids().iter().count() as u64;
    let planet = ship_voxels(&scene, WANDERER);
    make_ship(
        &mut scene,
        pose_at(planet[0], planet[1] + DISTANCE, planet[2]),
        true,
        [9, 9, 9],
        |at| at.iter().any(|&part| part == 0 || part == 8),
    );
    put_aboard(&mut scene, cabin, [4.5, 4.5, 4.5]);
    tick_and_follow(&mut scene, &mut player, 40);
    let go = let_go_into_orbit(&scene, vec![cabin]);
    carried_through(&mut scene, &mut player, 1, go);
    let stood = eyes_in_their_frame(&scene, 1);
    stays_put(&mut scene, &mut player, cabin, stood);
    assert!(is_on_a_rail(&scene, cabin), "the cabin rides a rail");
}

/// Turns a deck on its side, so that the planet below it is beside its floor: a tick of its pull, or of any other, turns the walker's down off the deck.
fn turn_on_its_side(world: &mut server::ServerWorld, deck: u64) {
    let pose = world
        .data()
        .grids()
        .get(ship_id(deck))
        .expect("the deck is there")
        .pose;
    let half_root_two = std::f64::consts::FRAC_1_SQRT_2;
    let turned = Orientation::from_components([0.0, 0.0, half_root_two, half_root_two])
        .expect("a quarter turn");
    world
        .set_grid_pose(ship_id(deck), GridPose::new(pose.position, turned))
        .unwrap();
}

#[test]
fn a_walker_on_a_deck_that_has_the_planet_beside_it_is_not_pushed_in_the_tick_it_goes_on_its_rail()
{
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = a_deck(&mut scene);
    put_aboard(&mut scene, deck, [3.0, 3.5, 3.0]);
    tick_and_follow(&mut scene, &mut player, 40);
    let go = let_go_into_orbit(&scene, vec![deck]);
    carried_through(&mut scene, &mut player, 1, move |world, tick| {
        go(world, tick);
        turn_on_its_side(world, deck);
    });
    assert!(!is_on_a_rail(&scene, deck), "not yet on a rail");
    let stood = eyes_in_their_frame(&scene, 1);
    stays_put(&mut scene, &mut player, deck, stood);
    assert!(is_on_a_rail(&scene, deck), "the deck rides a rail");
}

#[test]
fn a_walker_unbuckled_in_a_ship_that_is_on_its_rail_is_not_pushed() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = a_deck(&mut scene);
    put_aboard(&mut scene, deck, [3.0, 3.5, 3.0]);
    tick_and_follow(&mut scene, &mut player, 40);
    let reply = say(&mut scene, &mut player, "/ship buckle");
    assert!(reply.contains("you are buckled"), "{reply}");
    let go = let_go_into_orbit(&scene, vec![deck]);
    scene.run(move |world| {
        go(world, 0);
        turn_on_its_side(world, deck);
    });
    tick_and_follow(&mut scene, &mut player, TICKS_TO_THE_RAIL_AND_ON);
    assert!(is_on_a_rail(&scene, deck), "the deck rides a rail");
    let stood = eyes_in_their_frame(&scene, 1);
    let reply = say(&mut scene, &mut player, "/ship unbuckle");
    assert!(reply.starts_with("you are let go"), "{reply}");
    stays_put(&mut scene, &mut player, deck, stood);
}

/// The rail of cars coupled by their joint ends is held by the first of them alone: a walker on another is on a rail too.
#[test]
fn a_walker_on_a_car_that_rides_the_rail_of_its_chain_stays_on_it() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let speed = circular_speed(&scene, WANDERER, DISTANCE);
    let cars = chain_over(
        &mut scene,
        WANDERER,
        [0.0, DISTANCE, 0.0],
        [speed, 0.0, 0.0],
    );
    let second = scene.rig.server.world().grids().iter().count() as u64 - 2;
    assert_eq!(ship_id(second), cars[1]);
    put_aboard(&mut scene, second, [2.5, 2.65, 0.5]);
    tick_and_follow(&mut scene, &mut player, 1);
    let stood = eyes_in_their_frame(&scene, 1);
    stays_put(&mut scene, &mut player, second, stood);
    assert!(is_on_a_rail(&scene, second - 1), "the chain rides a rail");
    assert!(!is_on_a_rail(&scene, second), "held by its first car alone");
}

/// A deck turned on its side that has gone on its rail, going round the wanderer `distance` from its middle, with nobody aboard. Its number.
fn a_deck_on_its_rail(scene: &mut Scene, player: &mut Player, distance: f64) -> u64 {
    let deck = ship_over(
        scene,
        WANDERER,
        [-3.0, distance, -3.0],
        true,
        [0.0; 3],
        [6, 1, 6],
    );
    let speed = circular_speed(scene, WANDERER, distance);
    scene.run(move |world| {
        let mut velocity = world
            .data()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .linear_velocity;
        velocity[0] += speed;
        world.set_grid_held(ship_id(deck), false).unwrap();
        turn_on_its_side(world, deck);
        world
            .set_grid_velocity(ship_id(deck), velocity, [0.0; 3])
            .unwrap();
    });
    tick_and_follow(scene, player, TICKS_TO_THE_RAIL_AND_ON);
    assert!(is_on_a_rail(scene, deck), "the deck rides a rail");
    deck
}

/// Where the eyes of a walker are who floats just over the floor of a deck, in its own coordinates.
const OVER_THE_DECK: [f64; 3] = [3.0, 2.65, 3.0];

/// As a walker is who logs in again, or is sent there: the record says they are aboard, and nothing is known of how the ship went before.
#[test]
fn a_walker_put_aboard_a_ship_that_is_on_its_rail_is_not_pushed() {
    for distance in [LOW, DISTANCE] {
        let mut scene = a_scene(None);
        let mut player = a_walker_out_there(&mut scene);
        let deck = a_deck_on_its_rail(&mut scene, &mut player, distance);
        put_aboard(&mut scene, deck, OVER_THE_DECK);
        stays_put(&mut scene, &mut player, deck, OVER_THE_DECK);
    }
}

/// What the ship did while they were away is no push to them when they are aboard it again.
#[test]
fn a_walker_put_aboard_again_after_being_away_is_not_pushed() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = a_deck_on_its_rail(&mut scene, &mut player, DISTANCE);
    put_aboard(&mut scene, deck, OVER_THE_DECK);
    tick_and_follow(&mut scene, &mut player, 5);
    scene.run(move |world| {
        let level = world
            .data()
            .grids()
            .get(ship_id(deck))
            .expect("the deck is there")
            .level;
        let entity = world
            .entities()
            .iter()
            .next()
            .expect("the walker has an entity")
            .id;
        let place = world
            .data()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .pose
            .position
            .translated([0.0, DISTANCE + 40.0, 0.0]);
        world
            .set_entity_pose(
                entity,
                EntityPose::new(GridId::root(level), place, Orientation::IDENTITY),
            )
            .unwrap();
    });
    // (The deck goes round a good part of a degree: its speed is some voxels a second another.)
    tick_and_follow(&mut scene, &mut player, 100);
    assert!(player_pose(&scene, 1).grid.root_level().is_some(), "away");
    put_aboard(&mut scene, deck, OVER_THE_DECK);
    stays_put(&mut scene, &mut player, deck, OVER_THE_DECK);
}

/// While time is warped a ship goes a long way in a tick, and its speed is another by as much: nothing of that is felt.
#[test]
fn a_walker_unbuckled_in_a_ship_on_its_rail_while_time_is_warped_is_not_pushed() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = a_deck(&mut scene);
    put_aboard(&mut scene, deck, [3.0, 3.5, 3.0]);
    tick_and_follow(&mut scene, &mut player, 40);
    let reply = say(&mut scene, &mut player, "/ship buckle");
    assert!(reply.contains("you are buckled"), "{reply}");
    let go = let_go_into_orbit(&scene, vec![deck]);
    scene.run(move |world| {
        go(world, 0);
        turn_on_its_side(world, deck);
    });
    tick_and_follow(&mut scene, &mut player, TICKS_TO_THE_RAIL_AND_ON);
    assert!(is_on_a_rail(&scene, deck), "the deck rides a rail");
    let stood = eyes_in_their_frame(&scene, 1);
    scene.run(|world| world.set_time_rate(100));
    tick_and_follow(&mut scene, &mut player, 5);
    assert_eq!(
        scene.rig.server.time_rate_in_force(),
        100,
        "nothing holds it"
    );
    let reply = say(&mut scene, &mut player, "/ship unbuckle");
    assert!(reply.starts_with("you are let go"), "{reply}");
    stays_put(&mut scene, &mut player, deck, stood);
}

/// A ship that falls freely and is not on its rail yet has no rail to say how it falls: it is measured while the walker is buckled, so that there is a tick to measure from
/// when they let go.
#[test]
fn a_walker_unbuckled_in_a_ship_that_falls_low_and_is_not_on_a_rail_yet_is_not_pushed() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = ship_over(
        &mut scene,
        WANDERER,
        [-3.0, LOW, -3.0],
        true,
        [0.0; 3],
        [6, 1, 6],
    );
    put_aboard(&mut scene, deck, [3.0, 3.5, 3.0]);
    tick_and_follow(&mut scene, &mut player, 40);
    let reply = say(&mut scene, &mut player, "/ship buckle");
    assert!(reply.contains("you are buckled"), "{reply}");
    let speed = circular_speed(&scene, WANDERER, LOW);
    scene.run(move |world| {
        let mut velocity = world
            .data()
            .grids()
            .get(ship_id(WANDERER))
            .expect("the wanderer is there")
            .linear_velocity;
        velocity[0] += speed;
        world.set_grid_held(ship_id(deck), false).unwrap();
        turn_on_its_side(world, deck);
        world
            .set_grid_velocity(ship_id(deck), velocity, [0.0; 3])
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 2);
    let stood = eyes_in_their_frame(&scene, 1);
    let reply = say(&mut scene, &mut player, "/ship unbuckle");
    assert!(reply.starts_with("you are let go"), "{reply}");
    assert!(!is_on_a_rail(&scene, deck), "not yet on a rail");
    stays_put(&mut scene, &mut player, deck, stood);
}

/// What logs in again where they stood is on their feet there, though nothing presses them down: they walk.
#[test]
fn a_walker_put_aboard_where_their_feet_touch_the_floor_of_a_ship_on_its_rail_walks() {
    let mut scene = a_scene(None);
    let mut player = a_walker_out_there(&mut scene);
    let deck = a_deck_on_its_rail(&mut scene, &mut player, DISTANCE);
    put_aboard(&mut scene, deck, [3.0, 2.65, 4.5]);
    tick_and_follow(&mut scene, &mut player, 5);
    player.hold(&[KeyCode::KeyW]);
    tick_and_follow(&mut scene, &mut player, 6);
    player.hold(&[]);
    tick_and_follow(&mut scene, &mut player, 10);
    assert_eq!(player_pose(&scene, 1).grid, ship_id(deck), "aboard");
    let now = eyes_in_their_frame(&scene, 1);
    assert!(now[2] < 4.0, "walked toward -z: {now:?}");
    assert!((now[1] - 2.65).abs() < 0.01, "on the floor: {now:?}");
}
