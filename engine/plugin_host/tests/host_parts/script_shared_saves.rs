//! Shared variables after the server stops, and a session that holds one after a sign-off
//! (`docs/specs/scripting-sharing-review.md` V1 and V10).

use super::script_saves::{fresh, quietly, restarted, run, sign_off, sign_on, started};
use super::*;

const SECTION: &str = "engine:shared_variables";

fn shared_section(rig: &mut Rig) -> Option<Section> {
    rig.save_sections()
        .into_iter()
        .find(|section| section.identifier == id(SECTION))
}

#[test]
fn variables_their_values_and_grants_are_there_after_the_server_stops() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = second.replies();
    quietly(
        &mut rig,
        &mut root,
        ">x = server.shared_variables.create('state', {'n': [1, 2], 'deep': ({3}, b'z')})",
    );
    run(
        &mut rig,
        &mut root,
        "/shared_variable grant player_2 read state",
    );
    run(
        &mut rig,
        &mut root,
        "/shared_variable grant everyone write state",
    );
    run(
        &mut rig,
        &mut root,
        "/shared_variable revoke everyone write state",
    );
    assert_eq!(
        rig.server
            .run_console_command(">x = server.shared_variables.create('log', [])"),
        Vec::<String>::new()
    );
    let rules = run(&mut rig, &mut root, "/shared_variable rules state");

    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = second.replies();
    assert_eq!(
        run(
            &mut rig,
            &mut second,
            ">server.shared_variables.get_by_name('state').get()"
        ),
        ["{'n': [1, 2], 'deep': ({3}, b'z')}"]
    );
    // (the nickname of one who is not here is not known, so ask with both signed on, as before)
    assert_eq!(
        run(&mut rig, &mut root, "/shared_variable rules state"),
        rules
    );
    assert_eq!(
        rig.server.run_console_command(
            ">server.shared_variables.get_by_name('log').owner == CONSOLE_PLAYER"
        ),
        ["True"]
    );
}

#[test]
fn a_session_that_holds_a_shared_variable_still_holds_it_after_signing_off() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 5)",
    );
    quietly(
        &mut rig,
        &mut root,
        ">all_of_them = server.shared_variables",
    );
    sign_off(&mut rig, root);
    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    // nothing is said to have been lost
    assert_eq!(run(&mut rig, &mut root, ">score.get()"), ["5"]);
    // its owner is the player they are, asked of the game now (it is not asked of the game while the record is put back)
    assert_eq!(
        run(&mut rig, &mut root, ">score.owner == get_calling_player()"),
        ["True"]
    );
    assert_eq!(
        run(&mut rig, &mut root, ">score.owner.nickname"),
        run(&mut rig, &mut root, ">get_calling_player().nickname")
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">all_of_them.get_by_name('score') == score"
        ),
        ["True"]
    );
}

#[test]
fn the_owner_of_a_variable_is_a_player_whether_or_not_they_are_here_and_after_a_restart() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    run(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = second.replies();
    quietly(
        &mut rig,
        &mut second,
        ">theirs = server.shared_variables.create('theirs', 1)",
    );
    let key = run(&mut rig, &mut second, ">get_calling_player().key");
    quietly(
        &mut rig,
        &mut root,
        ">held = server.shared_variables.get_by_name('theirs')",
    );
    assert_eq!(
        run(&mut rig, &mut root, ">held.owner.key"),
        key,
        "while the owner is here"
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">held.owner == server.players.get_by_nickname('player_2')"
        ),
        ["True"]
    );
    sign_off(&mut rig, second);
    sign_off(&mut rig, root);
    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    // the owner is away: their key is still known, and what is asked of them says they are not here
    assert_eq!(run(&mut rig, &mut root, ">held.owner.key"), key);
    assert_eq!(
        run(&mut rig, &mut root, ">held.owner.nickname"),
        ["LookupError: that player is not here"]
    );
    let mut second = sign_on(&mut rig, 2);
    let _ = second.replies();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">held.owner == server.players.get_by_nickname('player_2')"
        ),
        ["True"]
    );
}

#[test]
fn the_variable_the_console_made_and_held_has_the_console_as_its_owner_after_a_restart() {
    let mut rig = fresh();
    rig.server
        .run_console_command(">held = server.shared_variables.create('held', 1)");
    let mut rig = restarted(rig);
    assert_eq!(
        rig.server
            .run_console_command(">held.owner == CONSOLE_PLAYER"),
        ["True"]
    );
}

#[test]
fn what_a_session_held_is_not_the_one_made_anew_under_the_same_name() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(
        &mut rig,
        &mut root,
        ">old = server.shared_variables.create('n', 1)",
    );
    quietly(&mut rig, &mut root, ">old.delete()");
    sign_off(&mut rig, root);
    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    quietly(
        &mut rig,
        &mut root,
        ">new = server.shared_variables.create('n', 2)",
    );
    assert_eq!(
        run(&mut rig, &mut root, ">old.get()"),
        ["LookupError: that shared variable n is not there any more"]
    );
}

#[test]
fn a_scripts_own_class_of_that_name_is_not_taken_for_one() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(&mut rig, &mut root, ">class SharedVariable:\n    pass");
    quietly(&mut rig, &mut root, ">mine = SharedVariable()");
    sign_off(&mut rig, root);
    let mut root = sign_on(&mut rig, 1);
    assert_eq!(
        run(&mut rig, &mut root, ">1"),
        ["not saved from last time: `mine` (SharedVariable)", "1"]
    );
}

#[test]
fn only_a_world_that_was_given_shared_variables_holds_a_section_of_them() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    quietly(
        &mut rig,
        &mut root,
        ">x = server.shared_variables.get_all()",
    );
    assert_eq!(shared_section(&mut rig), None);
    quietly(
        &mut rig,
        &mut root,
        ">x = server.shared_variables.create('a', 'zebra-crossing')",
    );
    let section = shared_section(&mut rig).expect("a variable is saved");
    assert_eq!(section.version, 1);
    assert_eq!(shared_section(&mut rig), Some(section.clone()));
    // no part of what a client that joins is sent of the world
    let described = rig.server.world().describe(&game().registries()).unwrap();
    for sent in world_storage::container::read_container(&described).unwrap() {
        assert_ne!(sent.identifier, id(SECTION));
    }
    // once there, it is written even with nothing in it
    quietly(
        &mut rig,
        &mut root,
        ">server.shared_variables.get_by_name('a').delete()",
    );
    let emptied = shared_section(&mut rig).expect("the section stays");
    assert!(emptied.payload.len() < section.payload.len());
}

const CANNOT_BE_READ: &str = "the shared variables of this world are in a form this server cannot read: they are left as they are";

#[test]
fn a_section_this_build_cannot_read_is_kept_as_it_is_and_nothing_is_shared() {
    let broken = |version, payload: Vec<u8>| Section {
        identifier: id(SECTION),
        version,
        payload,
    };
    for old in [
        broken(2, vec![0, 0]),
        broken(1, vec![9, 9, 9]),
        broken(1, vec![]),
    ] {
        let mut world = sample_world(&game());
        world.set_opaque_section(old.clone());
        let mut rig = started(world);
        assert_eq!(
            rig.server
                .run_console_command(">server.shared_variables.create('a', 1)"),
            [format!("RuntimeError: {CANNOT_BE_READ}")]
        );
        assert_eq!(
            rig.server.run_console_command("/shared_variable list"),
            [CANNOT_BE_READ]
        );
        assert_eq!(shared_section(&mut rig), Some(old));
    }
}

#[test]
fn a_reference_in_a_variable_is_there_after_the_server_stops_and_names_the_same_players() {
    let mut rig = fresh();
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    let _ = second.replies();
    quietly(
        &mut rig,
        &mut root,
        ">v = server.shared_variables.create('friends', [server.players.get_by_nickname('player_2'), get_calling_player()])",
    );
    let mut rig = restarted(rig);
    let mut root = sign_on(&mut rig, 1);
    let mut second = sign_on(&mut rig, 2);
    let _ = second.replies();
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">[p.nickname for p in server.shared_variables.get_by_name('friends').get()]"
        ),
        ["['player_2', 'player']"]
    );
    assert_eq!(
        run(
            &mut rig,
            &mut root,
            ">server.shared_variables.get_by_name('friends').get()[0] == server.players.get_by_nickname('player_2')"
        ),
        ["True"]
    );
}
