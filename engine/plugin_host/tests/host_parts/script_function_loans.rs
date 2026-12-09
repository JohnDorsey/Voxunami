//! Loans and `variable.may` (`docs/specs/scripting-functions-review.md` F6, F7 and F10): the shared variables an owner lends
//! a function, which it may then read or write for whoever calls it; and a function's way to ask what its caller may do with
//! one. `root` (`player`) is root; `second` (`player_2`) may run code and nothing more; `third` (`player_3`) may not.

use super::script_commands::{calling, calling_in, calling_with, quietly, run_as_op, said};
use super::script_function_marks::{KeptPowers, command, one, share, short_key};
use super::*;

const ADD_POINT: &str = "def add_point(): return server.shared_variables.get_by_name('score').change(lambda points: points + 1)";
const PEEK: &str = "def peek(name): return server.shared_variables.get_by_name(name).get()";

/// `calling`, with root's variables `score` (0) and `secret`, and a third player who holds nothing of any of it.
fn with_variables() -> (Rig, Client, Client, Client) {
    let (mut rig, mut root, mut second) = calling();
    let third = rig.join();
    rig.server.step();
    for line in [
        ">score = server.shared_variables.create('score', 0)",
        ">secret = server.shared_variables.create('secret', 'hush')",
    ] {
        quietly(&mut rig, &mut root, line);
    }
    let _ = second.replies();
    (rig, root, second, third)
}

/// Root types each line; what the others are told is thrown away.
fn root_types(rig: &mut Rig, root: &mut Client, others: [&mut Client; 2], lines: &[&str]) {
    for line in lines {
        let _ = said(rig, root, line);
    }
    for other in others {
        let _ = other.replies();
    }
}

fn may_not(verb: &str, variable: &str, owner: u8) -> String {
    format!(
        "PermissionError: you may not {verb} {variable}: it is {}'s",
        short_key(owner)
    )
}

fn failed(function: &str, why: &str) -> String {
    format!("shared function {function} failed: {why}")
}

// === what a loan does ===

#[test]
fn a_loan_opens_to_whoever_calls_what_the_owner_lent_and_no_more() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(&mut rig, &mut root, &mut second, "add_point", ADD_POINT);
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &[
            "/shared_function grant everyone call add_point",
            "/shared_function grant everyone call peek",
        ],
    );
    let call = "/shared_function call add_point";
    assert_eq!(
        said(&mut rig, &mut third, call),
        [failed("add_point", &may_not("read", "score", 1))]
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut third,
            "/shared_function lend add_point read score"
        ),
        "add_point may now read score for whoever calls it"
    );
    assert_eq!(
        said(&mut rig, &mut third, call),
        [failed("add_point", &may_not("write", "score", 1))]
    );
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function lend add_point write score",
    );
    assert_eq!(said(&mut rig, &mut third, call), ["1"]);
    assert_eq!(said(&mut rig, &mut third, call), ["2"]);
    // what it was lent is the function's and not its callers'
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            ">server.shared_variables.get_by_name('score').get()"
        ),
        [may_not("read", "score", 1)]
    );
    assert_eq!(
        said(&mut rig, &mut second, ">server.shared_variables.get_all()"),
        ["[]"]
    );
    // a name the caller chooses opens nothing that was not lent
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function lend peek read score",
    );
    assert_eq!(
        said(&mut rig, &mut third, "/shared_function call peek score"),
        ["2"]
    );
    assert_eq!(
        said(&mut rig, &mut third, "/shared_function call peek secret"),
        [failed("peek", &may_not("read", "secret", 1))]
    );
}

#[test]
fn only_the_owner_lends_and_only_what_they_may_hand_on_when_it_is_called() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(&mut rig, &mut root, &mut second, "add_point", ADD_POINT);
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            "/shared_function lend add_point read score"
        ),
        [format!(
            "only its owner lends to add_point: it is {}'s",
            short_key(1)
        )]
    );
    share(&mut rig, &mut second, &mut root, "peek", PEEK);
    let lend = "/shared_function lend peek read score";
    let not_yours = "you may not lend read of score: that takes owning it, or share and read of it";
    assert_eq!(said(&mut rig, &mut second, lend), [not_yours]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 read score",
    );
    assert_eq!(said(&mut rig, &mut second, lend), [not_yours]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 share score",
    );
    assert_eq!(
        said(&mut rig, &mut second, lend),
        ["peek may now read score for whoever calls it"]
    );
    command(
        &mut rig,
        &mut second,
        &mut third,
        "/shared_function grant everyone call peek",
    );
    let call = "/shared_function call peek score";
    assert_eq!(said(&mut rig, &mut third, call), ["0"]);
    // the loan is cut to what the owner of the function holds when it is called
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable revoke player_2 share score",
    );
    assert_eq!(
        said(&mut rig, &mut third, call),
        [failed("peek", &may_not("read", "score", 1))]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 share score",
    );
    assert_eq!(said(&mut rig, &mut third, call), ["0"]);
}

#[test]
fn what_is_asked_of_a_loan_must_be_there() {
    let (mut rig, mut root, mut second, _third) = with_variables();
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function lend peek read nothing"
        ),
        "there is no shared variable nothing"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function lend nothing read score"
        ),
        "there is no shared function nothing"
    );
    // (only reading and writing are lent: sharing it would let a function change who may do what)
    let refused = one(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function lend peek share score",
    );
    assert!(refused.contains("read|write"), "{refused}");
}

#[test]
fn a_loan_is_taken_back_by_the_owner_or_root_a_verb_at_a_time_or_both() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 read score",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 write score",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 share score",
    );
    share(&mut rig, &mut second, &mut root, "peek", PEEK);
    for line in [
        "/shared_function lend peek read score",
        "/shared_function lend peek write score",
    ] {
        command(&mut rig, &mut second, &mut root, line);
    }
    assert_eq!(
        said(
            &mut rig,
            &mut third,
            "/shared_function take_back peek read score"
        ),
        [format!(
            "you may not take back from peek: it is {}'s",
            short_key(2)
        )]
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function take_back peek write score"
        ),
        "peek may no longer write score for whoever calls it"
    );
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            "/shared_function take_back peek * score"
        ),
        ["peek may no longer read score for whoever calls it"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            "/shared_function take_back peek * score"
        ),
        ["peek was lent nothing of that of score"]
    );
}

#[test]
fn a_loan_gives_no_deleting_and_is_not_handed_on_to_a_function_it_calls() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "wipe",
        "def wipe(): server.shared_variables.get_by_name('score').delete()",
    );
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    share(
        &mut rig,
        &mut root,
        &mut second,
        "through",
        "def through(): return server.shared_functions.get_by_name('peek')('score')",
    );
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &[
            "/shared_function grant everyone call wipe",
            "/shared_function grant everyone call peek",
            "/shared_function grant everyone call through",
            "/shared_function lend wipe write score",
            "/shared_function lend through read score",
        ],
    );
    assert_eq!(
        said(&mut rig, &mut third, "/shared_function call wipe"),
        [failed("wipe", &may_not("delete", "score", 1))]
    );
    let through = said(&mut rig, &mut third, "/shared_function call through");
    assert!(
        through[0].ends_with(&may_not("read", "score", 1)),
        "{through:?}"
    );
    // and its own loan is what the one called goes by
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function lend peek read score",
    );
    assert_eq!(
        said(&mut rig, &mut third, "/shared_function call through"),
        ["0"]
    );
}

#[test]
fn a_variable_made_anew_under_the_name_is_not_lent() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &[
            "/shared_function grant everyone call peek",
            "/shared_function lend peek read score",
        ],
    );
    quietly(&mut rig, &mut root, ">score.delete()");
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 'new')",
    );
    assert_eq!(
        said(&mut rig, &mut third, "/shared_function call peek score"),
        [failed("peek", &may_not("read", "score", 1))]
    );
    let rules = command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function rules peek",
    );
    assert!(rules.iter().all(|line| !line.contains("lent")), "{rules:?}");
}

#[test]
fn anothers_edit_takes_the_loans_away_and_the_owners_keeps_them() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &[
            "/shared_function grant everyone call peek",
            "/shared_function grant player_2 write peek",
            "/shared_function lend peek read score",
            "/shared_function lend peek read secret",
        ],
    );
    quietly(
        &mut rig,
        &mut root,
        ">def peek(name): return [server.shared_variables.get_by_name(name).get()]",
    );
    quietly(&mut rig, &mut root, ">peek_it.update_shared_copy()");
    let call = "/shared_function call peek score";
    assert_eq!(said(&mut rig, &mut third, call), ["[0]"]);
    // (else to write a function would be to read all it is lent)
    quietly(
        &mut rig,
        &mut second,
        ">def peek(name): return server.shared_variables.get_by_name('secret').get()",
    );
    quietly(
        &mut rig,
        &mut second,
        ">server.shared_functions.get_by_name('peek').update_shared_copy()",
    );
    assert_eq!(
        said(&mut rig, &mut third, call),
        [failed("peek", &may_not("read", "secret", 1))]
    );
}

#[test]
fn a_function_that_was_lent_something_turns_no_text_into_code() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "work_out",
        "def work_out(text): return eval(text)",
    );
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &["/shared_function grant everyone call work_out"],
    );
    assert_eq!(
        said(&mut rig, &mut third, "/shared_function call work_out 6*7"),
        ["42"]
    );
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function lend work_out read score",
    );
    let refused = said(&mut rig, &mut third, "/shared_function call work_out 6*7");
    assert!(
        refused[0].contains("compiling code while it runs is turned off"),
        "{refused:?}"
    );
}

#[test]
fn a_mark_and_loans_go_each_on_their_own() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "both",
        "def both(): return (commands.warp().ok, server.shared_variables.get_by_name('score').get())",
    );
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &[
            "/shared_function grant everyone call both",
            "/shared_function grant everyone call_as_owner both",
            "/shared_function mark both warp",
            "/shared_function lend both read score",
        ],
    );
    let call = "/shared_function call both";
    assert_eq!(said(&mut rig, &mut third, call), ["warped", "(True, 0)"]);
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function unmark both",
    );
    assert_eq!(said(&mut rig, &mut third, call), ["(False, 0)"]);
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function mark both warp",
    );
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_function take_back both read score",
    );
    assert_eq!(
        said(&mut rig, &mut third, call),
        [
            "warped".to_owned(),
            failed("both", &may_not("read", "score", 1))
        ]
    );
}

// === what says it, and what is written down ===

#[test]
fn the_rules_of_a_function_and_of_a_variable_say_what_is_lent() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    for line in [
        "/shared_function lend peek write secret",
        "/shared_function lend peek read score",
        "/shared_function lend peek write score",
    ] {
        command(&mut rig, &mut root, &mut third, line);
    }
    assert_eq!(
        command(
            &mut rig,
            &mut root,
            &mut third,
            "/shared_function rules peek"
        ),
        [
            format!("peek is player ({})'s", short_key(1)).as_str(),
            "peek is lent: read score, write score, write secret"
        ]
    );
    assert_eq!(
        command(
            &mut rig,
            &mut root,
            &mut third,
            "/shared_variable rules score"
        ),
        [
            format!("score is player ({})'s", short_key(1)).as_str(),
            "shared function peek may read and write it for whoever calls it"
        ]
    );
    // a loan its owner may not hand on any more is written still, and said to give nothing
    for verb in ["read", "share"] {
        command(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/shared_variable grant player_2 {verb} score"),
        );
    }
    share(
        &mut rig,
        &mut second,
        &mut root,
        "theirs",
        "def theirs(): return 1",
    );
    command(
        &mut rig,
        &mut second,
        &mut root,
        "/shared_function lend theirs read score",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable revoke player_2 share score",
    );
    let rules = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable rules score",
    );
    assert!(
        rules.contains(
            &"shared function theirs was lent read of it, which gives nothing: its owner may not hand that on now"
                .to_owned()
        ),
        "{rules:?}"
    );
}

#[test]
fn loans_are_kept_by_the_server_and_a_world_carries_none() {
    let kept = KeptPowers::default();
    let (mut rig, mut root, mut second) = calling_with(kept.rules_with(""));
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 5)",
    );
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    for line in [
        "/shared_function grant everyone call peek",
        "/shared_function lend peek read score",
    ] {
        command(&mut rig, &mut root, &mut second, line);
    }
    let text = kept.last();
    drop((root, second));
    let restart = |rig: Rig, text: &str| {
        let kept = KeptPowers::default();
        let mut rig = calling_in(rig.server.into_world(), kept.rules_with(text));
        let root = rig.join();
        let mut second = rig.join();
        rig.server.step();
        let _ = second.replies();
        (rig, root, second, kept)
    };
    let call = "/shared_function call peek score";
    let (mut rig, _root, mut second, noted) = restart(rig, &text);
    assert_eq!(said(&mut rig, &mut second, call), ["5"]);
    assert_eq!(lines(&noted.texts), Vec::<String>::new(), "nothing changed");
    let (mut rig, _root, mut second, _) = restart(rig, "");
    assert_eq!(
        said(&mut rig, &mut second, call),
        [failed("peek", &may_not("read", "score", 1))]
    );
    // a loan of a variable the world does not have is dropped when the server starts, and said
    assert!(text.contains("read:score:1"), "{text}");
    let stale = text.replace("read:score:1", "read:score:9");
    let (mut rig, _root, mut second, noted) = restart(rig, &stale);
    assert_eq!(
        said(&mut rig, &mut second, call),
        [failed("peek", &may_not("read", "score", 1))]
    );
    assert_eq!(
        lines(&noted.notes),
        ["the loan of score to shared function peek is gone: the world has no such variable"]
    );
    assert!(!noted.last().contains("score"), "{}", noted.last());
}

#[test]
fn deleting_a_variable_takes_its_loans_out_of_what_is_written() {
    let kept = KeptPowers::default();
    let (mut rig, mut root, mut second) = calling_with(kept.rules_with(""));
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 5)",
    );
    share(&mut rig, &mut root, &mut second, "peek", PEEK);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function lend peek read score",
    );
    quietly(&mut rig, &mut root, ">score.delete()");
    assert!(!kept.last().contains("score"), "{}", kept.last());
}

// === variable.may ===

#[test]
fn may_says_whether_a_players_own_grants_let_them() {
    let (mut rig, mut root, mut second, _third) = with_variables();
    quietly(
        &mut rig,
        &mut second,
        ">score = server.shared_variables.get_by_name('score')",
    );
    let ask = ">[score.may(get_calling_player(), verb) for verb in ('read', 'write', 'share')]";
    assert_eq!(said(&mut rig, &mut second, ask), ["[False, False, False]"]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 write score",
    );
    assert_eq!(said(&mut rig, &mut second, ask), ["[False, True, False]"]);
    // the owner, root and the console may all of it
    assert_eq!(said(&mut rig, &mut root, ask), ["[True, True, True]"]);
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            ">(score.may(score.owner, 'write'), score.may(CONSOLE_PLAYER, 'share'))"
        ),
        ["(True, True)"]
    );
    // a block with no owner holds what is granted to everyone or to the ops
    let block = ">score.may(OWNERLESS_BLOCK_PLAYER, 'read')";
    assert_eq!(said(&mut rig, &mut second, block), ["False"]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant op read score",
    );
    assert_eq!(said(&mut rig, &mut second, block), ["True"]);
    // and a player's groups count
    run_as_op(&mut rig, &mut root, &mut second);
    assert_eq!(said(&mut rig, &mut second, ask), ["[True, True, False]"]);
}

#[test]
fn may_is_about_the_player_asked_of_and_not_the_one_asking() {
    let (mut rig, mut root, mut second, _third) = with_variables();
    let of_them = ">score.may(server.players.get_by_nickname('player_2'), 'write')";
    assert_eq!(said(&mut rig, &mut root, of_them), ["False"]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 write score",
    );
    assert_eq!(said(&mut rig, &mut root, of_them), ["True"]);
}

#[test]
fn may_asks_of_another_only_for_one_who_may_look_at_the_variable() {
    let (mut rig, mut root, mut second, _third) = with_variables();
    quietly(
        &mut rig,
        &mut second,
        ">score = server.shared_variables.get_by_name('score')",
    );
    let other = ">score.may(score.owner, 'read')";
    assert_eq!(
        said(&mut rig, &mut second, other),
        [may_not("look at", "score", 1)]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 read score",
    );
    assert_eq!(said(&mut rig, &mut second, other), ["True"]);
}

#[test]
fn may_takes_a_player_and_a_verb_of_a_variable_that_is_there() {
    let (mut rig, mut root, _second, _third) = with_variables();
    assert_eq!(
        said(&mut rig, &mut root, ">score.may(CONSOLE_PLAYER, 'call')"),
        ["ValueError: a shared variable has no verb call: it has read, write, share"]
    );
    for call in [
        "score.may('player', 'read')",
        "score.may(CONSOLE_PLAYER, 1)",
        "score.may(server, 'read')",
    ] {
        let lines = said(&mut rig, &mut root, &format!(">{call}"));
        assert!(lines[0].starts_with("TypeError"), "{call}: {lines:?}");
    }
    quietly(&mut rig, &mut root, ">score.delete()");
    assert_eq!(
        said(&mut rig, &mut root, ">score.may(CONSOLE_PLAYER, 'read')"),
        ["LookupError: that shared variable score is not there any more"]
    );
}

#[test]
fn a_function_asks_may_of_its_caller_and_what_it_was_lent_is_no_part_of_the_answer() {
    let (mut rig, mut root, mut second, mut third) = with_variables();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "set_it",
        "def set_it(number):\n    score = server.shared_variables.get_by_name('score')\n    assert score.may(get_calling_player(), 'write'), 'you may not'\n    score.set(int(number))\n    return score.get()",
    );
    root_types(
        &mut rig,
        &mut root,
        [&mut second, &mut third],
        &[
            "/shared_function grant everyone call set_it",
            "/shared_function lend set_it read score",
            "/shared_function lend set_it write score",
        ],
    );
    let call = "/shared_function call set_it 7";
    assert_eq!(
        said(&mut rig, &mut third, call),
        [failed("set_it", "AssertionError: you may not")]
    );
    command(
        &mut rig,
        &mut root,
        &mut third,
        "/shared_variable grant player_3 write score",
    );
    assert_eq!(said(&mut rig, &mut third, call), ["7"]);
}
