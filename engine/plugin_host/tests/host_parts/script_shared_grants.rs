//! `/shared_variable`: who may read, write and share a shared variable (`docs/specs/scripting-sharing-review.md` V5
//! to V8).
//!
//! `root` (`player`) is root; `second` (`player_2`) has been allowed to run code and nothing more. Every variable here
//! is made by root unless said.

use super::script_data::{one, reading, run};
use super::*;

fn short_key(number: u8) -> String {
    key_of(number).to_string()[..8].to_owned()
}

fn quietly(rig: &mut Rig, client: &mut Client, line: &str) {
    assert_eq!(run(rig, client, line), Vec::<String>::new(), "{line}");
}

/// `reading`, with root's variable `score` holding 1, and `second` holding it as `score`.
fn with_score() -> (Rig, Client, Client) {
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
    (rig, root, second)
}

/// What the command says to the one who typed it; the other's replies are thrown away.
fn command(rig: &mut Rig, client: &mut Client, other: &mut Client, line: &str) -> String {
    let said = one(rig, client, line);
    let _ = other.replies();
    said
}

fn refused_read(rest: &str) -> String {
    format!(
        "PermissionError: you may not read score: it is {}'s{rest}",
        short_key(1)
    )
}

#[test]
fn a_granted_verb_works_and_no_other() {
    let (mut rig, mut root, mut second) = with_score();
    let said = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 read score",
    );
    assert_eq!(
        said,
        format!("player_2 ({}) may now read score", short_key(2))
    );
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), "1");
    assert!(
        one(&mut rig, &mut second, ">score.set(2)")
            .starts_with("PermissionError: you may not write")
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant everyone write score",
    );
    assert_eq!(
        one(&mut rig, &mut second, ">score.change(lambda v: v + 1)"),
        "2"
    );
}

#[test]
fn a_group_is_covered_as_it_stands_when_one_asks() {
    let (mut rig, mut root, mut second) = with_score();
    command(&mut rig, &mut root, &mut second, "/perm group create red");
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant red read score",
    );
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), refused_read(""));
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm group add red player_2",
    );
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), "1");
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm group remove red player_2",
    );
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), refused_read(""));
}

#[test]
fn a_grant_for_a_time_ends() {
    let (mut rig, mut root, mut second) = with_score();
    let said = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 read score for 2s",
    );
    assert_eq!(
        said,
        format!("player_2 ({}) may now read score for 2s", short_key(2))
    );
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), "1");
    for _ in 0..200 {
        rig.server.step();
    }
    let _ = (root.replies(), second.replies());
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), refused_read(""));
}

#[test]
fn what_is_taken_back_says_who_took_it() {
    let (mut rig, mut root, mut second) = with_score();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 read score",
    );
    let said = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable revoke player_2 * score",
    );
    assert_eq!(
        said,
        format!("player_2 ({}) may no longer read score", short_key(2))
    );
    let refusal = one(&mut rig, &mut second, ">score.get()");
    assert!(
        refusal.starts_with(&refused_read(&format!(
            "; player ({}) took that away (tick ",
            short_key(1)
        ))),
        "{refusal}"
    );
    // taking back what is not held changes nothing and is not a failure
    let said = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable revoke player_2 write score",
    );
    assert_eq!(
        said,
        format!("player_2 ({}) held no grant of that on score", short_key(2))
    );
}

#[test]
fn one_hands_on_only_with_share_and_what_one_holds() {
    let (mut rig, mut root, mut second) = with_score();
    let said = command(
        &mut rig,
        &mut second,
        &mut root,
        "/shared_variable grant everyone read score",
    );
    assert_eq!(
        said,
        "you may not grant or take back read of score: that takes share and read of it, for at least as long"
    );
    for verb in ["share", "read"] {
        command(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/shared_variable grant player_2 {verb} score"),
        );
    }
    assert_eq!(
        command(
            &mut rig,
            &mut second,
            &mut root,
            "/shared_variable grant everyone read score",
        ),
        "everyone may now read score"
    );
}

#[test]
fn list_rules_and_why_say_what_there_is() {
    let (mut rig, mut root, mut second) = with_score();
    assert_eq!(
        command(&mut rig, &mut second, &mut root, "/shared_variable list"),
        "you own no shared variable and may use none"
    );
    for verb in ["rules score", "why player_2 score"] {
        assert_eq!(
            command(
                &mut rig,
                &mut second,
                &mut root,
                &format!("/shared_variable {verb}"),
            ),
            format!("you may not look at score: it is {}'s", short_key(1)),
            "{verb}"
        );
    }
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant everyone read score",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_variable grant player_2 write score for 1h",
    );
    assert_eq!(
        command(&mut rig, &mut root, &mut second, "/shared_variable list"),
        "score: yours"
    );
    assert_eq!(
        command(&mut rig, &mut second, &mut root, "/shared_variable list"),
        format!("score: {}'s; you may read, write", short_key(1))
    );
    let rules = run(&mut rig, &mut second, "/shared_variable rules score");
    assert_eq!(
        rules,
        [
            format!("score is player ({})'s", short_key(1)),
            "everyone may read".to_owned(),
            format!("player_2 ({}) may write (for another 1h)", short_key(2)),
        ]
    );
    let why = run(&mut rig, &mut root, "/shared_variable why player_2 score");
    assert_eq!(
        why,
        [
            format!("player_2 ({}) and score:", short_key(2)),
            "read: yes, everyone may".to_owned(),
            format!(
                "write: yes, player_2 ({}) may (for another 1h)",
                short_key(2)
            ),
            "share: no, nothing grants it".to_owned(),
        ]
    );
    let why = run(&mut rig, &mut root, "/shared_variable why player score");
    assert_eq!(
        why,
        [
            format!("player ({}) and score:", short_key(1)),
            "read: yes, it is theirs".to_owned(),
            "write: yes, it is theirs".to_owned(),
            "share: yes, it is theirs".to_owned(),
        ]
    );
}

#[test]
fn the_commands_are_called_from_code_and_from_the_console() {
    let (mut rig, mut root, mut second) = with_score();
    let said = run(
        &mut rig,
        &mut root,
        ">commands.shared_variable.grant('player_2', 'read', 'score').ok",
    );
    assert_eq!(
        said,
        [
            format!("player_2 ({}) may now read score", short_key(2)),
            "True".to_owned()
        ]
    );
    let _ = second.replies();
    assert_eq!(one(&mut rig, &mut second, ">score.get()"), "1");
    assert_eq!(
        rig.server
            .run_console_command("/shared_variable revoke player_2 read score"),
        [format!(
            "player_2 ({}) may no longer read score",
            short_key(2)
        )]
    );
    assert!(one(&mut rig, &mut second, ">score.get()").contains("console took that away"));
}

#[test]
fn words_that_name_nothing_are_refused() {
    let (mut rig, mut root, mut second) = with_score();
    for (line, start) in [
        (
            "/shared_variable grant everyone read nothing",
            "there is no shared variable nothing",
        ),
        (
            "/shared_variable grant nobody_here read score",
            "there is no group or player nobody_here",
        ),
        ("/shared_variable grant everyone call score", "usage: "),
        ("/shared_variable revoke everyone call score", "usage: "),
        (
            "/shared_variable grant everyone read score for ever",
            "a time is a whole number",
        ),
        ("/shared_variable grant everyone read score now", "usage: "),
        (
            "/shared_variable grant player read score",
            "the owner holds everything of it already",
        ),
    ] {
        let said = command(&mut rig, &mut root, &mut second, line);
        assert!(said.starts_with(start), "{line}: {said}");
    }
}
