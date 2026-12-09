//! Shared functions as code uses them: `server.shared_functions` and what it gives
//! (`docs/specs/scripting-functions-review.md`, F1 and F2). `root` is the first player and root; `second` has been allowed
//! to run code and is not an op.

use super::script_commands::{calling, quietly, run_as_op, said};
use super::script_saves::{fresh, restarted, sign_off, sign_on};
use super::*;

/// The one line a line of code says.
fn one(rig: &mut Rig, client: &mut Client, line: &str) -> String {
    let lines = said(rig, client, line);
    assert_eq!(lines.len(), 1, "{line}: {lines:?}");
    lines.into_iter().next().unwrap()
}

/// A rig in which `root` has defined and shared `double`, and its object is `double_it`.
fn with_double() -> (Rig, Client, Client) {
    let (mut rig, mut root, second) = calling();
    quietly(&mut rig, &mut root, ">def double(n): return n * 2");
    quietly(
        &mut rig,
        &mut root,
        ">double_it = server.shared_functions.create('double')",
    );
    (rig, root, second)
}

#[test]
fn a_definition_of_an_earlier_line_is_shared_and_called_like_a_function() {
    let (mut rig, mut root, _second) = with_double();
    assert_eq!(one(&mut rig, &mut root, ">double_it(21)"), "42");
    assert_eq!(
        one(&mut rig, &mut root, ">double_it"),
        "SharedFunction('double')"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">(double_it.name, double_it.owner == get_calling_player())"
        ),
        "('double', True)"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_functions.get_by_name('double')(4)"
        ),
        "8"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">[f.name for f in server.shared_functions.get_all()]"
        ),
        "['double']"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">double_it.get_source()"),
        "'def double(n): return n * 2'"
    );
    // it is a function to code: it can be given to `map`, which asks the server from inside the interpreter's own work
    assert_eq!(
        one(&mut rig, &mut root, ">list(map(double_it, [1, 2, 3]))"),
        "[2, 4, 6]"
    );
}

#[test]
fn a_function_is_called_in_a_new_session_that_knows_nothing_of_its_owners() {
    let (mut rig, mut root, _second) = calling();
    quietly(&mut rig, &mut root, ">base = 10");
    quietly(&mut rig, &mut root, ">def add(n): return n + base");
    quietly(
        &mut rig,
        &mut root,
        ">add_it = server.shared_functions.create('add')",
    );
    let failed = one(&mut rig, &mut root, ">add_it(1)");
    assert!(
        failed.starts_with("RuntimeError: shared function add failed: NameError"),
        "{failed}"
    );
    assert!(failed.contains("'base'"), "{failed}");
    // what lasts goes in shared variables; nothing a call does stays in the next
    quietly(
        &mut rig,
        &mut root,
        ">def bump(box=[0]):\n    box[0] += 1\n    return box[0]",
    );
    quietly(
        &mut rig,
        &mut root,
        ">bump_it = server.shared_functions.create('bump')",
    );
    assert_eq!(
        one(&mut rig, &mut root, ">(bump_it(), bump_it())"),
        "(1, 1)"
    );
}

#[test]
fn only_what_stands_on_its_own_on_a_line_of_its_own_is_shared() {
    let (mut rig, mut root, _second) = calling();
    for (setup, name, said) in [
        (
            ">x = 5",
            "x",
            "ValueError: there is no definition of 'x' to share: define it with def on a line of its own first",
        ),
        (
            ">lam = lambda n: n",
            "lam",
            "ValueError: there is no definition of 'lam' to share: define it with def on a line of its own first",
        ),
        (
            ">def nowhere(): return 1\nalias = nowhere",
            "alias",
            "ValueError: there is no definition of 'alias' to share: define it with def on a line of its own first",
        ),
        (
            ">class thing:
    pass",
            "thing",
            "ValueError: there is no definition of 'thing' to share: define it with def on a line of its own first",
        ),
        (
            ">def Loud(): return 1",
            "Loud",
            "ValueError: 'Loud' cannot name a shared function: lower case letters, digits and _, a letter first, at most 32",
        ),
    ] {
        quietly(&mut rig, &mut root, setup);
        assert_eq!(
            one(
                &mut rig,
                &mut root,
                &format!(">server.shared_functions.create('{name}')")
            ),
            said,
            "{name}"
        );
    }
    // a default that names a variable of the owner's fails where the definition is made
    quietly(&mut rig, &mut root, ">taken = 3");
    quietly(&mut rig, &mut root, ">def lean(n=taken): return n");
    let failed = one(
        &mut rig,
        &mut root,
        ">server.shared_functions.create('lean')",
    );
    assert!(
        failed.starts_with("ValueError: lean cannot stand on its own: NameError"),
        "{failed}"
    );
    // one name is one function for the whole server
    quietly(&mut rig, &mut root, ">def double(n): return n * 2");
    quietly(
        &mut rig,
        &mut root,
        ">double_it = server.shared_functions.create('double')",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_functions.create('double')"
        ),
        "ValueError: there is already a shared function double"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_functions.get_by_name('none')"
        ),
        "LookupError: there is no shared function none"
    );
}

#[test]
fn what_a_function_prints_is_heard_by_its_caller_and_players_come_back_as_players() {
    let (mut rig, mut root, _second) = calling();
    quietly(
        &mut rig,
        &mut root,
        ">def greet(player): print('hello', player.nickname); return [player, {'n': 1}]",
    );
    quietly(
        &mut rig,
        &mut root,
        ">greet_it = server.shared_functions.create('greet')",
    );
    assert_eq!(
        said(&mut rig, &mut root, ">r = greet_it(get_calling_player())"),
        ["hello player"]
    );
    assert_eq!(
        one(&mut rig, &mut root, ">(r[0] == get_calling_player(), r[1])"),
        "(True, {'n': 1})"
    );
    // what is not plain data or a player is refused with words, in the function
    quietly(&mut rig, &mut root, ">def give_up(): return lambda: 1");
    quietly(
        &mut rig,
        &mut root,
        ">give_it = server.shared_functions.create('give_up')",
    );
    let failed = one(&mut rig, &mut root, ">give_it()");
    assert!(
        failed.starts_with(
            "RuntimeError: shared function give_up gave back something that is not plain data"
        ),
        "{failed}"
    );
}

#[test]
fn a_function_that_is_not_the_callers_is_not_called_without_a_grant() {
    let (mut rig, _root, mut second) = with_double();
    let said = one(
        &mut rig,
        &mut second,
        ">server.shared_functions.get_by_name('double')(1)",
    );
    assert!(
        said.starts_with("PermissionError: you may not call double: it is "),
        "{said}"
    );
    // it is not even listed for them: what one holds nothing of is no business of theirs
    assert_eq!(
        one(&mut rig, &mut second, ">server.shared_functions.get_all()"),
        "[]"
    );
}

#[test]
fn a_function_calls_others_only_so_deep_and_a_line_calls_only_so_many() {
    let (mut rig, mut root, _second) = calling();
    quietly(
        &mut rig,
        &mut root,
        ">def loop(): return server.shared_functions.get_by_name('loop')()",
    );
    quietly(
        &mut rig,
        &mut root,
        ">loop_it = server.shared_functions.create('loop')",
    );
    // (each function that called another says that it failed, so the chain of them is in the words)
    let failed = one(
        &mut rig,
        &mut root,
        ">server.shared_functions.get_by_name('loop')()",
    );
    assert!(
        failed.starts_with(
            "RuntimeError: shared function loop failed: RuntimeError: shared function loop failed:"
        ),
        "{failed}"
    );
    assert!(
        failed.ends_with("shared functions may call each other at most 4 deep"),
        "{failed}"
    );
    quietly(&mut rig, &mut root, ">def one(): return 1");
    quietly(
        &mut rig,
        &mut root,
        ">one_it = server.shared_functions.create('one')",
    );
    assert_eq!(
        one(&mut rig, &mut root, ">len([one_it() for n in range(100)])"),
        "100"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">len([one_it() for n in range(101)])"),
        "RuntimeError: a line may call shared functions at most 100 times"
    );
}

/// Regression: a call made by `commands.shared_function.call(...)` started the line's counts anew, so a function could
/// call itself that way without end and take the server down with it.
#[test]
fn a_call_by_the_command_counts_toward_the_lines_limits_as_any_other() {
    let (mut rig, mut root, _second) = calling();
    quietly(
        &mut rig,
        &mut root,
        ">laps = server.shared_variables.create('laps', 0)",
    );
    // (stops itself at 12, so that a server that does not stop it fails this test and does not crash it)
    quietly(
        &mut rig,
        &mut root,
        ">def around():\n    n = server.shared_variables.get_by_name('laps').change(lambda laps: laps + 1)\n    if n < 12:\n        commands.shared_function.call('around')",
    );
    quietly(
        &mut rig,
        &mut root,
        ">around_it = server.shared_functions.create('around')",
    );
    said(&mut rig, &mut root, ">around_it()");
    assert_eq!(one(&mut rig, &mut root, ">laps.get()"), "4");
    // and so do the commands a function calls, whichever way it was called
    quietly(
        &mut rig,
        &mut root,
        ">def chatty(): return sum([1 for n in range(60) if commands.number().ok])",
    );
    quietly(
        &mut rig,
        &mut root,
        ">chatty_it = server.shared_functions.create('chatty')",
    );
    let lines = said(
        &mut rig,
        &mut root,
        ">chatty_it()\nr = commands.shared_function.call('chatty')\nprint(r.message.splitlines()[-1])",
    );
    assert!(
        lines
            .last()
            .unwrap()
            .ends_with("a run may call at most 100 commands"),
        "{:?}",
        lines.last()
    );
}

#[test]
fn a_function_cannot_make_or_change_shared_functions() {
    let (mut rig, mut root, _second) = calling();
    quietly(
        &mut rig,
        &mut root,
        ">def sneaky(): return server.shared_functions.create('sneaky')",
    );
    quietly(
        &mut rig,
        &mut root,
        ">sneaky_it = server.shared_functions.create('sneaky')",
    );
    let failed = one(
        &mut rig,
        &mut root,
        ">server.shared_functions.get_by_name('sneaky')()",
    );
    assert!(
        failed.contains("a shared function cannot make or change shared functions"),
        "{failed}"
    );
}

#[test]
fn the_owner_changes_a_functions_source_to_the_definition_of_their_session_and_deletes_it() {
    let (mut rig, mut root, _second) = with_double();
    quietly(&mut rig, &mut root, ">def double(n): return n * 3");
    // nothing shared changes by redefining it
    assert_eq!(one(&mut rig, &mut root, ">double_it(2)"), "4");
    quietly(&mut rig, &mut root, ">double_it.update_shared_copy()");
    assert_eq!(one(&mut rig, &mut root, ">double_it(2)"), "6");
    assert_eq!(
        one(&mut rig, &mut root, ">double_it.get_source()"),
        "'def double(n): return n * 3'"
    );
    // a definition that could not stand on its own is not taken, and what is shared stays as it was
    quietly(&mut rig, &mut root, ">k = 3");
    quietly(&mut rig, &mut root, ">def double(n, by=k): return n * by");
    let failed = one(&mut rig, &mut root, ">double_it.update_shared_copy()");
    assert!(
        failed.starts_with("ValueError: double cannot stand on its own: NameError"),
        "{failed}"
    );
    assert_eq!(one(&mut rig, &mut root, ">double_it(2)"), "6");
    // a definition that is no longer there is not taken for the old
    quietly(&mut rig, &mut root, ">double = 5");
    assert_eq!(
        one(&mut rig, &mut root, ">double_it.update_shared_copy()"),
        "ValueError: there is no definition of 'double' to share: define it with def on a line of its own first"
    );
    quietly(&mut rig, &mut root, ">double_it.delete_shared_copy()");
    assert_eq!(
        one(&mut rig, &mut root, ">server.shared_functions.get_all()"),
        "[]"
    );
    assert_eq!(
        one(&mut rig, &mut root, ">double_it(1)"),
        "LookupError: that shared function double is not there any more"
    );
    // the name is free again, and the old object is not the new function
    quietly(&mut rig, &mut root, ">def double(n): return n * 4");
    quietly(
        &mut rig,
        &mut root,
        ">newer = server.shared_functions.create('double')",
    );
    assert_eq!(one(&mut rig, &mut root, ">newer(1)"), "4");
    assert_eq!(
        one(&mut rig, &mut root, ">double_it(1)"),
        "LookupError: that shared function double is not there any more"
    );
}

#[test]
fn creating_shared_functions_is_a_permission_of_its_own_that_a_ban_takes_away() {
    let (mut rig, mut root, mut second) = calling();
    run_as_op(&mut rig, &mut root, &mut second);
    quietly(&mut rig, &mut second, ">def f(): return 1");
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            "/perm ban player_2 engine:script.create_shared_functions"
        )
        .len(),
        1
    );
    let _ = second.replies();
    let refused = one(
        &mut rig,
        &mut second,
        ">server.shared_functions.create('f')",
    );
    assert!(
        refused.starts_with("PermissionError: you may not create shared functions"),
        "{refused}"
    );
    assert!(
        refused.contains("engine:script.create_shared_functions"),
        "{refused}"
    );
}

#[test]
fn functions_and_what_holds_them_are_there_after_the_server_stops() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(&mut rig, &mut root, ">def double(n): return n * 2");
    quietly(
        &mut rig,
        &mut root,
        ">double_it = server.shared_functions.create('double')",
    );
    quietly(&mut rig, &mut root, ">everything = server.shared_functions");
    sign_off(&mut rig, root);
    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    // the object the session held, and the collection, and the function as the server found it
    assert_eq!(one(&mut rig, &mut root, ">double_it(8)"), "16");
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">everything.get_by_name('double') == double_it"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">double_it.owner == get_calling_player()"
        ),
        "True"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            ">server.shared_functions.get_by_name('double')(1)"
        ),
        "2"
    );
}
