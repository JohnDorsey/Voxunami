//! `/perm`, the host's own command for who may use what (scripting-spec.md 7.8 and 7.9; phase 4a has the ops, the setup code
//! and no more).

use protocol::{ClientId, PlayerKey};
use server::ServerWorld;

use crate::command::{Argument, Arguments, CommandClass, CommandSpec, DefaultAccess};
use crate::permission::{Actor, EVERYONE, OPS, Permissions, short};

pub(crate) const PERM_COMMAND: &str = "perm";

/// The tree. `with_become_root` is false for a list of commands where there is no code to give: the subcommand is accepted
/// all the same, and answers that there is none.
pub(crate) fn spec(with_become_root: bool) -> CommandSpec {
    let group = || Argument::word("group");
    let player = || Argument::word("player");
    let mut perm = CommandSpec::new(PERM_COMMAND, "says what you may use")
        .class(CommandClass::Permission)
        .runs_alone();
    if with_become_root {
        perm = perm.subcommand(
            CommandSpec::new(
                "become_root",
                "makes you root, with the code the server printed on its console",
            )
            .argument(Argument::word("code")),
        );
    }
    perm.subcommand(
        CommandSpec::new("group", "says and changes who is in a group")
            .default_access(DefaultAccess::Nobody)
            .subcommand(
                CommandSpec::new(
                    "add",
                    "puts a player in a group: a connected player's nickname, or anyone's key",
                )
                .argument(group())
                .argument(player()),
            )
            .subcommand(
                CommandSpec::new("remove", "takes a player out of a group")
                    .argument(group())
                    .argument(player()),
            )
            .subcommand(CommandSpec::new("members", "says who is in a group").argument(group())),
    )
}

/// Runs a call that has been allowed. The lines are for whoever called.
pub(crate) fn run(
    permissions: &mut Permissions,
    actor: &Actor,
    arguments: &Arguments<'_>,
    world: &mut ServerWorld,
) -> Result<Vec<String>, String> {
    let said = match arguments.subcommand() {
        [] => match actor {
            Actor::Console => "you are the console: you may use everything".to_owned(),
            _ if permissions.is_root(actor) => "you are root: you may use everything".to_owned(),
            Actor::Player { key, .. } if permissions.is_op(key) => "you are an op".to_owned(),
            Actor::Player { .. } => "you may use what everyone may".to_owned(),
        },
        ["become_root"] => {
            let now = world.tick();
            permissions.become_root(actor, arguments.word(0), now)?;
            "you are root now: you may use everything".to_owned()
        }
        ["group", "members"] => {
            check_group(arguments.word(0))?;
            members(permissions, world)
        }
        ["group", change] => {
            check_group(arguments.word(0))?;
            let op = *change == "add";
            let (key, client) = find_player(world, arguments.word(1))?;
            let name = named(world, &key, client, false);
            let word = if op { "now" } else { "no longer" };
            let kept = permissions.set_op(key, op);
            if kept == Ok(false) {
                format!(
                    "{name} is {}",
                    if op { "an op already" } else { "not an op" }
                )
            } else {
                // the player is told, unless they did it themselves
                let own = matches!(actor, Actor::Player { key: caller, .. } if *caller == key);
                if let Some(client) = client
                    && !own
                {
                    world.reply(client, &format!("you are {word} an op"));
                }
                if let Err(error) = kept {
                    return Err(format!(
                        "{name} is {word} an op until the server stops, but the list of ops could not be written: {error}"
                    ));
                }
                format!("{name} is {word} an op")
            }
        }
        other => unreachable!("/perm has no subcommand {other:?}"),
    };
    Ok(vec![said])
}

fn check_group(group: &str) -> Result<(), String> {
    match group {
        OPS => Ok(()),
        EVERYONE => Err("every player is in everyone: it cannot be changed".to_owned()),
        other => Err(format!("there is no group {other}; there is {OPS}")),
    }
}

/// A player as typed: the whole key, or the nickname of one who is connected (without regard to case, as nicknames are told
/// apart).
fn find_player(world: &ServerWorld, typed: &str) -> Result<(PlayerKey, Option<ClientId>), String> {
    let by_key = typed.parse::<PlayerKey>().ok();
    let client = world.clients().find(|&client| match by_key {
        Some(key) => world.player_key(client) == Some(key),
        None => world
            .nickname(client)
            .is_some_and(|nickname| nickname.as_str().eq_ignore_ascii_case(typed)),
    });
    let key = by_key.or_else(|| client.and_then(|client| world.player_key(client)));
    key.map(|key| (key, client)).ok_or_else(|| {
        format!("there is no player {typed} here: name one who is connected, or give their key")
    })
}

/// A key as a person reads it: the nickname and the start of the key for one who is connected; otherwise the start of the
/// key, or all of it where it may have to be copied.
fn named(
    world: &ServerWorld,
    key: &PlayerKey,
    client: Option<ClientId>,
    whole_key_if_away: bool,
) -> String {
    match client.and_then(|client| world.nickname(client)) {
        Some(nickname) => format!("{nickname} ({})", short(key)),
        None if whole_key_if_away => key.to_string(),
        None => short(key),
    }
}

fn members(permissions: &Permissions, world: &ServerWorld) -> String {
    let members: Vec<String> = permissions
        .ops()
        .map(|key| {
            let client = world
                .clients()
                .find(|&client| world.player_key(client).as_ref() == Some(key));
            named(world, key, client, true)
        })
        .collect();
    if members.is_empty() {
        "there are no ops".to_owned()
    } else {
        format!("the ops: {}", members.join(", "))
    }
}
