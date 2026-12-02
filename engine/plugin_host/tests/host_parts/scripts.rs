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
fn a_session_ends_when_its_player_leaves() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(run(&mut rig, &mut root, ">kept = 1"), Vec::<String>::new());
    root.send(&ClientMessage::Goodbye);
    rig.server.step();
    // the same identity connects again: the first ordinal is root's
    rig.joined = 0;
    let mut root_again = rig.join();
    rig.server.step();
    let _ = root_again.replies();
    let said = run(&mut rig, &mut root_again, ">kept");
    assert!(said[0].starts_with("NameError"), "{said:?}");
}

// === what a script sees ===

#[test]
fn a_player_sees_themselves_by_me() {
    let (mut rig, mut root, mut second, _third) = scripted();
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    assert_eq!(run(&mut rig, &mut second, ">me.nickname"), ["'player_2'"]);
    assert_eq!(
        run(&mut rig, &mut second, ">me.key"),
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
            ">server.players.by_nickname('PLAYER_3').key"
        ),
        [format!("'{}'", key_of(3))]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            &format!(">server.players.by_key('{}').nickname", key_of(2))
        ),
        ["'player_2'"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">[p.nickname for p in server.players.all()]"
        ),
        ["['player', 'player_2', 'player_3']"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">len(server.players.all())"),
        ["3"]
    );
}

#[test]
fn a_nickname_nobody_has_is_an_error_that_says_so() {
    let (mut rig, mut root, _second, _third) = scripted();
    assert_eq!(
        run(&mut rig, &mut root, ">server.players.by_nickname('zed')"),
        ["LookupError: no player is called 'zed'"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">server.players.by_key('nonsense')"),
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
            ">server.players.by_nickname('player_2') == server.players.by_nickname('player_2')"
        ),
        ["True"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.players.by_nickname('player_2') == server.players.by_nickname('player_3')"
        ),
        ["False"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">me in server.players.all()"),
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
            ">other = server.players.by_nickname('player_2')"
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
    let said = run(&mut rig, &mut root, ">me.nickname = 'admin'");
    assert!(said[0].contains("read-only"), "{said:?}");
    assert_eq!(run(&mut rig, &mut root, ">me.nickname"), ["'player'"]);
}

#[test]
fn the_console_runs_code_but_is_no_player() {
    let (mut rig, _root, _second, _third) = scripted();
    assert_eq!(rig.server.run_console_command(">1 + 1"), ["2"]);
    assert_eq!(
        rig.server.run_console_command(">me"),
        ["RuntimeError: the console is not a player, so it has no `me`"]
    );
    assert_eq!(
        rig.server.run_console_command(">len(server.players.all())"),
        ["3"]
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
        run(&mut rig, &mut root, "/word {>'x' * 3} {>me.nickname}"),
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
