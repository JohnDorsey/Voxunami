//! Commands that can be told which player they are about (`player=NAME`): the check, whom the handler is handed, who hears
//! what, and that a mark or a grant of the command alone reaches nobody else (`screens-spec.md` 5.2).

use super::script_commands::quietly;
use super::script_function_marks::{command, one, share, short_key};
use super::*;

/// `/hop [HEIGHT]` and `/level go NAME` can name a player; `/word` cannot. `/hop` fails above 9.
fn plugin_that_names_players() -> Box<dyn Plugin> {
    plugin("test:hop", |registrar| {
        registrar.command(
            CommandSpec::new("hop", "hops")
                .class(CommandClass::Change)
                .argument(Argument::integer("height").optional())
                .can_name_a_player(),
            |context, client, arguments| {
                let height = if arguments.present(0) {
                    arguments.integer(0)
                } else {
                    1
                };
                context.answer(
                    client,
                    if height > 9 {
                        Err("too high".to_owned())
                    } else {
                        Ok(format!("you hopped {height} (client {})", client.get()))
                    },
                );
            },
        );
        registrar.command(
            CommandSpec::new("level", "says the level")
                .class(CommandClass::Change)
                .runs_alone()
                .subcommand(
                    CommandSpec::new("go", "goes to one")
                        .argument(Argument::word("name"))
                        .can_name_a_player(),
                ),
            |context, client, arguments| {
                let said = match arguments.subcommand() {
                    [] => "here".to_owned(),
                    _ => format!("gone to {}", arguments.word(0)),
                };
                context.reply(client, &said);
            },
        );
        registrar.command(
            CommandSpec::new("word", "says its words")
                .class(CommandClass::Read)
                .argument(Argument::rest("words").optional()),
            |context, client, arguments| context.reply(client, &arguments.rest(0).join(" ")),
        );
    })
}

/// Root (`player`) and `player_2`, who may run code and is no op.
pub(super) fn hopping() -> (Rig, Client, Client) {
    let mut rig = rig_with_names();
    let mut root = rig.join();
    let mut second = rig.join();
    rig.server.step();
    say(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = (root.replies(), second.replies());
    (rig, root, second)
}

fn rig_with_names() -> Rig {
    build_with_roots(
        |_, _| vec![plugin_that_names_players()],
        Roots::of([key_of(1)]),
    )
    .unwrap()
}

/// What each of the two was told after one typed.
fn both(rig: &mut Rig, typer: &mut Client, other: &mut Client, line: &str) -> [Vec<String>; 2] {
    let typed = say(rig, typer, line);
    [typed, other.replies()]
}

#[test]
fn a_named_player_is_who_the_command_is_about_and_both_hear_of_it() {
    let (mut rig, mut root, mut second) = hopping();
    // names are looked up without regard to case
    assert_eq!(
        both(&mut rig, &mut root, &mut second, "/hop 3 player=PLAYER_2"),
        [
            vec!["player_2: you hopped 3 (client 2)".to_owned()],
            vec![
                "you hopped 3 (client 2)".to_owned(),
                "that was player, with /hop".to_owned()
            ],
        ]
    );
    // anywhere among the words, and by the key
    assert_eq!(
        both(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/hop player={} 4", key_of(2))
        )[0],
        ["player_2: you hopped 4 (client 2)"]
    );
    assert_eq!(
        both(
            &mut rig,
            &mut root,
            &mut second,
            "/level go moon player=player_2"
        )[1],
        ["gone to moon", "that was player, with /level go"]
    );
}

#[test]
fn naming_oneself_is_just_the_command() {
    let (mut rig, mut root, mut second) = hopping();
    assert_eq!(
        both(&mut rig, &mut second, &mut root, "/hop 2 player=player_2"),
        [vec!["you hopped 2 (client 2)".to_owned()], vec![]]
    );
}

#[test]
fn another_player_is_for_those_who_may_and_a_grant_of_the_command_is_not_enough() {
    let (mut rig, mut root, mut second) = hopping();
    let refused = "you may not use /hop on another player: it is for ops";
    assert_eq!(
        both(&mut rig, &mut second, &mut root, "/hop 3 player=player"),
        [vec![refused.to_owned()], vec![]]
    );
    command(&mut rig, &mut root, &mut second, "/perm grant player_2 hop");
    assert_eq!(
        one(&mut rig, &mut second, &mut root, "/hop 3 player=player"),
        refused
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/perm grant player_2 hop.others"
        ),
        format!("player_2 ({}) is now allowed test:hop.others", short_key(2))
    );
    assert_eq!(
        one(&mut rig, &mut second, &mut root, "/hop 3 player=player"),
        "player: you hopped 3 (client 1)"
    );
    // a deny of the command takes the others with it
    command(&mut rig, &mut root, &mut second, "/perm deny player_2 hop");
    assert_eq!(
        one(&mut rig, &mut second, &mut root, "/hop 3 player=player"),
        "you may not use /hop: a rule denies it to you"
    );
}

#[test]
fn a_failure_is_the_typers_to_hear_and_the_named_player_is_told_nothing() {
    let (mut rig, mut root, mut second) = hopping();
    assert_eq!(
        both(&mut rig, &mut root, &mut second, "/hop 10 player=player_2"),
        [vec!["player_2: too high".to_owned()], vec![]]
    );
}

#[test]
fn a_player_who_is_not_here_and_a_command_that_takes_none_are_refused() {
    let (mut rig, mut root, mut second) = hopping();
    assert_eq!(
        one(&mut rig, &mut root, &mut second, "/hop player=nobody"),
        "there is no player nobody here: name one who is connected, or give their key"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/hop player={}", key_of(9))
        ),
        format!(
            "there is no player {} here: name one who is connected, or give their key",
            key_of(9)
        )
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/hop player=player player=player_2"
        ),
        "usage: /hop [HEIGHT]; PLAYER is given twice"
    );
    // `/level` alone takes none, though `/level go` does
    assert_eq!(
        one(&mut rig, &mut root, &mut second, "/level player=player_2"),
        "usage: /level, /level go NAME; there is no argument PLAYER"
    );
    // a command with no such thing keeps the word as a word
    assert_eq!(
        one(&mut rig, &mut root, &mut second, "/word player=player_2"),
        "player=player_2"
    );
}

#[test]
fn a_value_a_hole_gives_is_never_taken_for_the_name_of_a_player() {
    let (mut rig, mut root, mut second) = hopping();
    // text that came from elsewhere cannot turn a command on somebody
    assert_eq!(
        both(&mut rig, &mut root, &mut second, "/hop {>'player=player_2'}"),
        [
            vec![
                "usage: /hop [HEIGHT]; HEIGHT must be a whole number, and hole 1 (at character 6) gave text (1 hole before it already ran and is not undone)"
                    .to_owned()
            ],
            vec![]
        ]
    );
    // a hole after a typed `player=` is the one who typed it saying who
    assert_eq!(
        both(
            &mut rig,
            &mut root,
            &mut second,
            "/hop player={>'player_2'}"
        )[0],
        ["player_2: you hopped 1 (client 2)"]
    );
}

#[test]
fn code_names_a_player_with_a_keyword() {
    let (mut rig, mut root, mut second) = hopping();
    quietly(
        &mut rig,
        &mut root,
        ">them = server.players.get_by_nickname('player_2')",
    );
    assert_eq!(
        both(
            &mut rig,
            &mut root,
            &mut second,
            ">r = commands.hop(5, player=them)"
        ),
        [
            vec!["player_2: you hopped 5 (client 2)".to_owned()],
            vec![
                "you hopped 5 (client 2)".to_owned(),
                "that was player, with /hop".to_owned()
            ],
        ]
    );
    assert_eq!(
        one(&mut rig, &mut root, &mut second, ">r.message"),
        "'player_2: you hopped 5 (client 2)'"
    );
    // a word that only looks like it is a word
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            ">commands.hop('player=player_2').reason"
        ),
        "'engine:bad_arguments'"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            ">commands.word(player=them).reason"
        ),
        "'engine:bad_arguments'"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            ">get_calling_player().may('hop.others')"
        ),
        "True"
    );
}

#[test]
fn the_console_names_a_player_and_needs_to() {
    let (mut rig, _root, mut second) = hopping();
    assert_eq!(
        rig.server.run_console_command("hop 2 player=player_2"),
        ["player_2: you hopped 2 (client 2)"]
    );
    rig.server.step();
    assert_eq!(
        second.replies(),
        ["you hopped 2 (client 2)", "that was the console, with /hop"]
    );
    assert_eq!(
        rig.server.run_console_command("hop 2"),
        ["/hop needs a player: the console is not one"]
    );
}

#[test]
fn a_mark_of_the_command_alone_reaches_nobody_but_the_caller() {
    let (mut rig, mut root, mut second) = hopping();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "shove",
        "def shove():\n    r = commands.hop(2, player=server.players.get_by_nickname('player'))\n    return r.message",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark shove hop",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner shove",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            &mut root,
            "/shared_function call shove"
        ),
        "you may not use /hop on another player: the mark of shove does not cover it"
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark shove hop hop.others",
    );
    assert_eq!(
        said_first(
            &mut rig,
            &mut second,
            &mut root,
            "/shared_function call shove"
        ),
        "player: you hopped 2 (client 1)"
    );
}

fn said_first(rig: &mut Rig, client: &mut Client, other: &mut Client, line: &str) -> String {
    command(rig, client, other, line)
        .into_iter()
        .next()
        .unwrap()
}

#[test]
fn help_says_which_commands_can_name_a_player() {
    let (mut rig, mut root, mut second) = hopping();
    assert_eq!(
        command(&mut rig, &mut root, &mut second, "/help hop"),
        [
            "/hop [HEIGHT]: hops",
            "add player=NAME to /hop to do it to another player (permission hop.others)"
        ]
    );
    assert_eq!(
        command(&mut rig, &mut second, &mut root, "/help hop"),
        ["/hop [HEIGHT]: hops"],
        "not said to one who may not"
    );
}

#[test]
fn everything_below_a_command_in_a_mark_does_not_reach_another_player() {
    let (mut rig, mut root, mut second) = hopping();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "send",
        "def send():\n    r = commands.level.go('moon', player=server.players.get_by_nickname('player'))\n    return r.message",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark send level.go level.*",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner send",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut second,
            &mut root,
            "/shared_function call send"
        ),
        "you may not use /level go on another player: the mark of send does not cover it"
    );
}
