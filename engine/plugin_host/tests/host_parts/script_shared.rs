//! Shared variables as code uses them: `server.shared_variables` and what it gives
//! (`docs/specs/scripting-sharing-review.md`).
//!
//! `root` is the first player and root; `second` has been allowed to run code and nothing more.

use super::script_data::{one, reading, refused, run};
use super::*;

const CREATE: &str = "engine:script.create_shared_variables";

fn short_key(number: u8) -> String {
    key_of(number).to_string()[..8].to_owned()
}

fn quietly(rig: &mut Rig, client: &mut Client, line: &str) {
    assert_eq!(run(rig, client, line), Vec::<String>::new(), "{line}");
}

#[test]
fn one_creates_a_shared_variable_and_reads_writes_and_changes_it() {
    let (mut rig, mut root, _second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('red_score', 0)",
    );
    quietly(&mut rig, &mut root, ">score.set(score.get() + 1)");
    assert_eq!(one(&mut rig, &mut root, ">score.get()"), "1");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">score.change(lambda points: points + 10)"
        ),
        "11"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_variables.get_by_name('red_score').get()"
        ),
        "11"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">score"),
        "SharedVariable('red_score')"
    );
    assert_eq!(one(&mut rig, &mut root, ">score.name"), "'red_score'");
    assert_eq!(
        one(&mut rig, &mut root, ">score.owner == get_calling_player()"),
        "True"
    );
    // (a player, not a key: what a player has can be read of it)
    assert_eq!(
        one(&mut rig, &mut root, ">score.owner.nickname"),
        one(&mut rig, &mut root, ">get_calling_player().nickname")
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">score.owner.key == get_calling_player().key"
        ),
        "True"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">hasattr(score, 'owner_key')"),
        "False"
    );
}

#[test]
fn get_gives_a_copy_and_any_plain_data_goes_in_and_comes_out() {
    let (mut rig, mut root, _second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">kept = server.shared_variables.create('kept', {'names': ['a'], ('p', 1): {2, 3}, 'b': b'xy', 'n': 2 ** 80})",
    );
    quietly(&mut rig, &mut root, ">kept.get()['names'].append('lost')");
    assert_eq!(one(&mut rig, &mut root, ">kept.get()['names']"), "['a']");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">kept.change(lambda old: {**old, 'names': old['names'] + ['b']})['names']"
        ),
        "['a', 'b']"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">v = kept.get()\nv[('p', 1)], v['b'], v['n'] == 2 ** 80"
        ),
        "({2, 3}, b'xy', True)"
    );
}

#[test]
fn no_function_and_no_object_that_is_no_thing_goes_in() {
    let (mut rig, mut root, _second) = reading();
    for (line, said) in [
        (
            ">server.shared_variables.create('how', lambda: 1)",
            "TypeError: a function, a module or a value that holds itself cannot be given to the game",
        ),
        (
            ">server.shared_variables.create('whole', server)",
            "TypeError: a value of type 'Server' cannot be given to the game",
        ),
        (
            ">server.shared_variables.create('them', server.players)",
            "TypeError: a value of type 'Players' cannot be given to the game",
        ),
    ] {
        assert_eq!(one(&mut rig, &mut root, line), said, "{line}");
    }
    assert_eq!(
        one(&mut rig, &mut root, ">server.shared_variables.get_all()"),
        "[]"
    );
}

#[test]
fn a_reference_to_a_player_goes_in_and_comes_out_a_handle_that_asks_the_game() {
    let (mut rig, mut root, _second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">friend = server.shared_variables.create('friend', server.players.get_by_nickname('player_2'))",
    );
    assert_eq!(
        one(&mut rig, &mut root, ">friend.get().nickname"),
        "'player_2'"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">friend.get() == server.players.get_by_nickname('player_2')"
        ),
        "True"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">friend.get() == get_calling_player()"),
        "False"
    );
    // what is held may hold them too, and is a copy
    quietly(
        &mut rig,
        &mut root,
        ">group = server.shared_variables.create('group', {'all': server.players.get_all(), 'me': get_calling_player()})",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">[p.nickname for p in group.get()['all']]"
        ),
        "['player', 'player_2']"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">group.get()['me'].nickname"),
        "'player'"
    );
}

#[test]
fn a_reference_is_read_by_whoever_reads_it_not_by_whoever_wrote_it() {
    let (mut rig, mut root, mut second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">v = server.shared_variables.create('who', get_calling_player())",
    );
    run(
        &mut rig,
        &mut root,
        "/shared_variable grant player_2 read who",
    );
    // the player who reads it is player_2, and what it names is `player`, whose `mood` is not for player_2 to read
    quietly(
        &mut rig,
        &mut second,
        ">v = server.shared_variables.get_by_name('who')",
    );
    assert_eq!(one(&mut rig, &mut second, ">v.get().nickname"), "'player'");
    assert_eq!(
        one(&mut rig, &mut second, ">v.get().mood"),
        refused("the mood of another player")
    );
}

#[test]
fn a_reference_to_one_who_has_left_says_so_and_still_says_who_it_was() {
    let (mut rig, mut root, mut second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">v = server.shared_variables.create('gone', server.players.get_by_nickname('player_2'))",
    );
    second.send(&ClientMessage::Goodbye);
    rig.server.step();
    assert_eq!(
        one(&mut rig, &mut root, ">v.get().nickname"),
        "LookupError: that player is not here"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">v.get().key"),
        format!("'{}'", key_of(2))
    );
}

#[test]
fn another_finds_it_by_name_and_may_do_nothing_with_it() {
    let (mut rig, mut root, mut second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 1)",
    );
    quietly(
        &mut rig,
        &mut second,
        ">score = server.shared_variables.get_by_name('score')",
    );
    let owner = short_key(1);
    for (line, doing) in [
        (">score.get()", "read"),
        (">score.set(2)", "write"),
        (">score.delete()", "delete"),
    ] {
        assert_eq!(
            one(&mut rig, &mut second, line),
            format!("PermissionError: you may not {doing} score: it is {owner}'s")
        );
    }
    assert_eq!(
        one(&mut rig, &mut second, ">server.shared_variables.get_all()"),
        "[]"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">server.shared_variables.get_all()"),
        "[SharedVariable('score')]"
    );
    assert_eq!(one(&mut rig, &mut root, ">score.get()"), "1");
}

#[test]
fn root_and_the_console_may_use_what_others_made() {
    let (mut rig, mut root, mut second) = reading();
    quietly(
        &mut rig,
        &mut second,
        ">x = server.shared_variables.create('theirs', 'x')",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_variables.get_by_name('theirs').get()"
        ),
        "'x'"
    );
    assert_eq!(
        rig.server.run_console_command(
            ">server.shared_variables.get_by_name('theirs').change(lambda v: v * 2)"
        ),
        ["'xx'"]
    );
    assert_eq!(
        rig.server.run_console_command(
            ">server.shared_variables.create('mine', 1).owner == CONSOLE_PLAYER"
        ),
        ["True"]
    );
    assert_eq!(
        rig.server
            .run_console_command(">server.shared_variables.get_by_name('mine').owner.key is None"),
        ["True"]
    );
}

#[test]
fn what_cannot_be_found_made_or_named_says_so() {
    let (mut rig, mut root, _second) = reading();
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_variables.get_by_name('none')"
        ),
        "LookupError: there is no shared variable none"
    );
    quietly(
        &mut rig,
        &mut root,
        ">first = server.shared_variables.create('once', 1)",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_variables.create('once', 2)"
        ),
        "ValueError: there is already a shared variable once"
    );
    let said = one(
        &mut rig,
        &mut root,
        ">server.shared_variables.create('No', 2)",
    );
    assert!(said.starts_with("ValueError: 'No' cannot name"), "{said}");
    quietly(&mut rig, &mut root, ">first.delete()");
    quietly(
        &mut rig,
        &mut root,
        ">second = server.shared_variables.create('once', 3)",
    );
    assert_eq!(
        one(&mut rig, &mut root, ">first.get()"),
        "LookupError: that shared variable once is not there any more"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_variables.create('big', 'x' * 70_000)"
        ),
        "ValueError: that is too large for big: a shared variable holds at most 64 KiB"
    );
}

#[test]
fn binding_the_preludes_names_anew_takes_nothing_of_the_servers_away() {
    let (mut rig, mut root, _second) = reading();
    quietly(&mut rig, &mut root, ">_shared_variables = 5");
    quietly(&mut rig, &mut root, ">SharedVariable = None");
    quietly(
        &mut rig,
        &mut root,
        ">x = server.shared_variables.create('x', 1)",
    );
    assert_eq!(one(&mut rig, &mut root, ">x.get()"), "1");
}

#[test]
fn a_shared_variable_is_not_its_value() {
    let (mut rig, mut root, _second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">zero = server.shared_variables.create('zero', 0)",
    );
    for line in [
        ">bool(zero)",
        ">not zero",
        ">str(zero)",
        ">print(zero)",
        ">zero == 0",
        ">zero != 0",
        ">zero + 1",
    ] {
        let said = one(&mut rig, &mut root, line);
        assert!(said.starts_with("TypeError"), "{line}: {said}");
    }
    assert_eq!(
        one(&mut rig, &mut root, ">zero == None, [zero]"),
        "(False, [SharedVariable('zero')])"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">zero == server.shared_variables.get_by_name('zero'), len({zero, server.shared_variables.get_by_name('zero')})"
        ),
        "(True, 1)"
    );
    // a hole of a line wants a value, and says how to give one
    let said = run(&mut rig, &mut root, "/help {>zero}");
    assert!(
        said.iter().any(|line| line.contains("get() reads it")),
        "{said:?}"
    );
}

#[test]
fn who_may_create_is_a_permission_that_can_be_taken_away() {
    let (mut rig, mut root, mut second) = reading();
    quietly(
        &mut rig,
        &mut second,
        ">x = server.shared_variables.create('before', 1)",
    );
    run(
        &mut rig,
        &mut root,
        &format!("/perm deny everyone {CREATE}"),
    );
    let _ = second.replies();
    let said = one(
        &mut rig,
        &mut second,
        ">server.shared_variables.create('after', 1)",
    );
    assert!(
        said.starts_with("PermissionError: you may not create shared variables:")
            && said.contains(CREATE),
        "{said}"
    );
    // what they have stays theirs to use
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">server.shared_variables.get_by_name('before').get()"
        ),
        "1"
    );
    let why = run(&mut rig, &mut root, "/perm why player_2");
    assert!(
        why.iter()
            .any(|line| line.contains("create_shared_variables")),
        "{why:?}"
    );
}

#[test]
fn help_says_what_there_is() {
    let (mut rig, mut root, _second) = reading();
    let server = run(&mut rig, &mut root, ">help(server)");
    assert!(
        server
            .iter()
            .any(|line| line.contains("help(server.shared_variables)")),
        "{server:?}"
    );
    let collection = run(&mut rig, &mut root, ">help(server.shared_variables)");
    for way in ["get_all()", "get_by_name(name)", "create(name, value)"] {
        assert!(
            collection.iter().any(|line| line.contains(way)),
            "{way}: {collection:?}"
        );
    }
    quietly(
        &mut rig,
        &mut root,
        ">v = server.shared_variables.create('v', 1)",
    );
    let variable = run(&mut rig, &mut root, ">help(v)");
    for way in [
        "get()",
        "set(value)",
        "change(function)",
        "delete()",
        "owner",
    ] {
        assert!(
            variable.iter().any(|line| line.contains(way)),
            "{way}: {variable:?}"
        );
    }
}

/// Reading a shared variable copies it, which the step budget does not see: a run has a bound of its own on what it
/// copies between itself and the server (a line that read a large one 1,000 times held the server for 0.4 s).
#[test]
fn a_run_cannot_go_on_copying_large_shared_variables() {
    let (mut rig, mut root, _second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">large = server.shared_variables.create('large', [0] * 4000)",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">for i in range(60):
    large.get()
'read'"
        ),
        "'read'"
    );
    quietly(&mut rig, &mut root, ">reads = 0");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">while reads < 1000:
    large.get()
    reads += 1"
        ),
        "line 2: the code copied more than 4194304 bytes between itself and the server in one run and was stopped"
    );
    // (64,016 bytes a read: sixty-five fit)
    assert_eq!(one(&mut rig, &mut root, ">reads"), "65");
    // a write is copied on the way in, and the one that does not fit is not made
    quietly(
        &mut rig,
        &mut root,
        ">writes = 0
full = [1] * 4000",
    );
    let said = one(
        &mut rig,
        &mut root,
        ">while writes < 1000:
    large.set(full + [writes])
    writes += 1",
    );
    assert!(
        said.starts_with("line 2: the code copied more than"),
        "{said}"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">large.get()[-1] == writes - 1"),
        "True"
    );
}

/// Small values, which is what scripts mostly share, are nowhere near the bound: a run runs out of questions first.
#[test]
fn small_shared_variables_are_read_and_written_as_often_as_a_run_may_ask() {
    let (mut rig, mut root, _second) = reading();
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 0)",
    );
    quietly(
        &mut rig,
        &mut root,
        ">for i in range(999):
    score.set(score.get() + 1)",
    );
    assert_eq!(one(&mut rig, &mut root, ">score.get()"), "999");
}
