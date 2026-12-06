//! Code typed by a player of Cave: a line after `>` goes from the window to the server, is run there as the player and answers in
//! the player's replies (scripting-spec.md section 9). Every player of the test rig is root, so the permission is not the
//! point here (`plugin_host`'s tests have it); the way through the window and the network is.

mod common;

use common::{Player, Rig, SEED, Scene};
use plugin_host::PluginHost;
use voxunami_cave::content::CaveContent;
use voxunami_cave::plugins::cave_plugins;

fn rig() -> Rig {
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let plugins = cave_plugins(&content);
    Rig::with_plugins(content, world, plugins)
}

fn joined(rig: &mut Rig) -> Player {
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.take_command_replies();
    player
}

/// Sends a line and lets the server answer it.
fn typed(rig: &mut Rig, player: &mut Player, line: &str) -> Vec<String> {
    player.send_command_line(line).unwrap();
    for _ in 0..4 {
        rig.step();
        player.advance().unwrap();
    }
    rig.settle(&mut [player]);
    player.take_command_replies()
}

#[test]
fn a_line_after_a_greater_than_sign_is_run_by_the_server_as_the_player() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    assert_eq!(typed(&mut rig, &mut player, ">6 * 7"), ["42"]);
    assert_eq!(
        typed(&mut rig, &mut player, ">get_calling_player().nickname"),
        ["'player'"]
    );
    assert_eq!(typed(&mut rig, &mut player, ">print('seen')"), ["seen"]);
}

#[test]
fn what_a_player_defines_is_kept_for_the_next_line() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    assert_eq!(
        typed(&mut rig, &mut player, ">count = 3"),
        Vec::<String>::new()
    );
    assert_eq!(typed(&mut rig, &mut player, ">count * count"), ["9"]);
}

#[test]
fn a_hole_of_the_window_inside_code_is_filled_in_before_the_line_is_sent() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    // `.ambient` says a line of text; it reaches the server as a Python string
    assert_eq!(
        typed(&mut rig, &mut player, ">'ambient' in {.ambient}"),
        ["True"]
    );
}

#[test]
fn a_code_hole_in_a_command_of_the_server_gives_its_value() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    let direct = typed(&mut rig, &mut player, "/gamemode creative");
    typed(&mut rig, &mut player, "/gamemode survival");
    let through_code = typed(&mut rig, &mut player, "/gamemode {>'creative'}");
    assert!(!direct.is_empty());
    assert_eq!(through_code, direct);
}

#[test]
fn a_failure_in_code_is_told_to_the_player_and_the_game_goes_on() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    assert_eq!(
        typed(&mut rig, &mut player, ">1 / 0"),
        ["ZeroDivisionError: division by zero"]
    );
    assert_eq!(
        typed(&mut rig, &mut player, ">import re"),
        ["ModuleNotFoundError: No module named 're'"]
    );
    assert_eq!(typed(&mut rig, &mut player, ">6 * 7"), ["42"]);
}

/// Every command and subcommand Cave has, as the words of its path.
fn cave_commands() -> Vec<Vec<String>> {
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let host = PluginHost::new(cave_plugins(&content), &world).unwrap();
    host.command_nodes()
        .iter()
        .filter(|node| node.typed_as.is_none())
        .map(|node| node.id.path().to_vec())
        .collect()
}

#[test]
fn every_command_of_cave_can_be_written_as_python() {
    // (words Python keeps for itself cannot follow a dot)
    let keywords = [
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return",
        "try", "while", "with", "yield",
    ];
    let commands = cave_commands();
    assert!(commands.len() > 30, "{}", commands.len());
    for path in &commands {
        for word in path {
            assert!(!keywords.contains(&word.as_str()), "{path:?}");
        }
    }
}

#[test]
fn every_command_of_cave_is_there_from_code() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    for path in cave_commands() {
        let name = format!("commands.{}", path.join("."));
        assert_eq!(
            typed(&mut rig, &mut player, &format!(">{name}")),
            std::slice::from_ref(&name),
            "{name}"
        );
    }
}

#[test]
fn a_command_of_cave_called_from_code_does_what_the_typed_one_does() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    let direct = typed(&mut rig, &mut player, "/gamemode creative");
    typed(&mut rig, &mut player, "/gamemode survival");
    assert_eq!(
        typed(&mut rig, &mut player, ">r = commands.gamemode.creative()"),
        direct
    );
    assert_eq!(typed(&mut rig, &mut player, ">r.ok"), ["True"]);
    assert_eq!(typed(&mut rig, &mut player, ">r.message == ''"), ["False"]);
}

#[test]
fn what_a_player_defined_is_there_after_the_world_is_saved_and_loaded() {
    let mut scene = Scene::new();
    let mut player = joined(&mut scene.rig);
    for line in [
        ">from math import sqrt",
        ">side = 12",
        ">def diagonal():
    return round(sqrt(2) * side, 3)",
        ">ships = server.ships",
    ] {
        assert_eq!(
            typed(&mut scene.rig, &mut player, line),
            Vec::<String>::new(),
            "{line}"
        );
    }
    // saved as a server that goes on running saves it, to a world file that another server loads
    let mut scene = scene.restarted();
    let mut player = joined(&mut scene.rig);
    assert_eq!(
        typed(&mut scene.rig, &mut player, ">diagonal()"),
        ["not saved from last time: `ships` (Ships)", "16.971"]
    );
    assert_eq!(
        typed(
            &mut scene.rig,
            &mut player,
            ">get_calling_player().nickname"
        ),
        ["'player'"]
    );
}
