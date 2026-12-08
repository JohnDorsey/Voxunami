//! What only Cave knows, as a script reads it: how a player moves and how fast, who pilots which ship, and the game mode.

mod common;

use common::{
    FLOOR, Player, SEED, Scene, each_tick, flat_floor, player_pose, say, scene_with_a_deck,
    ship_id, tick_and_follow, walker_on_the_deck,
};
use plugin_host::{PluginHost, Seen, Subject};
use voxunami_cave::content::CaveContent;
use voxunami_cave::plugins::cave_plugins;

/// Three numbers a script printed as a tuple.
fn three(said: &str) -> [f64; 3] {
    let numbers: Vec<f64> = said
        .trim_matches(['(', ')'])
        .split(", ")
        .map(|number| number.parse().unwrap_or_else(|_| panic!("{said}")))
        .collect();
    numbers.try_into().unwrap_or_else(|_| panic!("{said}"))
}

/// The three numbers of a velocity attribute of the player.
fn velocity(scene: &mut Scene, player: &mut Player, name: &str) -> [f64; 3] {
    three(&say(
        scene,
        player,
        &format!(">v = get_calling_player().{name}\n(v.x, v.y, v.z)"),
    ))
}

fn close(first: [f64; 3], second: [f64; 3], within: f64) -> bool {
    (0..3).all(|axis| (first[axis] - second[axis]).abs() < within)
}

/// A walker standing on the deck, with nothing left to be told.
fn aboard() -> (Scene, Player) {
    let mut scene = scene_with_a_deck();
    let mut player = walker_on_the_deck(&mut scene);
    assert_eq!(player_pose(&scene, 1).grid, ship_id(0), "aboard the deck");
    player.take_command_replies();
    (scene, player)
}

#[test]
fn a_walker_who_stands_neither_flies_nor_pushes_nor_is_buckled_nor_pilots() {
    let (mut scene, mut player) = aboard();
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">(get_calling_player().flying, get_calling_player().thrusters, get_calling_player().buckled, get_calling_player().piloting)"
        ),
        "(False, False, False, None)"
    );
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().ship.pilot is None"
        ),
        "True"
    );
    for name in ["velocity_in_level", "velocity_in_ship"] {
        let read = velocity(&mut scene, &mut player, name);
        assert!(close(read, [0.0; 3], 0.01), "{name}: {read:?}");
    }
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().velocity_in_planet is None"
        ),
        "True"
    );
}

#[test]
fn flying_thrusters_and_the_buckle_are_read_as_the_commands_set_them() {
    let (mut scene, mut player) = aboard();
    say(&mut scene, &mut player, "/ship buckle");
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().buckled"),
        "True"
    );
    say(&mut scene, &mut player, "/ship unbuckle");
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().buckled"),
        "False"
    );
    say(&mut scene, &mut player, "/thrusters");
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().thrusters"),
        "True"
    );
    say(&mut scene, &mut player, "/fly");
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().flying"),
        "True"
    );
    say(&mut scene, &mut player, "/fly");
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().flying"),
        "False"
    );
}

#[test]
fn a_pilot_and_their_ship_name_each_other() {
    let (mut scene, mut player) = aboard();
    say(&mut scene, &mut player, "/ship pilot");
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().piloting == get_calling_player().ship"
        ),
        "True"
    );
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().ship.pilot == get_calling_player()"
        ),
        "True"
    );
    say(&mut scene, &mut player, "/ship pilot");
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">(get_calling_player().piloting, get_calling_player().ship.pilot)"
        ),
        "(None, None)"
    );
}

#[test]
fn a_walker_carried_by_a_ship_goes_with_it_in_the_level_and_not_at_all_in_the_ship() {
    let (mut scene, mut player) = aboard();
    // buckled, so that a ship given a speed by hand does not strike them
    say(&mut scene, &mut player, "/ship buckle");
    each_tick(&mut scene, &mut player, 1, |world, _| {
        world
            .set_grid_velocity(ship_id(0), [3.0, 0.0, -2.0], [0.0; 3])
            .unwrap();
    });
    player.take_command_replies();
    let in_level = velocity(&mut scene, &mut player, "velocity_in_level");
    assert!(close(in_level, [3.0, 0.0, -2.0], 0.01), "{in_level:?}");
    let in_ship = velocity(&mut scene, &mut player, "velocity_in_ship");
    assert!(close(in_ship, [0.0; 3], 0.01), "{in_ship:?}");
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().ship.velocity_in_level.x"
        ),
        "3.0"
    );
}

#[test]
fn a_walker_who_is_falling_is_going_down() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    let mut player = scene.rig.join_walking([20.0, FLOOR + 60.0, 24.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    // (Settling takes as many ticks as the window's meshing threads need, and on a busy machine the walker has landed by
    // its end: they are lifted again, so that the fall that is read began ten ticks before.)
    say(
        &mut scene,
        &mut player,
        &format!("/tp 20 {} 24", FLOOR + 60.0),
    );
    tick_and_follow(&mut scene, &mut player, 10);
    player.take_command_replies();
    let falling = velocity(&mut scene, &mut player, "velocity_in_level");
    assert!(falling[1] < -2.0, "{falling:?}");
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().velocity_in_ship is None"
        ),
        "True"
    );
}

#[test]
fn the_game_mode_is_the_servers_and_anyone_may_read_it() {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    let mut player = scene.rig.join_walking([20.0, FLOOR + 8.0, 24.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    player.take_command_replies();
    assert_eq!(
        say(&mut scene, &mut player, ">server.game_mode"),
        "'creative'"
    );
    say(&mut scene, &mut player, "/gamemode survival");
    assert_eq!(
        say(&mut scene, &mut player, ">server.game_mode"),
        "'survival'"
    );
}

#[test]
fn what_cave_shows_of_a_player_or_a_ship_is_their_own_business_and_the_mode_is_anyones() {
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let host = PluginHost::new(cave_plugins(&content), &world).unwrap();
    let attributes = host.script_attributes();
    let seen = |subject, name: &str| {
        attributes
            .iter()
            .find(|attribute| attribute.subject() == subject && attribute.name() == name)
            .unwrap_or_else(|| panic!("{subject:?}.{name}"))
            .seen()
    };
    for name in [
        "flying",
        "thrusters",
        "buckled",
        "piloting",
        "velocity_in_level",
        "velocity_in_ship",
        "velocity_in_planet",
    ] {
        assert_eq!(
            seen(Subject::Player, name),
            Seen::ByThoseItConcerns,
            "{name}"
        );
    }
    assert_eq!(seen(Subject::Ship, "pilot"), Seen::ByThoseItConcerns);
    assert_eq!(seen(Subject::Server, "game_mode"), Seen::ByAnyone);
}

#[test]
fn help_in_cave_says_what_caves_plugins_declared() {
    let (mut scene, mut player) = aboard();
    let me = say(&mut scene, &mut player, ">help(get_calling_player())");
    for line in [
        "a player has:",
        "  flying: whether they fly rather than walk",
        "  position_in_level: where they are in the level, aboard anything or not",
        "  piloting: the ship their keys fly, or None",
    ] {
        assert!(me.contains(line), "{line}: {me}");
    }
    assert!(!me.contains("needs"), "{me}");
    let server = say(&mut scene, &mut player, ">help(server)");
    assert!(
        server.contains("  game_mode: creative or survival"),
        "{server}"
    );
    let command = say(&mut scene, &mut player, ">help(commands.gamemode.creative)");
    assert_eq!(
        command,
        say(&mut scene, &mut player, "/help gamemode creative")
    );
}
