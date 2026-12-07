//! Code after `>` and in `{>}` holes, through a server as a player types it (scripting-spec.md section 9, phase 5).
//!
//! The first player is root; the second and third are nobody in particular, so what is for ops is not for them.

use super::*;

/// Root (`player`), `player_2` and `player_3`, all logged in.
fn scripted() -> (Rig, Client, Client, Client) {
    scripted_with(None)
}

fn scripted_with(secret: Option<[u8; 32]>) -> (Rig, Client, Client, Client) {
    let game = game();
    let world = sample_world(&game);
    let mut host = PluginHost::new(vec![plugin_with_access()], &world)
        .unwrap()
        .with_roots(Roots::of([key_of(1)]));
    if let Some(secret) = secret {
        host = host.with_script_secret(secret);
    }
    let (listener, connector) = loopback_listener();
    let layout = world.main().overrides.layout().clone();
    let block = layout.channel_index(&id("core:block")).unwrap();
    let malformed = host.malformed_messages_counter();
    let server = Server::new(
        ServerConfig::new(id("test_game:game")),
        world,
        &game.registries(),
        Box::new(host),
        Box::new(listener),
    )
    .unwrap();
    let mut rig = Rig {
        server,
        connector,
        block,
        malformed,
        declared: Vec::new(),
        checked: Ok(()),
        joined: 0,
    };
    let mut root = rig.join();
    let mut second = rig.join();
    let mut third = rig.join();
    rig.server.step();
    let _ = (root.replies(), second.replies(), third.replies());
    (rig, root, second, third)
}

fn run(rig: &mut Rig, client: &mut Client, line: &str) -> Vec<String> {
    say(rig, client, line)
}

const NOT_FOR_YOU_TO_RUN: &str = "you may not use code: it is for ops";

// === who may run code ===

#[test]
fn root_runs_code_and_sees_what_it_gives() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(run(&mut rig, &mut root, ">1 + 1"), ["2"]);
    assert_eq!(run(&mut rig, &mut root, ">'a' + 'b'"), ["'ab'"]);
    assert_eq!(run(&mut rig, &mut root, "> 6 * 7"), ["42"]);
}

#[test]
fn a_line_that_gives_nothing_shows_nothing_and_print_shows_what_it_prints() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(run(&mut rig, &mut root, ">x = 5"), Vec::<String>::new());
    assert_eq!(
        run(&mut rig, &mut root, ">print('one')\nprint('two')"),
        ["one", "two"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">print('before'); 3"),
        ["before", "3"]
    );
}

#[test]
fn a_player_who_is_not_an_op_may_not_run_code_and_is_told_why() {
    let (mut rig, _root, mut second, _third) = scripted();
    assert_eq!(run(&mut rig, &mut second, ">1 + 1"), [NOT_FOR_YOU_TO_RUN]);
}

#[test]
fn an_administrator_can_give_the_permission_and_take_it_back() {
    let (mut rig, mut root, mut second, _third) = scripted();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            "/perm grant everyone engine:script.run"
        ),
        ["everyone is now allowed engine:script.run"]
    );
    assert_eq!(run(&mut rig, &mut second, ">1 + 1"), ["2"]);
    assert_eq!(
        run(&mut rig, &mut root, "/perm deny everyone engine:script.run"),
        ["everyone is now denied engine:script.run (in the place of an allow)"]
    );
    assert_eq!(
        run(&mut rig, &mut second, ">1 + 1"),
        ["you may not use code: a rule denies it to everyone"]
    );
}

#[test]
fn an_op_may_run_code_without_a_rule() {
    let (mut rig, mut root, mut second, _third) = scripted();
    run(&mut rig, &mut root, "/perm group add op player_2");
    let _ = second.replies();
    assert_eq!(run(&mut rig, &mut second, ">1 + 1"), ["2"]);
}

#[test]
fn the_permission_is_in_the_list_of_what_can_be_granted() {
    let (mut rig, mut root, _second, _third) = scripted();
    // (code is shown as `code` where a command is shown as `/name`)
    let said = run(&mut rig, &mut root, "/perm who engine:script.run");
    assert_eq!(
        said,
        [
            "a new player may not use code: no rule, and it is for ops only",
            "root may: player (8a88e3dd)",
            "the ops may: no rule, and it is for ops"
        ]
    );
}

// === sessions ===

#[test]
fn what_a_player_defines_stays_for_their_next_line_and_is_theirs_alone() {
    let (mut rig, mut root, mut second, _third) = scripted();
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    assert_eq!(
        run(&mut rig, &mut root, ">total = 40"),
        Vec::<String>::new()
    );
    assert_eq!(
        run(&mut rig, &mut root, ">def add(n): return n + 2"),
        Vec::<String>::new()
    );
    assert_eq!(run(&mut rig, &mut root, ">add(total)"), ["42"]);
    let said = run(&mut rig, &mut second, ">total");
    assert_eq!(said.len(), 1);
    assert!(said[0].starts_with("NameError"), "{said:?}");
}

#[test]
fn a_player_who_says_goodbye_finds_their_variables_on_return() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(run(&mut rig, &mut root, ">kept = 1"), Vec::<String>::new());
    root.send(&ClientMessage::Goodbye);
    rig.server.step();
    // the same identity connects again: the first ordinal is root's
    rig.joined = 0;
    let mut root_again = rig.join();
    rig.server.step();
    let _ = root_again.replies();
    assert_eq!(run(&mut rig, &mut root_again, ">kept"), ["1"]);
}

// === what a script sees ===

#[test]
fn a_player_sees_themselves_by_get_calling_player() {
    let (mut rig, mut root, mut second, _third) = scripted();
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    assert_eq!(
        run(&mut rig, &mut second, ">get_calling_player().nickname"),
        ["'player_2'"]
    );
    assert_eq!(
        run(&mut rig, &mut second, ">get_calling_player().key"),
        [format!("'{}'", key_of(2))]
    );
}

#[test]
fn the_players_connected_are_found_by_nickname_by_key_and_as_a_list() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.get_by_nickname('PLAYER_3').key"
        ),
        [format!("'{}'", key_of(3))]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            &format!(">server.players.get_by_key('{}').nickname", key_of(2))
        ),
        ["'player_2'"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">[p.nickname for p in server.players.get_all()]"
        ),
        ["['player', 'player_2', 'player_3']"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">len(server.players.get_all())"),
        ["3"]
    );
}

#[test]
fn a_nickname_nobody_has_is_an_error_that_says_so() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.get_by_nickname('zed')"
        ),
        ["LookupError: no player is called 'zed'"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.get_by_key('nonsense')"
        ),
        ["ValueError: 'nonsense' is not a key: a key is 64 hexadecimal digits"]
    );
}

#[test]
fn two_players_are_the_same_only_when_they_are_the_same_player() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.get_by_nickname('player_2') == server.players.get_by_nickname('player_2')"
        ),
        ["True"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.get_by_nickname('player_2') == server.players.get_by_nickname('player_3')"
        ),
        ["False"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">get_calling_player() in server.players.get_all()"
        ),
        ["True"]
    );
}

#[test]
fn a_player_who_left_is_an_error_not_a_stale_answer() {
    let (mut rig, mut root, mut second, _third) = scripted();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">other = server.players.get_by_nickname('player_2')"
        ),
        Vec::<String>::new()
    );
    assert_eq!(run(&mut rig, &mut root, ">other.nickname"), ["'player_2'"]);
    second.send(&ClientMessage::Goodbye);
    rig.server.step();
    assert_eq!(
        run(&mut rig, &mut root, ">other.nickname"),
        ["LookupError: that player is not here"]
    );
    // what identifies them still reads, because the object carries it
    assert_eq!(
        run(&mut rig, &mut root, ">other.key"),
        [format!("'{}'", key_of(2))]
    );
}

#[test]
fn the_server_has_a_clock_in_ticks_and_the_script_cannot_set_it() {
    let (mut rig, mut root, _second, _third) = scripted();
    let said = run(&mut rig, &mut root, ">server.ticks");
    assert!(said[0].parse::<u64>().is_ok(), "{said:?}");
    let said = run(&mut rig, &mut root, ">server.ticks = 0");
    assert_eq!(
        said,
        [
            "AttributeError: cannot assign to attribute 'ticks' of 'Server': host objects are read-only"
        ]
    );
    let said = run(
        &mut rig,
        &mut root,
        ">get_calling_player().nickname = 'admin'",
    );
    assert!(said[0].contains("read-only"), "{said:?}");
    assert_eq!(
        run(&mut rig, &mut root, ">get_calling_player().nickname"),
        ["'player'"]
    );
}

#[test]
fn the_console_runs_code_and_is_the_console_player() {
    let (mut rig, _root, _second, _third) = scripted();
    assert_eq!(rig.server.run_console_command(">1 + 1"), ["2"]);
    assert_eq!(
        rig.server
            .run_console_command(">get_calling_player() == CONSOLE_PLAYER"),
        ["True"]
    );
    assert_eq!(
        rig.server
            .run_console_command(">len(server.players.get_all())"),
        ["3"]
    );
}

#[test]
fn me_is_not_a_name_in_code() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(&mut rig, &mut root, ">me"),
        ["NameError: name 'me' is not defined"]
    );
    assert_eq!(
        rig.server.run_console_command(">me"),
        ["NameError: name 'me' is not defined"]
    );
}

#[test]
fn the_console_player_has_a_name_and_no_key() {
    let (mut rig, _root, _second, _third) = scripted();
    let mut console = |code: &str| rig.server.run_console_command(code);
    assert_eq!(console(">CONSOLE_PLAYER.nickname"), ["'console'"]);
    assert_eq!(console(">CONSOLE_PLAYER.key is None"), ["True"]);
    assert_eq!(console(">type(CONSOLE_PLAYER).__name__"), ["'Player'"]);
    assert_eq!(
        console(">CONSOLE_PLAYER.nothing_at_all"),
        ["AttributeError: 'Player' object has no attribute 'nothing_at_all'"]
    );
    assert_eq!(console(">CONSOLE_PLAYER == CONSOLE_PLAYER"), ["True"]);
    assert_eq!(
        console(">CONSOLE_PLAYER in server.players.get_all()"),
        ["False"]
    );
}

#[test]
fn the_stand_in_for_a_block_with_no_owner_is_another_player_that_is_not_the_console() {
    let (mut rig, mut root, _second, _third) = scripted();
    let mut console = |code: &str| rig.server.run_console_command(code);
    assert_eq!(
        console(">OWNERLESS_BLOCK_PLAYER.nickname"),
        ["'server_block'"]
    );
    assert_eq!(console(">OWNERLESS_BLOCK_PLAYER.key is None"), ["True"]);
    assert_eq!(
        console(">OWNERLESS_BLOCK_PLAYER == CONSOLE_PLAYER"),
        ["False"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">get_calling_player() == OWNERLESS_BLOCK_PLAYER"
        ),
        ["False"]
    );
}

#[test]
fn a_player_is_not_the_console_and_is_what_get_calling_player_gives_them() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">get_calling_player() == CONSOLE_PLAYER"
        ),
        ["False"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">get_calling_player() == server.players.get_by_nickname('player')"
        ),
        ["True"]
    );
}

// === what a player may do ===

#[test]
fn may_says_whether_a_player_may_use_a_command() {
    let (mut rig, mut root, mut second, _third) = scripted();
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    // (root may use all; /rule tides is for ops, /build is for everyone)
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">get_calling_player().may('rule.tides')"
        ),
        ["True"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut second,
            ">get_calling_player().may('rule.tides')"
        ),
        ["False"]
    );
    assert_eq!(
        run(&mut rig, &mut second, ">get_calling_player().may('/build')"),
        ["True"]
    );
    // a rule changes the answer at once, as it changes what the command does
    run(&mut rig, &mut root, "/perm grant player_2 rule.tides");
    assert_eq!(
        run(
            &mut rig,
            &mut second,
            ">get_calling_player().may('rule.tides')"
        ),
        ["True"]
    );
    run(&mut rig, &mut root, "/perm deny player_2 build");
    assert_eq!(
        run(&mut rig, &mut second, ">get_calling_player().may('build')"),
        ["False"]
    );
    // the code to run code is among what can be asked about
    assert_eq!(
        run(
            &mut rig,
            &mut second,
            ">get_calling_player().may('engine:script.run')"
        ),
        ["True"]
    );
}

#[test]
fn the_console_may_use_everything_and_a_block_with_no_owner_what_an_op_may() {
    let (mut rig, _root, _second, _third) = scripted();
    let mut console = |code: &str| rig.server.run_console_command(code);
    for (command, console_may, block_may) in [
        ("build", "True", "True"),
        ("rule.tides", "True", "True"),
        ("perm.grant", "True", "False"),
    ] {
        assert_eq!(
            console(&format!(">CONSOLE_PLAYER.may('{command}')")),
            [console_may],
            "{command}"
        );
        assert_eq!(
            console(&format!(">OWNERLESS_BLOCK_PLAYER.may('{command}')")),
            [block_may],
            "{command}"
        );
    }
}

#[test]
fn a_rule_about_ops_reaches_a_block_with_no_owner_as_it_reaches_an_op() {
    let (mut rig, mut root, _second, _third) = scripted();
    run(&mut rig, &mut root, "/perm deny op rule.tides");
    assert_eq!(
        rig.server
            .run_console_command(">OWNERLESS_BLOCK_PLAYER.may('rule.tides')"),
        ["False"]
    );
}

#[test]
fn may_asks_about_one_command_and_says_what_it_could_not_read() {
    let (mut rig, mut root, _second, _third) = scripted();
    for (code, said) in [
        (
            ">get_calling_player().may('nothing')",
            "ValueError: there is no command nothing; /help lists them",
        ),
        (
            ">get_calling_player().may('rule.*')",
            "ValueError: may() asks about one command: rule.* names several",
        ),
        (
            ">get_calling_player().may('rule')",
            "ValueError: /rule does nothing by itself: name one of its subcommands, as rule.tides",
        ),
        (
            ">get_calling_player().may(5)",
            "TypeError: may() takes the name of a command, such as 'tp' or 'ship.push'",
        ),
        (
            ">get_calling_player().may()",
            "TypeError: may() takes the name of a command, such as 'tp' or 'ship.push'",
        ),
    ] {
        assert_eq!(run(&mut rig, &mut root, code), [said], "{code}");
    }
}

#[test]
fn what_another_player_may_do_is_for_those_who_may_observe_them() {
    let (mut rig, mut root, mut second, _third) = scripted();
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let said = run(
        &mut rig,
        &mut second,
        ">server.players.get_by_nickname('player').may('build')",
    );
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("PermissionError: you may not read what another player may do")
            && said[0].contains("engine:script.observe_other_players"),
        "{said:?}"
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.get_by_nickname('player_2').may('build')"
        ),
        ["True"]
    );
    // and themselves they may always ask about
    assert_eq!(
        run(
            &mut rig,
            &mut second,
            ">server.players.get_by_nickname('player_2').may('build')"
        ),
        ["True"]
    );
}

// === limits ===

#[test]
fn a_runaway_loop_is_stopped_and_the_server_goes_on() {
    let (mut rig, mut root, _second, _third) = scripted();
    let said = run(&mut rig, &mut root, ">while True:\n    pass");
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("ran out of steps"), "{said:?}");
    // the session and the server are fine
    assert_eq!(run(&mut rig, &mut root, ">1 + 1"), ["2"]);
}

#[test]
fn a_session_that_grows_too_big_is_stopped_with_words() {
    let (mut rig, mut root, _second, _third) = scripted();
    let said = run(&mut rig, &mut root, ">blocks = bytes(10000000)");
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("memory"), "{said:?}");
}

#[test]
fn modules_that_do_not_belong_are_not_there() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(&mut rig, &mut root, ">import re"),
        ["ModuleNotFoundError: No module named 're'"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">import math\nmath.floor(2.5)"),
        ["2"]
    );
}

// === the random stream ===

#[test]
fn random_numbers_come_from_the_servers_secret_the_players_key_and_nothing_else() {
    let draw = |secret: [u8; 32]| {
        let (mut rig, mut root, _second, _third) = scripted_with(Some(secret));
        run(&mut rig, &mut root, ">import random")
            .into_iter()
            .chain(run(
                &mut rig,
                &mut root,
                ">[random.random() for i in range(3)]",
            ))
            .collect::<Vec<_>>()
    };
    assert_eq!(draw([1; 32]), draw([1; 32]));
    assert_ne!(draw([1; 32]), draw([2; 32]));
}

#[test]
fn two_players_do_not_draw_the_same_numbers_from_one_secret_in_the_same_tick() {
    let (mut rig, mut root, mut second, _third) = scripted_with(Some([9; 32]));
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let line = ">import random
random.random()";
    // both lines are in the same tick, so only who runs them can make the draws differ
    root.send(&ClientMessage::Command {
        text: line.to_owned(),
    });
    second.send(&ClientMessage::Command {
        text: line.to_owned(),
    });
    rig.server.step();
    let (first, other) = (root.replies(), second.replies());
    assert_eq!((first.len(), other.len()), (1, 1), "{first:?} {other:?}");
    assert_ne!(first, other);
}

// === holes ===

#[test]
fn a_code_hole_in_a_command_gives_its_value_as_text() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(run(&mut rig, &mut root, "/word a{>40 + 2}b"), ["a42b"]);
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            "/word {>'x' * 3} {>get_calling_player().nickname}"
        ),
        ["xxx player"]
    );
}

#[test]
fn a_code_hole_is_refused_to_one_who_may_not_run_code_and_the_line_stops() {
    let (mut rig, _root, mut second, _third) = scripted();
    assert_eq!(
        run(&mut rig, &mut second, "/word before {>1} after"),
        [format!("hole 1 (at character 14): {NOT_FOR_YOU_TO_RUN}")]
    );
}

#[test]
fn a_code_hole_that_fails_stops_the_line_and_names_the_hole() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(&mut rig, &mut root, "/word x {>1 / 0} y"),
        ["hole 1 (at character 9): ZeroDivisionError: division by zero"]
    );
}

#[test]
fn what_a_code_hole_prints_is_shown_as_what_a_command_hole_replies_is() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(&mut rig, &mut root, "/word {>print('hello') or 7}"),
        ["hello", "7"]
    );
}
