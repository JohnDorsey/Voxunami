//! Screens shown to other players: who may show one, what it says of itself, and what a press of a button may and may not
//! do (`docs/specs/screens-spec.md` 5.2 and 6). `root` (`player`) is root; `player_2` may run code and is no op. `/hop` and
//! `/level go` are for everyone and can name a player, which is for ops.

use plugin_host::{UiAction, UiShow};

use super::commands_on_players::hopping;
use super::script_commands::quietly;
use super::script_function_marks::{command, share};
use super::script_screens::{Heard, heard, line, press, respond, texts};
use super::*;

/// A screen with one button, that asks for `a`.
const BUTTON: &str = "{'type': 'screen', 'title': 'Prize', 'children': [{'type': 'button', 'text': 'Claim', 'action': 'a'}]}";

/// `owner` shares a function of this body under `name`, which is given the screen.
fn function(rig: &mut Rig, owner: &mut Client, other: &mut Client, name: &str, body: &str) {
    let source = format!("def {name}(screen):\n    {}", body.replace('\n', "\n    "));
    share(rig, owner, other, name, &source);
}

/// `owner` shows `viewer` a button that runs the shared function `name`, and gives what the viewer was shown.
fn offer(rig: &mut Rig, owner: &mut Client, viewer: (&mut Client, &str), name: &str) -> UiShow {
    quietly(
        rig,
        owner,
        &format!(
            ">server.screens.show(server.players.get_by_nickname('{}'), {BUTTON}, actions={{'a': {name}_it}}) and None",
            viewer.1
        ),
    );
    let mut shown = heard(viewer.0).shown;
    assert_eq!(shown.len(), 1);
    shown.remove(0)
}

/// What the presser and then the owner were told after a press.
fn pressed(
    rig: &mut Rig,
    presser: &mut Client,
    owner: &mut Client,
    show: &UiShow,
) -> [Vec<String>; 2] {
    let heard_by_presser = press(rig, presser, show, "a").replies;
    [heard_by_presser, heard(owner).replies]
}

fn mark(rig: &mut Rig, owner: &mut Client, other: &mut Client, name: &str, what: &str) {
    command(
        rig,
        owner,
        other,
        &format!("/shared_function mark {name} {what}"),
    );
    let _ = heard(other);
}

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

#[test]
fn showing_a_screen_to_somebody_else_is_a_permission() {
    let (mut rig, mut root, mut second) = hopping();
    let show = ">server.screens.show(server.players.get_by_nickname('player'), {'type': 'screen'}) and None";
    let refused = line(&mut rig, &mut second, show);
    assert_eq!(
        refused.replies,
        [
            "PermissionError: you may not use show_screens_to_others: it is for ops (engine:script.show_screens_to_others)"
        ]
    );
    assert!(heard(&mut root).shown.is_empty());
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm grant player_2 engine:script.show_screens_to_others",
    );
    quietly(&mut rig, &mut second, show);
    assert_eq!(heard(&mut root).shown.len(), 1);
}

#[test]
fn the_buttons_of_a_screen_for_somebody_else_run_only_ones_own_shared_functions() {
    let (mut rig, mut root, mut second) = hopping();
    let refused = "ValueError: a screen for somebody else runs only your own shared functions: the one for 'a' is not one";
    let show = |actions: &str| {
        format!(
            ">server.screens.show(server.players.get_by_nickname('player_2'), {BUTTON}, actions={actions})"
        )
    };
    let heard_now = line(&mut rig, &mut root, &show("{'a': lambda screen: None}"));
    assert_eq!(heard_now.replies, [refused.replace('\'', "\"")]);
    // another's shared function, though root may do anything with it
    function(&mut rig, &mut second, &mut root, "theirs", "pass");
    quietly(
        &mut rig,
        &mut root,
        ">found = server.shared_functions.get_by_name('theirs')",
    );
    let heard_now = line(&mut rig, &mut root, &show("{'a': found}"));
    assert_eq!(heard_now.replies, [refused.replace('\'', "\"")]);
    assert!(heard(&mut second).shown.is_empty());
}

#[test]
fn it_says_whose_it_is_and_what_its_buttons_may_use_and_says_it_again_when_the_mark_changes() {
    let (mut rig, mut root, mut second) = hopping();
    function(&mut rig, &mut root, &mut second, "prize", "pass");
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    let from = shown.from.clone().unwrap();
    assert_eq!(from.name, "player");
    assert_eq!(from.line, "From player. Its buttons may use no commands.");
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark prize hop hop.others",
    );
    // (what the command above left unread is read here)
    let _ = heard(&mut second);
    line(&mut rig, &mut root, "/shared_function unmark prize");
    let after = heard(&mut second);
    assert_eq!(
        after.shown.last().unwrap().from.as_ref().unwrap().line,
        "From player. Its buttons may use no commands."
    );
    line(
        &mut rig,
        &mut root,
        "/shared_function mark prize hop hop.others",
    );
    let after = heard(&mut second);
    assert_eq!(
        after.shown.last().unwrap().from.as_ref().unwrap().line,
        "From player. Its buttons may use: /hop on another player, /hop"
    );
    // a press on what was shown before the line changed does not count
    let stale = press(&mut rig, &mut second, &shown, "a");
    assert!(stale.replies.is_empty() && stale.shown.is_empty());
    assert_eq!(
        line(&mut rig, &mut root, "/shared_function calls prize").replies,
        ["no call of prize is remembered"]
    );
}

#[test]
fn a_command_a_button_runs_is_its_owners_and_acts_on_them_unless_it_names_somebody() {
    let (mut rig, mut root, mut second) = hopping();
    function(
        &mut rig,
        &mut root,
        &mut second,
        "prize",
        "print(get_calling_player().nickname)\ncommands.hop(3)",
    );
    mark(&mut rig, &mut root, &mut second, "prize", "hop");
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    assert_eq!(
        pressed(&mut rig, &mut second, &mut root, &shown),
        [lines(&["player_2"]), lines(&["you hopped 3 (client 1)"])]
    );
}

#[test]
fn naming_the_presser_takes_the_owners_right_to_and_the_mark_of_it() {
    let (mut rig, mut root, mut second) = hopping();
    function(
        &mut rig,
        &mut root,
        &mut second,
        "shove",
        "r = commands.hop(2, player=get_calling_player())\nif not r.ok:\n    print(r.message)",
    );
    mark(&mut rig, &mut root, &mut second, "shove", "hop");
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "shove");
    assert_eq!(
        pressed(&mut rig, &mut second, &mut root, &shown)[0],
        ["you may not use /hop on another player: the mark of shove does not cover it"]
    );
    mark(&mut rig, &mut root, &mut second, "shove", "hop hop.others");
    let shown = line(&mut rig, &mut second, "/screen dismiss");
    assert_eq!(shown.closed.len(), 1);
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "shove");
    // the presser is told whose doing it was; the owner is not told of every press
    assert_eq!(
        pressed(&mut rig, &mut second, &mut root, &shown),
        [
            lines(&["you hopped 2 (client 2)", "that was player, with /hop"]),
            lines(&[])
        ]
    );
}

#[test]
fn nothing_of_the_pressers_is_used_though_they_may_do_everything() {
    let (mut rig, mut root, mut second) = hopping();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm grant player_2 engine:script.show_screens_to_others",
    );
    function(
        &mut rig,
        &mut second,
        &mut root,
        "grab",
        "print(commands.hop(2, player=get_calling_player()).message)",
    );
    mark(&mut rig, &mut second, &mut root, "grab", "hop hop.others");
    // root presses: root may hop anyone, and the function's owner may not
    let shown = offer(&mut rig, &mut second, (&mut root, "player"), "grab");
    assert_eq!(
        pressed(&mut rig, &mut root, &mut second, &shown)[0],
        ["you may not use /hop on another player: the owner of grab may not use it"]
    );
}

#[test]
fn a_function_with_no_mark_uses_no_command_at_all() {
    let (mut rig, mut root, mut second) = hopping();
    function(
        &mut rig,
        &mut root,
        &mut second,
        "prize",
        "print(commands.word('x').message)\nprint(commands.hop().message)",
    );
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    assert_eq!(
        pressed(&mut rig, &mut second, &mut root, &shown)[0],
        [
            "you may not use /word: prize has no mark, so a button that runs it may use no command",
            "you may not use /hop: prize has no mark, so a button that runs it may use no command",
        ]
    );
}

/// The presser hears what a press of a button that runs `body` prints, or that it failed and the owner why.
fn what_a_button_gets(body: &str) -> [Vec<String>; 2] {
    let (mut rig, mut root, mut second) = hopping();
    // the presser has a variable of their own, and the owner one
    quietly(
        &mut rig,
        &mut second,
        ">mine = server.shared_variables.create('secret', 'of the presser')",
    );
    command(
        &mut rig,
        &mut second,
        &mut root,
        "/shared_variable grant everyone read secret",
    );
    quietly(
        &mut rig,
        &mut root,
        ">lent = server.shared_variables.create('score', 7)",
    );
    function(&mut rig, &mut root, &mut second, "other", "pass");
    function(&mut rig, &mut root, &mut second, "prize", body);
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    pressed(&mut rig, &mut second, &mut root, &shown)
}

fn fails_with(body: &str, why: &str) {
    assert_eq!(
        what_a_button_gets(body),
        [
            lines(&["that button did not work"]),
            vec![format!("the button that runs prize failed: {why}")]
        ],
        "{body}"
    );
}

#[test]
fn a_button_reaches_no_variable_it_was_not_lent() {
    let lent =
        "PermissionError: a function run by a button reaches only the shared variables it was lent";
    // not one anyone may read, not one of its owner's, and none can be made or listed
    fails_with("server.shared_variables.get_by_name('secret').get()", lent);
    fails_with("server.shared_variables.get_by_name('score').get()", lent);
    fails_with("server.shared_variables.get_by_name('score').set(1)", lent);
    fails_with("server.shared_variables.create('new', 1)", lent);
    fails_with("server.shared_variables.get_all()", lent);
}

#[test]
fn a_button_uses_what_it_was_lent() {
    let (mut rig, mut root, mut second) = hopping();
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 7)",
    );
    function(
        &mut rig,
        &mut root,
        &mut second,
        "count",
        "score = server.shared_variables.get_by_name('score')\nscore.set(score.get() + 1)\nprint(score.get())",
    );
    for verb in ["read", "write"] {
        command(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/shared_function lend count {verb} score"),
        );
    }
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "count");
    assert_eq!(pressed(&mut rig, &mut second, &mut root, &shown)[0], ["8"]);
}

#[test]
fn a_button_calls_no_other_function_and_turns_no_text_into_code_and_reads_nothing_of_the_presser() {
    fails_with(
        "server.shared_functions.get_by_name('other')(1)",
        "PermissionError: a function run by a button calls no other shared function, nor reads any",
    );
    fails_with(
        "eval('1')",
        "RuntimeError: compiling code while it runs is turned off here (eval, exec and the like)",
    );
    let [presser, owner] = what_a_button_gets("print(get_calling_player().may('hop'))");
    assert_eq!(presser, ["that button did not work"]);
    assert!(
        owner[0].contains("you may not read what another player may do"),
        "{owner:?}"
    );
}

#[test]
fn a_button_reaches_the_screen_it_is_on_and_no_other() {
    let only =
        "PermissionError: a function run by a button reaches only the screen it was pressed on";
    fails_with("server.screens.get_all()", only);
    fails_with(
        "server.screens.show(get_calling_player(), {'type': 'screen'})",
        only,
    );
    fails_with("_screen_close(screen._number + 1)", only);
    let (mut rig, mut root, mut second) = hopping();
    function(
        &mut rig,
        &mut root,
        &mut second,
        "done",
        "print(screen.is_open(), screen.owner.nickname, screen.viewer == get_calling_player())\nscreen.close()",
    );
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "done");
    let after = press(&mut rig, &mut second, &shown, "a");
    assert_eq!(after.replies, ["True player True"]);
    assert_eq!(after.closed, [shown.id]);
}

#[test]
fn the_function_that_runs_is_the_one_that_was_shown() {
    let (mut rig, mut root, mut second) = hopping();
    function(
        &mut rig,
        &mut root,
        &mut second,
        "prize",
        "print('as shown')",
    );
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    quietly(
        &mut rig,
        &mut root,
        ">def prize(screen):\n    print('changed')",
    );
    quietly(&mut rig, &mut root, ">prize_it.update_shared_copy()");
    let after = press(&mut rig, &mut second, &shown, "a");
    assert_eq!(
        after.replies,
        ["that button did not work: its function has changed since the screen was shown"]
    );
    assert_eq!(after.closed, [shown.id]);
    assert_eq!(
        heard(&mut root).replies,
        ["your screen was closed: its function has changed since the screen was shown"]
    );
}

#[test]
fn every_press_is_in_the_log_and_a_right_taken_back_closes_the_screen() {
    let (mut rig, mut root, mut second) = hopping();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm grant player_2 engine:script.show_screens_to_others",
    );
    function(&mut rig, &mut second, &mut root, "prize", "pass");
    let shown = offer(&mut rig, &mut second, (&mut root, "player"), "prize");
    press(&mut rig, &mut root, &shown, "a");
    let calls = line(&mut rig, &mut second, "/shared_function calls prize").replies;
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].contains("on behalf of player ("), "{calls:?}");
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm revoke player_2 engine:script.show_screens_to_others",
    );
    let after = press(&mut rig, &mut root, &shown, "a");
    assert_eq!(
        after.replies,
        ["that button did not work: its owner may not show screens to others any more"]
    );
    assert_eq!(after.closed, [shown.id]);
}

#[test]
fn others_screens_are_dismissed_by_the_viewer_and_go_when_their_owner_does() {
    let (mut rig, mut root, mut second) = hopping();
    function(&mut rig, &mut root, &mut second, "prize", "pass");
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    quietly_own(&mut rig, &mut second);
    let dismissed: Heard = line(&mut rig, &mut second, "/screen dismiss");
    assert_eq!(dismissed.closed, [shown.id], "one's own stays");
    assert_eq!(dismissed.replies, ["took down 1 screen of another player"]);
    assert_eq!(
        line(&mut rig, &mut second, "/screen dismiss").replies,
        ["no screen of another player is up"]
    );
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    let away = respond(&mut rig, &mut second, shown.id, 1, UiAction::Dismissed);
    assert_eq!(away.closed, [shown.id]);
    let shown = offer(&mut rig, &mut root, (&mut second, "player_2"), "prize");
    assert_eq!(texts(&shown), ["Prize", "Claim"]);
    root.send(&ClientMessage::Goodbye);
    rig.server.step();
    rig.server.step();
    assert_eq!(heard(&mut second).closed, [shown.id]);
}

/// `player` shows themself a screen with a button.
fn quietly_own(rig: &mut Rig, player: &mut Client) {
    let shown = line(
        rig,
        player,
        &format!(
            ">server.screens.show(get_calling_player(), {BUTTON}, actions={{'a': lambda screen: None}}) and None"
        ),
    );
    assert_eq!(shown.shown.len(), 1);
}

#[test]
fn a_button_with_no_mark_reads_nothing_of_its_owners_either() {
    // (it is the code of whoever could write the function before the screen was shown)
    let [presser, owner] = what_a_button_gets("print(screen.owner.may('hop'))");
    assert_eq!(presser, ["that button did not work"]);
    assert!(
        owner[0].contains("you may not read what another player may do"),
        "{owner:?}"
    );
    fails_with(
        "_function_all()",
        "PermissionError: a function run by a button calls no other shared function, nor reads any",
    );
}

#[test]
fn a_right_taken_back_stops_changes_to_screens_that_are_up_and_so_does_the_right_to_run_code() {
    let (mut rig, mut root, mut second) = hopping();
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm grant player_2 engine:script.show_screens_to_others",
    );
    function(&mut rig, &mut second, &mut root, "prize", "pass");
    quietly(
        &mut rig,
        &mut second,
        &format!(
            ">s = server.screens.show(server.players.get_by_nickname('player'), {BUTTON}, actions={{'a': prize_it}})"
        ),
    );
    let shown = heard(&mut root).shown.remove(0);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm revoke player_2 engine:script.show_screens_to_others",
    );
    let changed = line(&mut rig, &mut second, ">s.replace({'type': 'screen'})");
    assert_eq!(
        changed.replies,
        ["PermissionError: you may not show screens to others any more"]
    );
    assert!(heard(&mut root).shown.is_empty());
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm grant player_2 engine:script.show_screens_to_others",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/perm deny player_2 engine:script.run",
    );
    let after = press(&mut rig, &mut root, &shown, "a");
    assert_eq!(after.closed, [shown.id]);
}
