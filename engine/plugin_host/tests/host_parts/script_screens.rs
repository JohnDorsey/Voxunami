//! `server.screens` for one's own screens: what is shown, changed and closed, what a press runs, and what it may not
//! (`docs/specs/screens-spec.md` 4 and 5.1). `root` (`player`) is root; `player_2` may run code and is no op.

use plugin_host::{FormId, UiAction, UiClose, UiResponse, UiShow};

use super::script_commands::{calling, quietly};
use super::*;

/// What a client has been told: screens, closes and lines.
pub(super) struct Heard {
    pub(super) shown: Vec<UiShow>,
    pub(super) closed: Vec<FormId>,
    pub(super) replies: Vec<String>,
}

pub(super) fn heard(client: &mut Client) -> Heard {
    let (mut shown, mut closed, mut replies) = (Vec::new(), Vec::new(), Vec::new());
    while let Some(frame) = client.connection.receive().unwrap_or(None) {
        match ServerMessage::decode(&frame) {
            Ok(ServerMessage::GameMessage { kind, payload }) if kind == UiShow::kind() => {
                shown.push(UiShow::decode(&payload).unwrap());
            }
            Ok(ServerMessage::GameMessage { kind, payload }) if kind == UiClose::kind() => {
                closed.push(UiClose::decode(&payload).unwrap().0);
            }
            Ok(ServerMessage::CommandReply { text }) => replies.push(text),
            _ => {}
        }
    }
    Heard {
        shown,
        closed,
        replies,
    }
}

/// Runs a line and gives what came of it.
pub(super) fn line(rig: &mut Rig, client: &mut Client, text: &str) -> Heard {
    client.send(&ClientMessage::Command {
        text: text.to_owned(),
    });
    rig.server.step();
    rig.server.step();
    heard(client)
}

/// Responds to a screen, and gives what came of it. Presses are kept far enough apart to be taken.
pub(super) fn respond(
    rig: &mut Rig,
    client: &mut Client,
    id: FormId,
    version: u32,
    action: UiAction,
) -> Heard {
    for _ in 0..6 {
        rig.server.step();
    }
    let response = UiResponse {
        id,
        version,
        action,
    };
    client.send(&ClientMessage::GameMessage {
        kind: UiResponse::kind(),
        payload: response.encode(),
    });
    rig.server.step();
    rig.server.step();
    heard(client)
}

pub(super) fn press(rig: &mut Rig, client: &mut Client, show: &UiShow, action: &str) -> Heard {
    let action = UiAction::Pressed(action.to_owned());
    respond(rig, client, show.id, show.version, action)
}

/// The letters a screen shows, title first, in the order they are met.
pub(super) fn texts(show: &UiShow) -> Vec<String> {
    fn walk(section: &ui::Section, found: &mut Vec<String>) {
        found.extend(section.title.as_ref().map(ui::Text::shown));
        for part in &section.children {
            match &part.kind {
                ui::PartKind::Panel(inner) => walk(inner, found),
                ui::PartKind::Label { text, .. } | ui::PartKind::Button { text, .. } => {
                    found.push(text.shown());
                }
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(&show.screen.root, &mut found);
    found
}

/// A menu with a count and two buttons.
const MENU: &str = "menu = {'type': 'screen', 'title': 'Menu', 'children': [\
    {'type': 'label', 'text': {'value': 'count'}},\
    {'type': 'button', 'text': 'More', 'action': 'more'},\
    {'type': 'button', 'text': 'Done', 'action': 'done'}]}";

/// Shows `player` their menu, whose count the first button raises and whose second closes it.
fn show_menu(rig: &mut Rig, player: &mut Client) -> UiShow {
    quietly(rig, player, &format!(">{MENU}"));
    quietly(rig, player, ">count = 0");
    quietly(
        rig,
        player,
        ">def more(screen):\n    global count\n    count += 1\n    screen.set(count=count)",
    );
    let mut shown = line(
        rig,
        player,
        ">s = server.screens.show(get_calling_player(), menu, actions={'more': more, 'done': lambda screen: screen.close()}, values={'count': count})",
    );
    assert_eq!(shown.replies, Vec::<String>::new());
    assert_eq!(shown.shown.len(), 1);
    shown.shown.remove(0)
}

fn said(rig: &mut Rig, client: &mut Client, text: &str) -> Vec<String> {
    line(rig, client, text).replies
}

#[test]
fn a_script_shows_a_screen_and_its_buttons_run_its_functions_in_its_session() {
    let (mut rig, mut root, _second) = calling();
    let menu = show_menu(&mut rig, &mut root);
    assert_eq!(texts(&menu), ["Menu", "0", "More", "Done"]);
    assert_eq!((menu.version, &menu.from), (1, &None));
    let after = press(&mut rig, &mut root, &menu, "more");
    assert_eq!(after.replies, Vec::<String>::new());
    assert_eq!(texts(&after.shown[0]), ["Menu", "1", "More", "Done"]);
    assert_eq!((after.shown[0].id, after.shown[0].version), (menu.id, 2));
    // the button looks as it did, so a press on the first edition still counts
    let again = press(&mut rig, &mut root, &menu, "more");
    assert_eq!(texts(&again.shown[0])[1], "2");
    assert_eq!(said(&mut rig, &mut root, ">count"), ["2"]);
    assert_eq!(said(&mut rig, &mut root, ">s.is_open()"), ["True"]);
    let done = press(&mut rig, &mut root, &menu, "done");
    assert_eq!(done.closed, [menu.id]);
    assert_eq!(said(&mut rig, &mut root, ">s.is_open()"), ["False"]);
    assert_eq!(
        said(&mut rig, &mut root, ">s.set(count=1)"),
        ["LookupError: that screen is closed"]
    );
    // closing what is closed is quiet
    quietly(&mut rig, &mut root, ">s.close()");
    // and a button of a screen that is gone does nothing
    let gone = press(&mut rig, &mut root, &menu, "more");
    assert_eq!((gone.shown.len(), gone.replies.len()), (0, 0));
    assert_eq!(said(&mut rig, &mut root, ">count"), ["2"]);
}

#[test]
fn a_screen_put_away_is_closed_to_the_script_too() {
    let (mut rig, mut root, _second) = calling();
    let menu = show_menu(&mut rig, &mut root);
    let away = respond(&mut rig, &mut root, menu.id, 1, UiAction::Dismissed);
    assert_eq!(away.closed, [menu.id]);
    assert_eq!(said(&mut rig, &mut root, ">s.is_open()"), ["False"]);
    assert_eq!(
        said(&mut rig, &mut root, ">server.screens.get_all()"),
        ["[]"]
    );
}

#[test]
fn a_screen_knows_who_sees_it_and_whose_it_is_and_is_listed_for_its_owner() {
    let (mut rig, mut root, mut second) = calling();
    show_menu(&mut rig, &mut root);
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">(s.viewer == get_calling_player(), s.owner.nickname, server.screens.get_all() == [s])"
        ),
        ["(True, 'player', True)"]
    );
    assert_eq!(
        said(&mut rig, &mut second, ">server.screens.get_all()"),
        ["[]"]
    );
}

#[test]
fn the_tree_can_be_replaced_and_asks_only_for_actions_that_were_wired() {
    let (mut rig, mut root, _second) = calling();
    let menu = show_menu(&mut rig, &mut root);
    let replaced = line(
        &mut rig,
        &mut root,
        ">s.replace({'type': 'screen', 'title': {'value': 'count'}, 'children': [{'type': 'button', 'text': 'Finish', 'action': 'done'}]})",
    );
    assert_eq!(texts(&replaced.shown[0]), ["0", "Finish"]);
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">s.replace({'type': 'screen', 'children': [{'type': 'button', 'text': 'x', 'action': 'other'}]})"
        ),
        [
            "ValueError: a button asks for \"other\", and show was given no function for it in actions"
        ]
    );
    // it was left as it was: the button that is still there works, and what it said before does not count
    let stale = press(&mut rig, &mut root, &menu, "done");
    assert_eq!(
        stale.closed,
        Vec::<FormId>::new(),
        "the button said Done then"
    );
    let pressed = press(&mut rig, &mut root, &replaced.shown[0], "done");
    assert_eq!(pressed.closed, [menu.id]);
}

#[test]
fn what_is_wrong_with_a_screen_is_said_and_nothing_is_shown() {
    let (mut rig, mut root, _second) = calling();
    let show = |tree: &str, more: &str| {
        format!(">server.screens.show(get_calling_player(), {tree}{more})")
    };
    for (line_typed, why) in [
        (
            show("{'type': 'screen', 'titel': 'x'}", ""),
            "ValueError: a screen must have only these keys: type, name, title, children, place, direction, style, takes_input, if, unless (not \"titel\")",
        ),
        (
            show("{'type': 'screen', 'title': {'value': 'who'}}", ""),
            "ValueError: title: there is no value \"who\"",
        ),
        (
            show(
                "{'type': 'screen', 'children': [{'type': 'button', 'text': 'x', 'action': 'go'}]}",
                "",
            ),
            "ValueError: a button asks for \"go\", and show was given no function for it in actions",
        ),
        (
            show("{'type': 'screen', 'title': {1, 2}}", ""),
            "TypeError: a screen is made of dictionaries, lists, texts, numbers and True or False, not a set",
        ),
        (
            show("{'type': 'screen'}", ", values={'a': {1}}"),
            "TypeError: the value \"a\" is a text, a number, True, False or None, or a list or dictionary of these",
        ),
        (
            ">server.screens.show('player', {'type': 'screen'})".to_owned(),
            "TypeError: a screen is shown to a player: show(player, tree)",
        ),
    ] {
        let heard = line(&mut rig, &mut root, &line_typed);
        assert_eq!(heard.replies, [why], "{line_typed}");
        assert!(heard.shown.is_empty(), "{line_typed}");
    }
    let readout = line(
        &mut rig,
        &mut root,
        ">r = server.screens.show(get_calling_player(), {'type': 'screen', 'title': {'value': 'full'}}, values={'full': 1})",
    );
    assert_eq!(texts(&readout.shown[0]), ["1"]);
    assert_eq!(
        said(&mut rig, &mut root, ">r.set(empty=1)"),
        ["ValueError: the screen has no value \"empty\""]
    );
}

#[test]
fn a_player_has_a_few_screens_of_their_own_at_once() {
    let (mut rig, mut root, _second) = calling();
    let show = ">server.screens.show(get_calling_player(), {'type': 'screen'})";
    for _ in 0..4 {
        assert_eq!(line(&mut rig, &mut root, show).shown.len(), 1);
    }
    assert_eq!(
        said(&mut rig, &mut root, show),
        ["ValueError: you have 4 screens up already: close one"]
    );
}

#[test]
fn a_button_that_fails_says_why_and_one_pressed_without_the_right_to_run_code_does_nothing() {
    let (mut rig, mut root, mut second) = calling();
    let mut shown = line(
        &mut rig,
        &mut second,
        ">server.screens.show(get_calling_player(), {'type': 'screen', 'children': [{'type': 'button', 'text': 'x', 'action': 'a'}]}, actions={'a': lambda screen: 1 / 0})",
    )
    .shown;
    let menu = shown.remove(0);
    let failed = press(&mut rig, &mut second, &menu, "a");
    assert_eq!(
        failed.replies,
        ["that button did not work: ZeroDivisionError: division by zero"]
    );
    said(
        &mut rig,
        &mut root,
        "/perm revoke everyone engine:script.run",
    );
    let refused = press(&mut rig, &mut second, &menu, "a");
    assert_eq!(
        refused.replies,
        ["that button did not work: you may not use code: it is for ops"]
    );
}

#[test]
fn a_shared_function_has_no_screens() {
    let (mut rig, mut root, _second) = calling();
    quietly(
        &mut rig,
        &mut root,
        ">def shows():\n    return server.screens.show(get_calling_player(), {'type': 'screen'})",
    );
    quietly(
        &mut rig,
        &mut root,
        ">f = server.shared_functions.create('shows')",
    );
    let heard = line(&mut rig, &mut root, ">f()");
    assert!(heard.shown.is_empty());
    assert_eq!(
        heard.replies,
        [
            "RuntimeError: shared function shows failed: PermissionError: a shared function cannot show or change screens"
        ]
    );
}

#[test]
fn a_screen_of_somebody_else_cannot_be_changed_by_its_number() {
    let (mut rig, mut root, mut second) = calling();
    let menu = show_menu(&mut rig, &mut root);
    let number = menu.id.get();
    quietly(&mut rig, &mut second, &format!(">_screen_close({number})"));
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            &format!(">_screen_set({number}, {{}})")
        ),
        ["LookupError: that screen is closed"]
    );
    assert_eq!(said(&mut rig, &mut root, ">s.is_open()"), ["True"]);
}

#[test]
fn what_the_server_holds_of_a_screen_is_bounded() {
    let (mut rig, mut root, _second) = calling();
    quietly(&mut rig, &mut root, ">me = get_calling_player()");
    line(
        &mut rig,
        &mut root,
        ">s = server.screens.show(me, {'type': 'screen'})",
    );
    // a value is no longer than a text a screen may show, whether or not the screen shows it
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">server.screens.show(me, {'type': 'screen'}, values={'a': 'x' * 81})"
        ),
        ["ValueError: the value \"a\" must not be longer than 80 letters"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">server.screens.show(me, {'type': 'screen'}, values={'v' + str(n): n for n in range(65)})"
        ),
        ["ValueError: a screen holds at most 64 values"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">server.screens.show(me, {'type': 'screen'}, actions={'a' + str(n): print for n in range(65)})"
        ),
        ["ValueError: a screen has at most 64 actions"]
    );
    // a tree that was refused leaves no name behind that could then be set
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">s.replace({'type': 'screen', 'title': {'value': 'late'}})"
        ),
        ["ValueError: title: there is no value \"late\""]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">s.set(late=1)"),
        ["ValueError: the screen has no value \"late\""]
    );
}

#[test]
fn a_run_sends_a_screen_once_however_often_it_changes_it_and_changes_only_so_often() {
    let (mut rig, mut root, _second) = calling();
    line(
        &mut rig,
        &mut root,
        ">s = server.screens.show(get_calling_player(), {'type': 'screen', 'title': {'value': 'n'}}, values={'n': 0})",
    );
    let heard = line(&mut rig, &mut root, ">for n in range(50):\n    s.set(n=n)");
    assert_eq!(heard.replies, Vec::<String>::new());
    assert_eq!(heard.shown.len(), 1);
    assert_eq!(texts(&heard.shown[0]), ["49"]);
    assert_eq!(heard.shown[0].version, 51);
    let heard = line(&mut rig, &mut root, ">for n in range(500):\n    s.set(n=n)");
    assert_eq!(
        heard.replies,
        ["line 2: RuntimeError: a run may show and change screens at most 100 times"]
    );
    assert_eq!(heard.shown.len(), 1);
}

#[test]
fn a_button_that_gives_back_a_command_that_failed_says_why() {
    let (mut rig, mut root, _second) = calling();
    let mut shown = line(
        &mut rig,
        &mut root,
        ">server.screens.show(get_calling_player(), {'type': 'screen', 'children': [{'type': 'button', 'text': 'x', 'action': 'a'}]}, actions={'a': lambda screen: commands.refuse()}) and None",
    )
    .shown;
    let pressed = press(&mut rig, &mut root, &shown.remove(0), "a");
    assert_eq!(pressed.replies, ["that button did not work: no"]);
}

#[test]
fn a_value_may_be_a_list_that_a_screen_repeats_over() {
    let (mut rig, mut root, _second) = calling();
    quietly(
        &mut rig,
        &mut root,
        ">board = {'type': 'screen', 'children': [{'type': 'each', 'list': {'value': 'scores'}, 'as': 'score', 'children': [{'type': 'label', 'text': {'value': 'score.name'}}, {'type': 'label', 'text': {'value': 'score.points'}}]}]}",
    );
    let shown = line(
        &mut rig,
        &mut root,
        ">s = server.screens.show(get_calling_player(), board, values={'scores': [{'name': 'Alex', 'points': 3}]})",
    );
    assert_eq!(shown.replies, Vec::<String>::new());
    assert_eq!(texts(&shown.shown[0]), ["Alex", "3"]);
    // the whole list is set again, and the screen follows it
    let after = line(
        &mut rig,
        &mut root,
        ">s.set(scores=[{'name': 'Sam', 'points': n} for n in range(2)])",
    );
    assert_eq!(texts(&after.shown[0]), ["Sam", "0", "Sam", "1"]);

    let refused = |rig: &mut Rig, root: &mut Client, given: &str| {
        said(rig, root, &format!(">s.set(scores={given})"))
    };
    assert_eq!(
        refused(&mut rig, &mut root, "[{'name': 'x' * 81, 'points': 1}]"),
        ["ValueError: the value \"scores\" must not be longer than 80 letters"]
    );
    // a list that holds one list many times over is as large as it is walked
    quietly(&mut rig, &mut root, ">row = [0] * 100");
    let too_much =
        "ValueError: the value \"scores\" must not be nested too deeply or have too much in it";
    assert_eq!(refused(&mut rig, &mut root, "[row] * 20"), [too_much]);
    // within one call and over several, a screen holds only so much
    line(
        &mut rig,
        &mut root,
        ">b = server.screens.show(get_calling_player(), {'type': 'screen'}, values={'a': [0] * 600, 'b': 0})",
    );
    assert_eq!(
        said(&mut rig, &mut root, ">b.set(b=[0] * 600)"),
        [
            "ValueError: the values of a screen are made of at most 1000 things, a list and each thing in it among them"
        ]
    );
    // a screen that cannot be filled is not changed
    assert_eq!(
        refused(&mut rig, &mut root, "[{'name': 'Bo'}]"),
        ["ValueError: children[0].children[1].text: the value \"score.points\" has no such field"]
    );
}
