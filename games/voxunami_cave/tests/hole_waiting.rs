//! A line in which a command of the window holds a command of the server (`.ambient {/number}`): the window asks the server,
//! waits, and goes on with what the command gave (scripting-spec.md, S11).

mod common;

use common::{Player, Rig, SEED, VIEW_RADIUS};
use game_shell::Identity;
use game_shell::files::{open_recording, record_connection};
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use namespaced_id::NamespacedId;
use plugin_host::{Argument, CommandClass, CommandSpec, CommandValue, Plugin, Registrar};
use transport::Connection;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;
use voxunami_cave::plugins::cave_plugins;

/// `/number` replies that it counts and gives the text 30 (`.ambient` takes a word, and a number is not made into one);
/// `/refuse` fails; `/echo` replies its words.
#[derive(Debug)]
struct Givers;

impl Plugin for Givers {
    fn id(&self) -> NamespacedId {
        "test:givers".parse().unwrap()
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        registrar.command(
            CommandSpec::new("number", "gives a number").class(CommandClass::Read),
            |context, client, _| {
                context.reply(client, "counting");
                context.give(CommandValue::Text("30".to_owned()));
            },
        );
        registrar.command(
            CommandSpec::new("refuse", "fails").class(CommandClass::Read),
            |context, _, _| context.fail("no"),
        );
        registrar.command(
            CommandSpec::new("echo", "says its words")
                .class(CommandClass::Read)
                .argument(Argument::rest("words")),
            |context, client, arguments| {
                let words = arguments.rest(0).join(" ");
                context.reply(client, &words);
            },
        );
    }
}

fn rig() -> Rig {
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let mut plugins = cave_plugins(&content);
    plugins.push(Box::new(Givers));
    Rig::with_plugins(content, world, plugins)
}

fn joined(rig: &mut Rig) -> Player {
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.take_command_replies();
    player
}

/// Lets the questions of a line be asked and answered: each takes a round of the server.
fn ticks(rig: &mut Rig, player: &mut Player) -> Vec<String> {
    for _ in 0..6 {
        rig.step();
        player.advance().unwrap();
    }
    rig.settle(&mut [player]);
    player.take_command_replies()
}

fn ambient(player: &mut Player) -> String {
    player
        .client_command(".ambient")
        .expect("a line with no hole is answered at once")
}

#[test]
fn a_command_of_the_window_waits_for_the_server_and_goes_on_with_what_it_gave() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    assert_eq!(player.client_command(".ambient {/number}"), None);
    assert!(
        !ambient(&mut player).starts_with("ambient light is 30 "),
        "nothing has run before the answer"
    );
    // what the command in the hole replied comes first, then what the line says
    assert_eq!(
        ticks(&mut rig, &mut player),
        ["counting", "ambient light is now 30 of 255"]
    );
    assert!(ambient(&mut player).starts_with("ambient light is 30 "));
}

#[test]
fn a_line_of_the_server_is_sent_when_what_it_waited_for_is_done() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    player
        .send_command_line("/echo then {.ambient {/number}} and {/number}")
        .unwrap();
    // `{/number}` inside the window's hole is asked for first; the other one goes with the line and runs there, last
    assert_eq!(
        ticks(&mut rig, &mut player),
        [
            "counting",
            "counting",
            "then ambient light is now 30 of 255 and 30"
        ]
    );
}

#[test]
fn a_command_that_fails_while_a_line_waits_for_it_stops_the_line() {
    let mut rig = rig();
    let mut player = joined(&mut rig);
    let before = ambient(&mut player);
    player
        .send_command_line("/echo {.ambient 11} {.ambient {/refuse}}")
        .unwrap();
    assert_eq!(
        ticks(&mut rig, &mut player),
        ["hole 3 (at character 31): no (1 hole before it already ran and is not undone)"]
    );
    let after = ambient(&mut player);
    assert!(
        after.starts_with("ambient light is 11 "),
        "{before} then {after}"
    );
    // two lines that wait at once are each answered
    assert_eq!(player.client_command(".ambient {/number}"), None);
    assert_eq!(player.client_command(".ambient {/refuse}"), None);
    assert_eq!(
        ticks(&mut rig, &mut player),
        [
            "counting",
            "ambient light is now 30 of 255",
            "hole 1 (at character 10): no"
        ]
    );
}

#[test]
fn a_replay_shows_the_replies_and_the_failure_of_a_command_a_line_waited_for() {
    let directory = std::env::temp_dir().join(format!("voxunami_cave_hole_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("session.voxreplay");
    let mut rig = rig();
    let recorded = record_connection(rig.connector.connect().unwrap(), &path).unwrap();
    let mut player = rig.join_with(recorded, [16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.take_command_replies();
    assert_eq!(player.client_command(".ambient {/number}"), None);
    ticks(&mut rig, &mut player);
    assert_eq!(player.client_command(".ambient {/refuse}"), None);
    ticks(&mut rig, &mut player);
    drop(player);

    let connection: Box<dyn Connection> = Box::new(open_recording(&path).unwrap());
    let mut replay = Session::<_, Cave>::connect(
        connection,
        &Identity::generate(),
        "player",
        Mode::Replaying,
        VIEW_RADIUS,
        camera_at([0.0; 3], 0.0, 0.0),
        || {},
    )
    .unwrap();
    let mut said = Vec::new();
    while replay.advance_one_tick().is_ok() {
        said.extend(replay.take_command_replies());
    }
    // (what the window made of the value is the recorded player's own and is not in the recording)
    // (the rig's players are made to fly by a command when they join)
    assert_eq!(said, ["you are flying", "counting", "no"]);
    // and a replay asks nothing
    assert_eq!(
        replay.client_command(".ambient {/number}").as_deref(),
        Some("a replay cannot ask the server anything")
    );
    std::fs::remove_dir_all(&directory).unwrap();
}
