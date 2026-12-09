//! Which of Cave's commands fail, so that a line with one in a hole stops there (scripting-spec.md, S12).
//!
//! The rule: a command fails when it did not do what was asked and what was asked is not already so. A command that changed
//! nothing because the world is as asked already succeeded.

mod common;

use common::{Player, Rig};

fn reply_to(rig: &mut Rig, player: &mut Player, command: &str) -> Vec<String> {
    player.send_command(command);
    rig.step();
    rig.step();
    rig.settle(&mut [player]);
    player.take_command_replies()
}

fn joined() -> (Rig, Player) {
    let mut rig = Rig::new();
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.take_command_replies();
    (rig, player)
}

/// Runs `command` as the hole of `/help {command}`. A command that failed stops the line there, and the answer names the hole;
/// after one that succeeded, `/help` is run with the hole's value (the word `None`, which no command is called).
fn failed(rig: &mut Rig, player: &mut Player, command: &str) -> Option<String> {
    let replies = reply_to(rig, player, &format!("/help {{{command}}}"));
    let last = replies.last().expect("a line is answered");
    if let Some(message) = last.strip_prefix("hole 1 (at character 7): ") {
        assert_eq!(replies.len(), 1, "a failure is said once: {replies:?}");
        Some(message.to_owned())
    } else {
        assert!(
            last.starts_with("there is no command None"),
            "{command}: neither a failure of the hole nor the outer command: {replies:?}"
        );
        None
    }
}

#[test]
fn a_command_that_cannot_do_what_was_asked_fails_and_says_why() {
    let (mut rig, mut player) = joined();
    for (command, why) in [
        ("/nonsense", "unknown command; try "),
        ("/help nosuch", "there is no command nosuch"),
        ("/help tp more", "/help [COMMAND]: "),
        ("/level go nowhere", ""),
        ("/light multiscale 5", "usage: /light multiscale "),
        ("/tp 1 2", "usage: /tp, "),
        ("/tp 1 2 three", "usage: /tp X Y Z; Z must be a number"),
        ("/tp 1e37 0 0", "that is outside the world"),
        ("/tp nowhere:place", "there is no place nowhere:place"),
        ("/ship create", ""),
        ("/ship push 0 1 0", "no ship is near"),
        ("/ship hold on", "no ship is near"),
        ("/ship undock", "no ship is near"),
        ("/ship vanish on", "no ship is near"),
        ("/ship buckle", "stand on a ship to buckle to it"),
        ("/ship pilot", "stand on a ship to pilot it"),
        ("/ship sit", "you are not looking at a command seat"),
        ("/ship distance -1", "usage: /ship distance"),
        ("/joint lock", "nothing is coupled within "),
        ("/joint unlock", "nothing is locked within "),
        ("/joint mobilize", "nothing is immobilized within "),
        ("/joint immobilize", "nothing is coupled within "),
        (
            "/joint immobilize -1",
            "usage: /joint immobilize [SECONDS]; ",
        ),
        ("/joint decouple", "nothing is coupled within "),
    ] {
        let message = failed(&mut rig, &mut player, command)
            .unwrap_or_else(|| panic!("{command} did not fail"));
        assert!(message.starts_with(why), "{command}: {message}");
    }
}

#[test]
fn a_command_that_did_what_was_asked_or_found_it_done_succeeds() {
    let (mut rig, mut player) = joined();
    let level = reply_to(&mut rig, &mut player, "/level")[0]
        .strip_prefix("you are in ")
        .expect("/level says where the player is")
        .to_owned();
    for command in [
        "/help".to_owned(),
        "/help ship".to_owned(),
        "/fly".to_owned(),
        "/thrusters".to_owned(),
        "/gamemode".to_owned(),
        "/gamemode survival".to_owned(),
        "/gamemode survival".to_owned(),
        "/light".to_owned(),
        "/light classic".to_owned(),
        "/light classic".to_owned(),
        "/level".to_owned(),
        "/level list".to_owned(),
        format!("/level go {level}"),
        "/tp".to_owned(),
        "/tp 20.5 120 3.5".to_owned(),
        "/ship unbuckle".to_owned(),
        "/ship distance".to_owned(),
    ] {
        assert_eq!(
            failed(&mut rig, &mut player, &command),
            None,
            "{command} failed"
        );
    }
}
