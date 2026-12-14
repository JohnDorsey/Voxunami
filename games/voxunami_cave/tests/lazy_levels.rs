//! A level that nothing is in is not placed (`docs/decisions/scale-charter.md`, rule 1; `docs/many-bodies-options.md`, step 2), and nobody can tell.
//!
//! Each test runs two worlds in lockstep from the same start with the same commands: one that places the rails of every level in every tick (the oracle: how every world was
//! run before) and one that places only the levels with something in them. Where a player is, or goes, the two must be the same **to the bit**: a rail is a function of the world's
//! clock, so a level that was left alone and is entered is put where it would be, at once, before anything reads it. The ships are compared to the bit, as text printed with `{:?}`, which
//! prints an `f64` so that two different numbers never look the same, **at the same tick of the world's clock** (the two scenes are brought to the same tick first: how long a player takes to
//! settle is not the same twice, because terrain is made by threads). The players are compared to a thousandth of a voxel, which the worlds cannot keep to the bit for the same reason, and
//! which is nothing against what a level that was not put (a planet is thousands of voxels from where it was a tick ago) or put twice would show.
mod common;

use common::{Scene, eyes_in_their_frame, length, minus, player_pose, say, tick_and_follow};
use game_shell::{GameContent, GameDefinition};
use voxel_space::GridId;
use voxunami_cave::Cave;
use voxunami_cave::content::CaveContent;

/// Two scenes in the world of the game (the solar system of the level Cosmos in it), the first the oracle and the second the one that places only what has something in it, each with
/// a player who has stood on the ground of the home planet of the first level.
fn two_worlds() -> [(Scene, common::Player); 2] {
    [true, false].map(|every_level| {
        let content = CaveContent::new();
        let world = content.new_world(common::SEED);
        let mut scene = Scene::in_this_world(content, world);
        scene.rig.server.set_placing_every_level(every_level);
        let mut player = scene
            .rig
            .join_walking(Cave::default_camera().position, 0.0, 0.0);
        scene.rig.settle(&mut [&mut player]);
        (scene, player)
    })
}

/// Ticks the scene that is behind until both are at the same tick of the world's clock.
fn bring_to_the_same_tick(worlds: &mut [(Scene, common::Player); 2]) {
    loop {
        let clocks = [0, 1].map(|index| worlds[index].0.rig.server.world().clock());
        let Some(behind) = (0..2).find(|index| clocks[*index] < clocks[1 - *index]) else {
            return;
        };
        let (scene, player) = &mut worlds[behind];
        tick_and_follow(scene, player, 1);
    }
}

/// Says whether the two players are in the same frame and at the same place in it, to a thousandth of a voxel.
fn the_players_agree(worlds: &[(Scene, common::Player); 2]) -> Result<(), String> {
    let frames = [0, 1].map(|index| player_pose(&worlds[index].0, 1).grid);
    if frames[0] != frames[1] {
        return Err(format!("in the frames {frames:?}"));
    }
    let places = [0, 1].map(|index| eyes_in_their_frame(&worlds[index].0, 1));
    let apart = length(minus(places[0], places[1]));
    if apart < 1e-3 {
        Ok(())
    } else {
        Err(format!("{apart} voxels apart: {places:?}"))
    }
}

/// Every ship of a scene's world, with all that a rail decides of it, as text.
fn ships_of(scene: &Scene) -> Vec<(GridId, String)> {
    scene
        .rig
        .server
        .world()
        .grids()
        .iter()
        .map(|(id, ship)| {
            (
                id,
                format!(
                    "level {:?} pose {:?} velocity {:?} turning {:?}",
                    ship.level, ship.pose, ship.linear_velocity, ship.angular_velocity
                ),
            )
        })
        .collect()
}

/// The ships of the level whose number is `level`, as text.
fn ships_in_level(scene: &Scene, level: &str) -> Vec<(GridId, String)> {
    let wanted = scene
        .rig
        .server
        .world()
        .level_index(&level.parse().expect("a level name"))
        .expect("the world has the level");
    scene
        .rig
        .server
        .world()
        .grids()
        .iter()
        .filter(|(_, ship)| ship.level == wanted)
        .map(|(id, ship)| {
            (
                id,
                format!(
                    "pose {:?} velocity {:?} turning {:?}",
                    ship.pose, ship.linear_velocity, ship.angular_velocity
                ),
            )
        })
        .collect()
}

/// Runs a tick in both worlds and says where the players are in each.
fn tick_both(worlds: &mut [(Scene, common::Player); 2], count: usize) {
    for (scene, player) in worlds.iter_mut() {
        tick_and_follow(scene, player, count);
    }
    bring_to_the_same_tick(worlds);
}

fn say_in_both(worlds: &mut [(Scene, common::Player); 2], command: &str) -> [String; 2] {
    let [first, second] = worlds;
    let replies = [
        say(&mut first.0, &mut first.1, command),
        say(&mut second.0, &mut second.1, command),
    ];
    bring_to_the_same_tick(worlds);
    replies
}

#[test]
fn a_player_who_goes_to_another_level_finds_it_where_it_would_be_if_it_had_been_placed_all_along() {
    let mut worlds = two_worlds();
    // Time passes with nobody in the level of the solar system: a quarter of a minute of the world.
    tick_both(&mut worlds, 300);
    the_players_agree(&worlds).expect("before the player goes");
    let replies = say_in_both(&mut worlds, "/level go cosmos");
    assert!(
        replies
            .iter()
            .all(|reply| reply.contains("you are now in voxunami_cave:cosmos")),
        "{replies:?}"
    );
    // At once and on every tick after, the level is the same in both worlds, and so is the player standing on the Earth.
    for tick in 0..80 {
        assert_eq!(
            ships_in_level(&worlds[0].0, "voxunami_cave:cosmos"),
            ships_in_level(&worlds[1].0, "voxunami_cave:cosmos"),
            "the level Cosmos, {tick} ticks after the player went"
        );
        the_players_agree(&worlds)
            .unwrap_or_else(|why| panic!("the player, {tick} ticks after they went: {why}"));
        tick_both(&mut worlds, 1);
    }
}

#[test]
fn a_player_sent_to_a_body_of_another_level_by_tp_lands_where_the_oracle_lands_them() {
    let mut worlds = two_worlds();
    tick_both(&mut worlds, 300);
    let replies = say_in_both(&mut worlds, "/tp voxunami_cave:cosmos_mars");
    assert!(
        replies.iter().all(|reply| reply.contains("you are on")),
        "{replies:?}"
    );
    for tick in 0..60 {
        the_players_agree(&worlds)
            .unwrap_or_else(|why| panic!("the player, {tick} ticks after /tp: {why}"));
        tick_both(&mut worlds, 1);
    }
    assert_eq!(
        ships_in_level(&worlds[0].0, "voxunami_cave:cosmos"),
        ships_in_level(&worlds[1].0, "voxunami_cave:cosmos")
    );
}

#[test]
fn a_level_that_was_left_is_the_same_when_the_player_comes_back() {
    let mut worlds = two_worlds();
    tick_both(&mut worlds, 40);
    say_in_both(&mut worlds, "/level go cosmos");
    tick_both(&mut worlds, 100);
    let first_level = "voxunami_cave:mini_cosmos";
    let replies = say_in_both(&mut worlds, &format!("/level go {first_level}"));
    assert!(
        replies.iter().all(|reply| reply.contains("you are now in")),
        "{replies:?}"
    );
    // The level of the solar system is left alone for a minute, and the player comes back to it.
    tick_both(&mut worlds, 1200);
    for tick in 0..40 {
        assert_eq!(
            ships_in_level(&worlds[0].0, first_level),
            ships_in_level(&worlds[1].0, first_level),
            "the first level, {tick} ticks after the player came back"
        );
        the_players_agree(&worlds).expect("the player");
        tick_both(&mut worlds, 1);
    }
    say_in_both(&mut worlds, "/level go cosmos");
    for tick in 0..40 {
        assert_eq!(
            ships_in_level(&worlds[0].0, "voxunami_cave:cosmos"),
            ships_in_level(&worlds[1].0, "voxunami_cave:cosmos"),
            "the level Cosmos, {tick} ticks after the player came back to it"
        );
        the_players_agree(&worlds).expect("the player");
        tick_both(&mut worlds, 1);
    }
}

#[test]
fn a_world_is_saved_with_every_level_where_it_would_be_whether_or_not_anyone_visited() {
    let mut worlds = two_worlds();
    tick_both(&mut worlds, 400);
    for (scene, _) in worlds.iter_mut() {
        scene.rig.server.catch_up_every_level();
    }
    assert_eq!(ships_of(&worlds[0].0), ships_of(&worlds[1].0));
}
