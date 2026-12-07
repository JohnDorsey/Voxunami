//! `/shared_function`: who may call, change and share a shared function, and calling one by a typed line
//! (`docs/specs/scripting-functions-review.md` F3 to F5). `root` (`player`) is root; `second` (`player_2`) may run code and is
//! no op. Every function here is root's unless said.

use super::script_commands::{calling, quietly, run_as_op, said};
use super::*;

fn short_key(number: u8) -> String {
    key_of(number).to_string()[..8].to_owned()
}

fn one(rig: &mut Rig, client: &mut Client, line: &str) -> String {
    let lines = said(rig, client, line);
    assert_eq!(lines.len(), 1, "{line}: {lines:?}");
    lines.into_iter().next().unwrap()
}

/// What a command says to the one who typed it; what the other is told is thrown away.
fn command(rig: &mut Rig, client: &mut Client, other: &mut Client, line: &str) -> Vec<String> {
    let lines = said(rig, client, line);
    let _ = other.replies();
    lines
}

/// Root has shared `double` (twice its argument as a number) and `warp_there` (what `/warp` says to whoever calls).
fn with_functions() -> (Rig, Client, Client) {
    let (mut rig, mut root, mut second) = calling();
    quietly(&mut rig, &mut root, ">def double(n): return int(n) * 2");
    quietly(
        &mut rig,
        &mut root,
        ">def warp_there():\n    r = commands.warp()\n    return (r.ok, r.message)",
    );
    for name in ["double", "warp_there"] {
        quietly(
            &mut rig,
            &mut root,
            &format!(">{name}_it = server.shared_functions.create('{name}')"),
        );
    }
    let _ = second.replies();
    (rig, root, second)
}

#[test]
fn one_who_holds_call_calls_with_their_own_power_and_the_owners_is_not_theirs() {
    let (mut rig, mut root, mut second) = with_functions();
    let refused = format!("you may not call warp_there: it is {}'s", short_key(1));
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        std::slice::from_ref(&refused)
    );
    assert_eq!(
        command(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function grant player_2 call warp_there"
        ),
        [format!(
            "player_2 ({}) may now call warp_there",
            short_key(2)
        )]
    );
    // root may use /warp, and player_2 may not: what the function gets of `/warp` is what the caller does
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["(False, 'you may not use /warp: it is for ops')"]
    );
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call warp_there"),
        ["warped", "(True, 'warped')"]
    );
    // the same from code
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            ">server.shared_functions.get_by_name('warp_there')()"
        ),
        ["(False, 'you may not use /warp: it is for ops')"]
    );
    // and once they are an op the function does it for them
    run_as_op(&mut rig, &mut root, &mut second);
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["warped", "(True, 'warped')"]
    );
    // taking it back
    assert_eq!(
        command(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function revoke player_2 call warp_there"
        ),
        [format!(
            "player_2 ({}) may no longer call warp_there",
            short_key(2)
        )]
    );
    let again = said(&mut rig, &mut second, "/shared_function call warp_there");
    assert_eq!(again.len(), 1, "{again:?}");
    assert!(again[0].starts_with(&refused), "{again:?}");
    assert!(again[0].contains("took that away"), "{again:?}");
}

#[test]
fn a_function_called_by_a_line_is_given_its_words_as_text_and_the_line_hears_what_it_gives() {
    let (mut rig, mut root, _second) = with_functions();
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call double 21"),
        ["42"]
    );
    // (words are text, always: nothing is guessed to be a number)
    quietly(&mut rig, &mut root, ">def length(word): return len(word)");
    quietly(
        &mut rig,
        &mut root,
        ">length_it = server.shared_functions.create('length')",
    );
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call length 12345"),
        ["5"]
    );
    // it can be called from code as a command, and gives its value as a command does
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.shared_function.call('double', '4')"
        ),
        ["8"]
    );
    assert_eq!(said(&mut rig, &mut root, ">r.unwrap()"), ["8"]);
    // a function that fails, or is not there, says so in words and is a failure of the command
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call double x"),
        ["shared function double failed: ValueError: invalid literal for int() with base 10: 'x'"]
    );
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call nowhere"),
        ["there is no shared function nowhere"]
    );
}

#[test]
fn what_each_verb_lets_one_do_and_what_it_does_not() {
    let (mut rig, mut root, mut second) = with_functions();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call double",
    );
    quietly(
        &mut rig,
        &mut second,
        ">their = server.shared_functions.get_by_name('double')",
    );
    // holding call is no right to read, change or delete (but it is to read what the function does)
    assert_eq!(
        one(&mut rig, &mut second, ">their.get_source()"),
        "'def double(n): return int(n) * 2'"
    );
    quietly(&mut rig, &mut second, ">def double(n): return int(n) * 5");
    assert!(
        one(&mut rig, &mut second, ">their.update_shared_copy()")
            .starts_with("PermissionError: you may not write double"),
    );
    assert!(
        one(&mut rig, &mut second, ">their.delete_shared_copy()")
            .starts_with("PermissionError: you may not delete double"),
    );
    // write lets one take their own definition of the name, and the function is then that for everyone
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 write double",
    );
    quietly(&mut rig, &mut second, ">their.update_shared_copy()");
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call double 2"),
        ["10"]
    );
    // (it is still root's)
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            ">their.owner.key == server.players.get_by_nickname('player').key"
        ),
        "True"
    );
    // call_as_owner and share are verbs a function has too, and a verb it has not is refused in words
    for verb in ["call_as_owner", "share"] {
        let said = command(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/shared_function grant player_2 {verb} double"),
        );
        assert_eq!(
            said,
            [format!("player_2 ({}) may now {verb} double", short_key(2))],
            "{verb}"
        );
    }
    let said = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 read double",
    );
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(
        said[0],
        "usage: /shared_function grant WHO call|call_as_owner|write|share NAME [for TIME]; VERB must be call, call_as_owner, write or share"
    );
}

#[test]
fn who_holds_what_is_listed_and_explained_as_it_is_of_variables() {
    let (mut rig, mut root, mut second) = with_functions();
    assert_eq!(
        command(&mut rig, &mut root, &mut second, "/shared_function list"),
        ["double: yours", "warp_there: yours"]
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function list"),
        ["you own no shared function and may use none"]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call double for 1h",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function list"),
        [format!("double: {}'s; you may call", short_key(1))]
    );
    let rules = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function rules double",
    );
    assert_eq!(rules[0], format!("double is player ({})'s", short_key(1)));
    assert!(
        rules[1].starts_with(&format!(
            "player_2 ({}) may call (for another ",
            short_key(2)
        )),
        "{rules:?}"
    );
    let why = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function why player_2 double",
    );
    assert_eq!(why[0], format!("player_2 ({}) and double:", short_key(2)));
    let verbs: Vec<&str> = why[1..]
        .iter()
        .map(|line| line.split(':').next().unwrap())
        .collect();
    assert_eq!(verbs, ["call", "call_as_owner", "write", "share"]);
    assert!(why[1].starts_with("call: yes, player_2"), "{why:?}");
    assert_eq!(why[2], "call_as_owner: no, nothing grants it");
}

#[test]
fn a_function_is_made_by_one_who_may_run_code_and_called_by_one_who_may_not() {
    let (mut rig, mut root, mut second) = with_functions();
    // (what a player may do with a command is the permission of the command, which root has said nothing about)
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant everyone call double",
    );
    let _ = say(
        &mut rig,
        &mut root,
        "/perm revoke everyone engine:script.run",
    );
    let _ = second.replies();
    assert!(
        said(&mut rig, &mut second, ">1")[0].starts_with("you may not use"),
        "code is no longer theirs"
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call double 8"),
        ["16"]
    );
}

#[test]
fn calling_by_a_typed_line_is_a_permission_of_the_command_that_a_ban_takes_away() {
    let (mut rig, mut root, mut second) = with_functions();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant everyone call double",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call double 3"),
        ["6"]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm ban player_2 shared_function.call",
    );
    let refused = said(&mut rig, &mut second, "/shared_function call double 3");
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].starts_with("you may not use /shared_function call: "),
        "{refused:?}"
    );
    // (the grant on the function is another matter, and code is another way: the ban is of the command)
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            ">server.shared_functions.get_by_name('double')(3)"
        ),
        ["6"]
    );
}
