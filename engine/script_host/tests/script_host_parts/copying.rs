//! What a run may copy between itself and the game ([`ScriptLimits::copied_bytes_per_run`]): the arguments it gives and
//! the answers it gets. Copying is work the step budget does not see.
//!
//! A value counts 16 bytes, and so does each value in it, besides the bytes of its texts ([`KeptValue::room`]).

use super::*;

/// A session that may copy `bytes` in a run, whose function `_put` takes data.
fn copying(bytes: usize) -> Fixture {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::new(ScriptLimits {
        copied_bytes_per_run: bytes,
        ..ScriptLimits::default()
    })
    .giving_data_to(&["_put"]);
    fixture
}

fn text_of(bytes: usize) -> KeptValue {
    KeptValue::Text("x".repeat(bytes))
}

/// The calls that reached the game.
fn calls(fixture: &Fixture) -> Vec<&str> {
    let asked = fixture.world.asked.iter().map(String::as_str);
    asked.filter(|asked| asked.starts_with("call ")).collect()
}

/// The failure of a line that copied too much.
#[track_caller]
fn too_much(fixture: &mut Fixture, code: &str) -> String {
    let (kind, message) = fixture.failure(code);
    assert_eq!(kind, FailureKind::TooMuchCopied, "{code}: {message}");
    message
}

#[test]
fn a_run_may_copy_four_mebibytes() {
    assert_eq!(
        ScriptLimits::default().copied_bytes_per_run,
        4 * 1024 * 1024
    );
}

#[test]
fn what_is_given_to_the_game_counts_and_what_does_not_fit_does_not_reach_it() {
    // (a call that gives nothing back copies nothing on the way out)
    let mut fixture = copying(516);
    assert_eq!(fixture.value("_put('x' * 500)"), "None");
    assert_eq!(fixture.world.stored, Some(text_of(500)));

    let mut fixture_one_short = copying(515);
    let message = too_much(&mut fixture_one_short, "_put('x' * 500)");
    assert!(
        message.contains("more than 515 bytes between the script and the game"),
        "{message}"
    );
    assert_eq!(fixture_one_short.world.stored, None);
    assert!(calls(&fixture_one_short).is_empty());
}

#[test]
fn what_the_game_answers_counts() {
    for (limit, fits) in [(516, true), (515, false)] {
        let mut fixture = copying(limit);
        fixture.world.stored = Some(text_of(500));
        if fits {
            assert_eq!(fixture.value("len(_take())"), "500");
        } else {
            too_much(&mut fixture, "len(_take())");
        }
    }
}

#[test]
fn a_collection_counts_as_a_record_counts_it() {
    let line = "_put({'ab': [1, 2.5]})";
    let mut measured = copying(1000);
    assert_eq!(measured.value(line), "None");
    let room = measured.world.stored.as_ref().unwrap().room();
    assert_eq!(room, 82);

    let mut fixture = copying(room);
    assert_eq!(fixture.value(line), "None");
    assert!(fixture.world.stored.is_some());
    let mut fixture = copying(room - 1);
    too_much(&mut fixture, line);
    assert_eq!(fixture.world.stored, None);

    // (given and taken back: twice the room)
    for (limit, fits) in [(2 * room, true), (2 * room - 1, false)] {
        let mut fixture = copying(limit);
        let both = format!("{line}\n_take()\nNone");
        assert_eq!(fixture.run(&both).result.is_ok(), fits, "{limit}");
    }
}

#[test]
fn bytes_wide_integers_and_names_of_keywords_count() {
    for code in [
        "_put(b'x' * 500)",
        "_put(1 << 4000)",
        "_put(value='x' * 500)",
        "_put(**{'k' * 500: 1})",
    ] {
        let mut fixture = copying(400);
        too_much(&mut fixture, code);
        assert!(calls(&fixture).is_empty(), "{code}");
    }
}

#[test]
fn a_value_held_in_several_places_is_copied_once() {
    // the list of ten, its ten places and the one place in `inner`: 12 values, and the text once
    let line = "inner = ['y' * 100]\n_put([inner] * 10)";
    let room = 12 * 16 + 100;
    let mut fixture = copying(room);
    assert_eq!(fixture.value(line), "None");
    assert!(fixture.world.stored.is_some());
    let mut fixture = copying(room - 1);
    too_much(&mut fixture, line);
}

#[test]
fn all_the_copying_of_a_run_is_added_up_and_the_next_run_starts_again() {
    let mut fixture = copying(10 * 516);
    fixture.world.stored = Some(text_of(500));
    assert_eq!(fixture.value("for i in range(10): _take()\n1"), "1");
    assert_eq!(fixture.value("for i in range(10): _take()\n2"), "2");
    fixture.world.asked.clear();
    too_much(&mut fixture, "for i in range(1000): _take()");
    // (the eleventh answer is the one that does not fit)
    assert_eq!(calls(&fixture).len(), 11);
}

#[test]
fn a_script_cannot_catch_the_end_of_its_copying_and_keeps_what_it_bound() {
    let mut fixture = copying(2000);
    fixture.world.stored = Some(text_of(500));
    too_much(
        &mut fixture,
        "count = 0\ntry:\n    while True:\n        _take()\n        count += 1\nexcept BaseException:\n    count = -1",
    );
    assert_eq!(fixture.value("count"), "3");
}

#[test]
fn an_argument_that_is_refused_for_what_it_is_was_copied_all_the_same() {
    // (the interpreter has written the value out before the game can say it is too large)
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::new(ScriptLimits::default()).giving_data_to(&["_put"]);
    fixture.run("big = [0] * 20_000");
    let tries = "tries = 0\nwhile True:\n    try:\n        _put(big)\n    except TypeError:\n        tries += 1";
    too_much(&mut fixture, tries);
    // 20,001 values of 16 bytes: thirteen fit in four mebibytes
    assert_eq!(fixture.value("tries"), "13");
    assert!(calls(&fixture).is_empty());
}

#[test]
fn arguments_for_a_function_that_takes_no_data_count_as_well() {
    let mut fixture = copying(400);
    too_much(&mut fixture, "server.players.get_by_nickname('x' * 500)");
    assert!(calls(&fixture).is_empty(), "{:?}", fixture.world.asked);
}

#[test]
fn attributes_and_the_things_of_the_game_count() {
    let mut fixture = copying(2000);
    assert_eq!(fixture.value("me.nickname"), "'Alex'");
    too_much(&mut fixture, "for i in range(200): me.nickname");
    let mut fixture = copying(20);
    too_much(&mut fixture, "server");
}

#[test]
fn what_is_copied_from_inside_the_interpreters_own_work_counts() {
    let mut fixture = copying(3 * 516);
    fixture.world.stored = Some(text_of(500));
    assert_eq!(
        fixture.value("sorted([2, 1], key=lambda n: (_take(), n)[1])"),
        "[1, 2]"
    );
    too_much(
        &mut fixture,
        "sorted(range(10), key=lambda n: (_take(), n)[1])",
    );
}

#[test]
fn an_answer_counts_all_that_it_carries() {
    // `server` is a handle of 22 (16 and its class's name), `server.players` one of 23; the answer of `all()` is a list
    // of two players, 16 and 45 each: a handle of 22 with its `key`, 3 and a text of 20. `me` is such a player, its
    // nickname a text of 20, and what it carries a list of one pair of a text of 34 and a number: 82.
    for (code, room) in [
        ("len(server.players.all())", 22 + 23 + 106),
        ("len(me.nickname)", 45 + 20),
        ("len(me.inventory)", 45 + 82),
    ] {
        let mut fixture = copying(room);
        assert!(fixture.run(code).result.is_ok(), "{code}");
        too_much(&mut copying(room - 1), code);
    }
}

#[test]
fn a_keyword_counts_as_its_name_and_its_value() {
    let code = "_put(value='x' * 500)";
    // (two places, the five bytes of the name and the text)
    let room = 2 * 16 + 5 + 500;
    // the stand-in takes no keywords, which it can say only of a call that reached it
    let (kind, message) = copying(room).failure(code);
    assert_eq!(kind, FailureKind::Raised, "{message}");
    too_much(&mut copying(room - 1), code);
}
