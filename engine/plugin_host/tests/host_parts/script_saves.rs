//! What code leaves behind: a session's variables and definitions after a sign-off and after the server stops
//! (scripting-spec.md section 9.3, "As built (phase 6)").
//!
//! The first player is root; the others are nobody in particular.

use super::*;

const SECTION: &str = "engine:scripts";

#[test]
fn running_commands_leaves_nothing_of_the_preludes_own_in_the_record() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    run(&mut rig, &mut root, ">commands.build()");
    run(&mut rig, &mut root, ">commands.rule.tides()");
    quietly(&mut rig, &mut root, ">x = 1");
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(run(&mut rig, &mut root, ">x"), ["1"]);
}

pub(super) fn started(world: world_storage::WorldData) -> Rig {
    build_in(
        world,
        |_, _| vec![plugin_with_access()],
        Roots::of([key_of(1)]),
    )
    .unwrap()
}

pub(super) fn fresh() -> Rig {
    started(sample_world(&game()))
}

/// The server stops, and starts again from the world it left.
pub(super) fn restarted(rig: Rig) -> Rig {
    started(rig.server.into_world())
}

/// The player of `identity` signs on.
pub(super) fn sign_on(rig: &mut Rig, identity: u8) -> Client {
    let mut client = Client {
        connection: rig.connector.connect().unwrap(),
    };
    log_in(
        &mut rig.server,
        &mut client.connection,
        &id("test_game:game"),
        identity,
    );
    rig.server.step();
    let _ = client.replies();
    client
}

pub(super) fn sign_off(rig: &mut Rig, client: Client) {
    drop(client);
    rig.server.step();
    rig.server.step();
}

pub(super) fn run(rig: &mut Rig, client: &mut Client, line: &str) -> Vec<String> {
    say(rig, client, line)
}

pub(super) fn quietly(rig: &mut Rig, client: &mut Client, line: &str) {
    assert_eq!(run(rig, client, line), Vec::<String>::new(), "{line}");
}

fn script_section(rig: &mut Rig) -> Option<Section> {
    rig.save_sections()
        .into_iter()
        .find(|section| section.identifier == id(SECTION))
}

#[test]
fn what_a_player_defined_is_there_after_signing_off_and_on() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(&mut rig, &mut root, ">x = 5");
    quietly(&mut rig, &mut root, ">def double():\n    return x * 2");
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(run(&mut rig, &mut root, ">double()"), ["10"]);
}

#[test]
fn what_players_and_the_console_defined_is_there_after_the_server_stops() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = second.replies();
    quietly(&mut rig, &mut root, ">x = 'root'");
    quietly(&mut rig, &mut second, ">x = 'second'");
    assert_eq!(
        rig.server.run_console_command(">x = 'console'"),
        Vec::<String>::new()
    );
    // one has signed off and one is still on when it stops
    sign_off(&mut rig, second);

    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    assert_eq!(rig.server.run_console_command(">x"), ["'console'"]);
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = second.replies();
    assert_eq!(run(&mut rig, &mut root, ">x"), ["'root'"]);
    assert_eq!(run(&mut rig, &mut second, ">x"), ["'second'"]);
}

#[test]
fn what_was_not_run_since_the_start_is_still_there_after_the_next() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(&mut rig, &mut root, ">x = 5");
    let mut rig = restarted(restarted(rig));
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(run(&mut rig, &mut root, ">x"), ["5"]);
}

#[test]
fn what_could_not_be_saved_is_said_at_the_first_code_afterwards() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(&mut rig, &mut root, ">quick = lambda: 1");
    quietly(&mut rig, &mut root, ">go = commands.rule.tides");
    quietly(&mut rig, &mut root, ">x = 1");
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(
        run(&mut rig, &mut root, ">x"),
        [
            "not saved from last time: `quick` (function), `go` (command)",
            "1"
        ]
    );
    assert_eq!(run(&mut rig, &mut root, ">x"), ["1"]);
}

#[test]
fn a_definition_that_cannot_be_brought_back_is_said_and_stays_saved() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(
        &mut rig,
        &mut root,
        ">def f(who=get_calling_player()):\n    return 1",
    );
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    let said = run(&mut rig, &mut root, ">2");
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].starts_with("`f` could not be brought back, and stays saved: RuntimeError"),
        "{said:?}"
    );
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(run(&mut rig, &mut root, ">2"), said);
}

#[test]
fn what_is_too_large_to_save_is_said_when_it_first_is() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(
        run(&mut rig, &mut root, ">big = 'x' * 300_000"),
        ["too large to be saved: `big` lasts only until you sign off"]
    );
    assert_eq!(run(&mut rig, &mut root, ">1"), ["1"]);
    assert_eq!(
        rig.server.run_console_command(">big = 'x' * 300_000"),
        ["too large to be saved: `big` lasts only until the server stops"]
    );
}

#[test]
fn only_a_world_that_was_given_scripts_holds_a_section_of_them() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    run(&mut rig, &mut root, "/perm");
    assert_eq!(script_section(&mut rig), None);
    quietly(&mut rig, &mut root, ">x = 5");
    let section = script_section(&mut rig).expect("the live session is saved");
    assert_eq!(section.version, 1);
    // saving again, and saving after signing off, writes the same
    assert_eq!(script_section(&mut rig), Some(section.clone()));
    sign_off(&mut rig, root);
    assert_eq!(script_section(&mut rig), Some(section));
}

#[test]
fn what_players_saved_is_no_part_of_the_world_a_client_is_sent() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(&mut rig, &mut root, ">kept = 'zebra-crossing'");
    let section = script_section(&mut rig).expect("the session is saved");
    let secret = b"zebra-crossing";
    assert!(
        section
            .payload
            .windows(secret.len())
            .any(|window| window == secret)
    );
    // what a client that joins is sent of the world
    let described = rig.server.world().describe(&game().registries()).unwrap();
    let sections = world_storage::container::read_container(&described).unwrap();
    assert!(!sections.is_empty());
    for section in sections {
        assert_ne!(section.identifier, id(SECTION));
        assert!(
            !section
                .payload
                .windows(secret.len())
                .any(|window| window == secret)
        );
    }
}

/// The bytes of a section holding `records`: for each, whose it is (nobody: the console) and its record.
fn section_of(records: &[(Option<u8>, &[u8])], version: u32) -> Section {
    let mut writer = ByteWriter::new();
    writer.write_varint(records.len() as u64);
    for (player, record) in records {
        match player {
            None => writer.write_u8(0),
            Some(identity) => {
                writer.write_u8(1);
                writer.write_raw(key_of(*identity).bytes());
            }
        }
        writer.write_bytes(record);
    }
    Section {
        identifier: id(SECTION),
        version,
        payload: writer.into_bytes(),
    }
}

const FROM_ANOTHER_VERSION: &str = "your saved script is in a form this server cannot read: it is left as it is, and nothing you define now will be saved";

#[test]
fn a_record_this_build_cannot_read_is_kept_as_it_is() {
    let strange: &[u8] = &[200, 1, 2, 3];
    let old = section_of(&[(Some(1), strange)], 1);
    let mut world = sample_world(&game());
    world.set_opaque_section(old.clone());
    let mut rig = started(world);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(script_section(&mut rig), Some(old.clone()));
    assert_eq!(
        run(&mut rig, &mut root, ">x = 1\nx"),
        [FROM_ANOTHER_VERSION, "1"]
    );
    // not written over while the session that could not begin with it is on, nor when it ends
    assert_eq!(script_section(&mut rig), Some(old.clone()));
    // said once a session, and the console's own is saved beside it
    assert_eq!(run(&mut rig, &mut root, ">x"), ["1"]);
    sign_off(&mut rig, root);
    assert_eq!(script_section(&mut rig), Some(old));
    rig.server.run_console_command(">y = 2");
    let both = script_section(&mut rig).unwrap();
    assert!(
        both.payload
            .windows(strange.len())
            .any(|window| window == strange)
    );
    let mut rig = restarted(rig);
    assert_eq!(rig.server.run_console_command(">y"), ["2"]);
}

#[test]
fn a_section_this_build_cannot_read_is_kept_as_it_is() {
    let newer = section_of(&[(None, &[1, 0, 0])], 2);
    let broken = Section {
        identifier: id(SECTION),
        version: 1,
        payload: vec![9, 9, 9],
    };
    let twice = section_of(&[(None, &[1, 0, 0]), (None, &[1, 0, 0])], 1);
    for old in [newer, broken, twice] {
        let mut world = sample_world(&game());
        world.set_opaque_section(old.clone());
        let mut rig = started(world);
        assert_eq!(
            rig.server.run_console_command(">1"),
            [FROM_ANOTHER_VERSION, "1"]
        );
        assert_eq!(script_section(&mut rig), Some(old));
    }
}

#[test]
fn a_reference_to_a_player_or_to_a_list_of_them_is_saved_and_comes_back_a_handle() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    let _ = second.replies();
    quietly(
        &mut rig,
        &mut root,
        ">friend = server.players.get_by_nickname('player_2')",
    );
    quietly(
        &mut rig,
        &mut root,
        ">team = [get_calling_player(), friend]",
    );
    quietly(&mut rig, &mut root, ">x = 1");
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    // nothing is said to be lost, and what came back asks the game for what it is now
    assert_eq!(run(&mut rig, &mut root, ">x"), ["1"]);
    assert_eq!(run(&mut rig, &mut root, ">friend.nickname"), ["'player_2'"]);
    assert_eq!(
        run(&mut rig, &mut root, ">[p.nickname for p in team]"),
        ["['player', 'player_2']"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">friend == server.players.get_by_nickname('player_2')"
        ),
        ["True"]
    );
}

#[test]
fn a_reference_survives_the_server_stopping_and_to_one_who_is_away_it_says_so() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    let _ = second.replies();
    quietly(
        &mut rig,
        &mut root,
        ">friend = server.players.get_by_nickname('player_2')",
    );
    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(
        run(&mut rig, &mut root, ">friend.nickname"),
        ["LookupError: that player is not here"]
    );
    let mut second = sign_on(&mut rig, 2);
    let _ = second.replies();
    assert_eq!(run(&mut rig, &mut root, ">friend.nickname"), ["'player_2'"]);
}
