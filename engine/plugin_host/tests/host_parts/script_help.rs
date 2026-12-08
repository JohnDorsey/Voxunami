//! `help(thing)` in code: what the things the server gives a script have, in the words their declarations gave them, and
//! what of them the one asking may not read (`scripting-data-review.md` section 3).

use plugin_host::Subject;

use super::script_data::{grid_of_number, one, plugin_with_things, reading, run};
use super::*;

const NEEDS: &str = " (needs engine:script.observe_other_players)";

#[test]
fn help_alone_says_what_a_script_starts_with() {
    let (mut rig, mut root, _second) = reading();
    assert_eq!(
        run(&mut rig, &mut root, ">help()"),
        [
            "server: the server and what is in it: help(server)",
            "get_calling_player(): the player whose line this is: help(get_calling_player())",
            "CONSOLE_PLAYER, OWNERLESS_BLOCK_PLAYER: the console, and a block with no owner, as players: help(CONSOLE_PLAYER)",
            "commands: the server's commands as functions: help(commands), help(commands.NAME)",
            "help(thing): what a thing the server gives has",
        ]
    );
    // it is something done, with nothing to show after it
    assert_eq!(run(&mut rig, &mut root, ">x = help()").len(), 5);
    assert_eq!(run(&mut rig, &mut root, ">x is None"), ["True"]);
}

#[test]
fn help_of_oneself_lists_what_can_be_read_in_the_words_it_was_declared_with() {
    let (mut rig, _root, mut second) = reading();
    assert_eq!(
        run(&mut rig, &mut second, ">help(get_calling_player())"),
        [
            "a player has:",
            "  broken: never readable",
            "  colour: their colour",
            "  key: who they are, 64 hexadecimal digits",
            "  mood: how they feel",
            "  nickname: what they are called while they are here",
            "  may(command): whether they may use a command, such as 'tp' or 'ship.push'",
        ]
    );
}

#[test]
fn help_of_another_marks_what_the_one_asking_may_not_read() {
    let (mut rig, mut root, mut second) = reading();
    run(
        &mut rig,
        &mut second,
        ">other = server.players.get_by_nickname('player')",
    );
    assert_eq!(
        run(&mut rig, &mut second, ">help(other)"),
        [
            "a player has:".to_owned(),
            format!("  broken: never readable{NEEDS}"),
            "  colour: their colour".to_owned(),
            "  key: who they are, 64 hexadecimal digits".to_owned(),
            format!("  mood: how they feel{NEEDS}"),
            "  nickname: what they are called while they are here".to_owned(),
            "  may(command): whether they may use a command, such as 'tp' or 'ship.push'"
                .to_owned(),
        ]
    );
    // root may read it all, and is told of no permission
    run(
        &mut rig,
        &mut root,
        ">other = server.players.get_by_nickname('player_2')",
    );
    let said = run(&mut rig, &mut root, ">help(other)");
    assert!(said.iter().all(|line| !line.contains("needs")), "{said:?}");
}

#[test]
fn help_of_a_ship_has_a_line_for_every_attribute_a_ship_has_and_the_ship_one_is_aboard_is_unmarked()
{
    let (mut rig, mut root, mut second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    let declared = PluginHost::new(vec![plugin_with_things()], &sample_world(&game()))
        .unwrap()
        .script_attributes()
        .iter()
        .filter(|attribute| attribute.subject() == Subject::Ship)
        .count();
    assert!(declared > 10, "{declared}");
    let said = run(
        &mut rig,
        &mut second,
        ">help(server.ships.get_by_number(0))",
    );
    assert_eq!(said[0], "a ship has:");
    assert_eq!(said.len(), declared + 1, "{said:?}");
    assert!(said.contains(&"  number: the number the commands say it by".to_owned()));
    assert!(said.contains(&format!("  mass: in kilograms{NEEDS}")));
    run(&mut rig, &mut root, "/perm grant everyone board");
    let _ = second.replies();
    run(&mut rig, &mut second, "/board 0");
    let said = run(
        &mut rig,
        &mut second,
        ">help(server.ships.get_by_number(0))",
    );
    assert!(
        said.contains(&"  mass: in kilograms".to_owned()),
        "{said:?}"
    );
}

#[test]
fn help_of_the_server_and_of_its_collections() {
    let (mut rig, mut root, _second) = reading();
    assert_eq!(
        run(&mut rig, &mut root, ">help(server)"),
        [
            "server has:",
            "  players: the players who are connected: help(server.players)",
            "  ships: the ships: help(server.ships)",
            "  planets: the planets: help(server.planets)",
            "  levels: the levels: help(server.levels)",
            "  shared_variables: variables the server keeps for scripts to share: help(server.shared_variables)",
            "  shared_functions: functions the server keeps for scripts to share: help(server.shared_functions)",
            "  screens: screens a script shows a player: help(server.screens)",
            "  ticks: the world's clock, in ticks",
        ]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">help(server.players)"),
        [
            "server.players has:",
            "  get_all(): every player who is connected",
            "  get_by_nickname(name): the player of a nickname",
            "  get_by_key(key): the player of a key",
        ]
    );
    for (collection, ways) in [
        ("ships", vec!["get_all()", "get_by_number(number)"]),
        (
            "planets",
            vec!["get_all()", "get_by_number(number)", "get_by_name(name)"],
        ),
        ("levels", vec!["get_all()", "get_by_name(name)"]),
    ] {
        let said = run(&mut rig, &mut root, &format!(">help(server.{collection})"));
        assert_eq!(said[0], format!("server.{collection} has:"));
        let listed: Vec<&str> = said[1..]
            .iter()
            .map(|line| line.trim_start().split(':').next().unwrap())
            .collect();
        assert_eq!(listed, ways, "{collection}");
    }
}

#[test]
fn every_way_help_names_is_there() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, "/make planet 400");
    let planet = one(&mut rig, &mut root, ">server.planets.get_all()[0].name");
    let level = one(&mut rig, &mut root, ">server.levels.get_all()[0].name");
    for call in [
        "server.players.get_all()".to_owned(),
        "server.players.get_by_nickname('player')".to_owned(),
        "server.players.get_by_key(get_calling_player().key)".to_owned(),
        "server.ships.get_all()".to_owned(),
        "server.ships.get_by_number(0)".to_owned(),
        "server.planets.get_all()".to_owned(),
        "server.planets.get_by_number(1)".to_owned(),
        format!("server.planets.get_by_name({planet})"),
        "server.levels.get_all()".to_owned(),
        format!("server.levels.get_by_name({level})"),
    ] {
        let said = run(&mut rig, &mut root, &format!(">found = {call}"));
        assert!(said.is_empty(), "{call}: {said:?}");
    }
}

#[test]
fn the_old_spellings_of_the_lookups_are_gone() {
    // (the owner renamed them on 2026-12-07: each lookup begins with `get_`)
    let (mut rig, mut root, _second) = reading();
    for call in [
        "server.players.all()",
        "server.ships.all()",
        "server.planets.all()",
        "server.levels.all()",
        "server.planets.by_name('x')",
        "server.levels.by_name('x')",
        "server.shared_variables.all()",
        "server.shared_variables.by_name('x')",
        "server.players.by_nickname('player')",
        "server.players.by_key('x')",
        "server.ships.by_number(0)",
        "server.planets.by_number(0)",
    ] {
        let said = one(&mut rig, &mut root, &format!(">{call}"));
        assert!(
            said.starts_with("RuntimeError: there is no function")
                || said.starts_with("AttributeError"),
            "{call}: {said}"
        );
    }
}

#[test]
fn help_of_numbers_that_are_a_place_or_a_speed() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, ">ship = server.ships.get_by_number(0)");
    for (code, line) in [
        (
            "ship.position_in_level",
            "a position: .x .y .z in voxels; it has no arithmetic",
        ),
        (
            "ship.velocity_in_level",
            "a velocity: .x .y .z in voxels a second; it has no arithmetic",
        ),
        (
            "ship.spin",
            "a spin: .x .y .z in radians a second; it has no arithmetic",
        ),
    ] {
        assert_eq!(one(&mut rig, &mut root, &format!(">help({code})")), line);
    }
}

#[test]
fn help_of_a_thing_that_is_gone_still_says_what_one_has() {
    let (mut rig, mut root, _second) = reading();
    run(&mut rig, &mut root, "/make ship 10");
    run(&mut rig, &mut root, ">ship = server.ships.get_by_number(0)");
    run(&mut rig, &mut root, "/remove 0");
    assert!(rig.server.world().grids().get(grid_of_number(0)).is_none());
    assert_eq!(run(&mut rig, &mut root, ">help(ship)")[0], "a ship has:");
}

#[test]
fn help_of_the_commands_is_the_help_command() {
    let (mut rig, mut root, mut second) = reading();
    let typed = run(&mut rig, &mut root, "/help");
    assert_eq!(run(&mut rig, &mut root, ">help(commands)"), typed);
    let typed = run(&mut rig, &mut root, "/help make");
    assert_eq!(run(&mut rig, &mut root, ">help(commands.make)"), typed);
    let typed = run(&mut rig, &mut root, "/help perm group add");
    assert_eq!(
        run(&mut rig, &mut root, ">help(commands.perm.group.add)"),
        typed
    );
    // one who may not use a command is told so
    run(&mut rig, &mut root, "/perm deny everyone remove");
    let _ = second.replies();
    let typed = run(&mut rig, &mut second, "/help remove");
    assert_eq!(run(&mut rig, &mut second, ">help(commands.remove)"), typed);
}

#[test]
fn help_of_a_result_says_what_a_result_has() {
    let (mut rig, mut root, _second) = reading();
    run(
        &mut rig,
        &mut root,
        ">good = commands.help('make')\nbad = commands.make('ship', 'x')",
    );
    let said = run(&mut rig, &mut root, ">help(good)");
    assert_eq!(
        said,
        [
            "a command's success has:",
            "  ok: True",
            "  value: what the command gave, or None",
            "  message: what it said",
            "  command: the command that was called",
            "  unwrap(), unwrap_or(default): the value",
        ]
    );
    let said = run(&mut rig, &mut root, ">help(bad)");
    assert_eq!(
        said,
        [
            "a command's failure has:",
            "  ok: False",
            "  reason: why, as an identifier such as engine:not_permitted",
            "  message: why, in words",
            "  command: the command that was called",
            "  unwrap_or(default): the default; unwrap(), and using it as a success, raise",
        ]
    );
}

#[test]
fn help_of_anything_else_says_what_help_knows() {
    let (mut rig, mut root, _second) = reading();
    const KNOWS: &str = "help() knows what the server gives a script (server, get_calling_player(), commands and what they hold); this is of type ";
    run(&mut rig, &mut root, ">class Player:\n    pass");
    for (code, kind) in [
        ("5", "int"),
        ("'text'", "str"),
        ("[get_calling_player()]", "list"),
        ("{'a': 1}", "dict"),
        ("Player()", "Player"),
        ("None", "NoneType"),
        ("len", "builtin_function_or_method"),
    ] {
        assert_eq!(
            run(&mut rig, &mut root, &format!(">help({code})")),
            [format!("{KNOWS}{kind}")],
            "{code}"
        );
    }
    assert_eq!(
        run(&mut rig, &mut root, ">help(1, 2)"),
        ["TypeError: help() takes one thing"]
    );
}

#[test]
fn the_console_asks_for_help_too() {
    let (mut rig, _root, _second) = reading();
    assert_eq!(rig.server.run_console_command(">help()").len(), 5);
    assert_eq!(
        rig.server.run_console_command(">help(server)")[0],
        "server has:"
    );
}
