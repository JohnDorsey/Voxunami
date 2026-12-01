//! Who may use which of Cave's commands (scripting-spec.md 6 and 7): `/gamemode`, `/light` and `/tp` are for ops until an
//! administrator says otherwise, and everything else is for everyone.

mod common;

use std::time::{Duration, Instant};

use common::{Player, Rig, VIEW_RADIUS};
use game_shell::Identity;
use game_shell::host::{HostSettings, ServerThread};
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use plugin_host::Roots;
use transport::Connection;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;

/// The key of the player who is the `who`-th install, as the rig's players are.
fn key_of(who: u8) -> protocol::PlayerKey {
    Identity::from_secret([who; 32]).player_key()
}

fn say(rig: &mut Rig, player: &mut Player, line: &str) -> Vec<String> {
    player.send_command(line);
    rig.step();
    rig.step();
    rig.settle(&mut [player]);
    player.take_command_replies()
}

fn joined(rig: &mut Rig) -> Player {
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.take_command_replies();
    player
}

#[test]
fn gamemode_light_and_tp_are_refused_with_words_to_a_player_who_is_not_an_op() {
    let mut rig = Rig::with_roots(Roots::nobody());
    let mut player = joined(&mut rig);
    for (command, refused) in [
        ("/gamemode", "/gamemode"),
        ("/gamemode survival", "/gamemode survival"),
        ("/light", "/light"),
        ("/light multiscale", "/light multiscale"),
        ("/tp", "/tp"),
        ("/tp 20.5 120 3.5", "/tp"),
    ] {
        assert_eq!(
            say(&mut rig, &mut player, command),
            [format!("you may not use {refused}: it is for ops")],
            "{command}"
        );
    }
    // a refusal is a failure: a line with one in a hole stops
    assert_eq!(
        say(&mut rig, &mut player, "/help {/gamemode}"),
        ["hole 1 (at character 7): you may not use /gamemode: it is for ops"]
    );
    // everything else is for everyone
    for command in ["/fly", "/thrusters", "/level", "/ship unbuckle", "/help"] {
        let replies = say(&mut rig, &mut player, command);
        assert!(
            !replies.iter().any(|reply| reply.contains("you may not")),
            "{command}: {replies:?}"
        );
    }
    let list = say(&mut rig, &mut player, "/nonsense").remove(0);
    for hidden in ["/gamemode", "/light", "/tp", "/perm"] {
        assert!(!list.contains(hidden), "{hidden} in {list}");
    }
    assert!(list.contains("/ship ") && list.contains("/fly"), "{list}");
}

#[test]
fn root_uses_them_and_makes_another_player_an_op_who_then_may() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    let mut other = joined(&mut rig);
    assert_eq!(
        say(&mut rig, &mut root, "/gamemode"),
        ["this world is in creative mode"]
    );
    assert_eq!(
        say(&mut rig, &mut other, "/tp 20.5 120 3.5"),
        ["you may not use /tp: it is for ops"]
    );
    let added = say(&mut rig, &mut root, "/perm group add op player_2");
    assert!(added[0].ends_with(" is now an op"), "{added:?}");
    assert_eq!(
        say(&mut rig, &mut other, "/tp 20.5 120 3.5"),
        // (told that they are an op, with the replies that were waiting for them)
        ["you are now an op", "teleported to 20.5 120 3.5"]
    );
}

#[test]
fn the_console_of_a_running_server_says_who_may_what() {
    let content = CaveContent::new();
    let world = content.new_overworld_world(common::SEED);
    let host =
        ServerThread::<Cave>::start(content, world, HostSettings::local(VIEW_RADIUS)).unwrap();
    let console = host.console();
    assert_eq!(
        console.run("perm"),
        Some(vec![
            "you are the console: you may use everything".to_owned()
        ])
    );
    assert_eq!(
        console.run("/perm group members op"),
        Some(vec!["there are no ops".to_owned()])
    );
    assert_eq!(
        console.run("tp 1 2 3"),
        Some(vec![
            "/tp needs a player: the console is not one".to_owned()
        ])
    );
    host.stop().unwrap();
    assert_eq!(console.run("perm"), None, "the server has stopped");
}

#[test]
fn a_server_thread_that_is_told_nothing_of_roots_has_none() {
    let content = CaveContent::new();
    let world = content.new_overworld_world(common::SEED);
    let host =
        ServerThread::<Cave>::start(content, world, HostSettings::local(VIEW_RADIUS)).unwrap();
    let mut player = Session::<Box<dyn Connection>, Cave>::connect(
        Box::new(host.connect().unwrap()),
        &Identity::from_secret([1; 32]),
        "player",
        Mode::Playing,
        VIEW_RADIUS,
        camera_at([16.5, 110.0, 16.5], 0.0, 0.0),
        || std::thread::sleep(Duration::from_millis(1)),
    )
    .unwrap();
    player.send_command("/perm");
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut replies = Vec::new();
    while replies.is_empty() {
        assert!(Instant::now() < deadline, "no answer to /perm");
        player.advance().unwrap();
        replies = player.take_command_replies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(replies, ["you may use what everyone may"]);
    drop(player);
    host.stop().unwrap();
}

#[test]
fn builders_may_use_every_ship_command_but_push_typed_and_inside_a_line() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    let mut builder = joined(&mut rig);
    for command in [
        "/perm group create builders",
        "/perm group add builders player_2",
        "/perm deny everyone ship.*",
        // the same commands for a narrower whom, and all but one of them
        "/perm grant builders ship.*",
        "/perm deny builders ship.push",
    ] {
        let replies = say(&mut rig, &mut root, command);
        assert!(replies[0].contains(" now "), "{command}: {replies:?}");
    }
    rig.settle(&mut [&mut builder]);
    builder.take_command_replies();
    let refused = "you may not use /ship push: a rule denies it to group builders";
    assert_eq!(say(&mut rig, &mut builder, "/ship push 1 0 0"), [refused]);
    assert_eq!(
        say(&mut rig, &mut builder, "/help {/ship push 1 0 0}"),
        [format!("hole 1 (at character 7): {refused}")]
    );
    let unbuckle = say(&mut rig, &mut builder, "/ship unbuckle");
    assert!(
        !unbuckle.iter().any(|reply| reply.contains("you may not")),
        "{unbuckle:?}"
    );
    // what the game's other commands propose is as it was
    assert_eq!(
        say(&mut rig, &mut builder, "/gamemode"),
        ["you may not use /gamemode: it is for ops"]
    );
    let who = say(&mut rig, &mut root, "/perm who /ship push");
    assert!(
        who[0].starts_with("a new player may not use /ship push: everyone may not use"),
        "{who:?}"
    );
}

#[test]
fn a_deny_of_gamemode_stops_the_command_that_changes_the_mode_too() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    let mut other = joined(&mut rig);
    say(&mut rig, &mut root, "/perm group add op player_2");
    rig.settle(&mut [&mut other]);
    other.take_command_replies();
    say(&mut rig, &mut root, "/perm deny player_2 gamemode");
    assert_eq!(
        say(&mut rig, &mut other, "/gamemode survival"),
        ["you may not use /gamemode survival: a rule denies it to you"]
    );
    // (an op still, so the other op-only commands are theirs)
    assert_eq!(
        say(&mut rig, &mut other, "/tp 20.5 120 3.5"),
        ["teleported to 20.5 120 3.5"]
    );
}
