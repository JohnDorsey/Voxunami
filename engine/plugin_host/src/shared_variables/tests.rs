//! What the store of shared variables promises (`docs/specs/scripting-sharing-review.md` V2 and V5 to V9).

use std::collections::BTreeSet;

use protocol::PlayerKey;

use super::*;
use crate::permission::short;

fn key(number: u8) -> PlayerKey {
    PlayerKey::new([number; 32])
}

fn player(number: u8) -> Asker {
    Asker {
        owner: Owner::Player(key(number)),
        groups: BTreeSet::new(),
        unrestricted: false,
    }
}

fn member(number: u8, group: &str) -> Asker {
    Asker {
        groups: BTreeSet::from([group.to_owned()]),
        ..player(number)
    }
}

fn console() -> Asker {
    Asker {
        owner: Owner::Console,
        groups: BTreeSet::new(),
        unrestricted: true,
    }
}

fn root(number: u8) -> Asker {
    Asker {
        unrestricted: true,
        ..player(number)
    }
}

fn one_player(number: u8) -> Subject {
    Subject::Player(key(number))
}

fn number(value: i64) -> KeptValue {
    KeptValue::Integer(value)
}

/// A store in which player 1 owns `score`, which holds 0, and its serial.
fn with_score() -> (SharedVariables, u64) {
    let mut store = SharedVariables::default();
    let serial = store.create(&player(1), "score", number(0)).unwrap();
    (store, serial)
}

fn grant(store: &mut SharedVariables, by: &Asker, to: Subject, verb: Verb) {
    store.grant(by, "score", to, verb, None, 0).unwrap();
}

fn read(
    store: &SharedVariables,
    asker: &Asker,
    serial: u64,
    now: u64,
) -> Result<KeptValue, Refused> {
    store.read(asker, "score", serial, now).cloned()
}

fn refusal<T: std::fmt::Debug>(result: Result<T, Refused>) -> String {
    result.unwrap_err().to_string()
}

// === names ===

#[test]
fn a_name_is_lower_case_letters_digits_and_underscores_with_a_letter_first() {
    let mut store = SharedVariables::default();
    for good in ["a", "red_score", "team2", &"x".repeat(32)] {
        store.create(&player(1), good, number(1)).unwrap();
    }
    for bad in [
        "",
        "2fast",
        "_hidden",
        "Red",
        "red score",
        "red-score",
        "rouge_é",
        &"x".repeat(33),
    ] {
        let error = store.create(&player(1), bad, number(1)).unwrap_err();
        assert!(matches!(error, Refused::BadName(..)), "{bad:?}: {error:?}");
    }
}

#[test]
fn a_name_belongs_to_whoever_created_it_first() {
    let (mut store, serial) = with_score();
    assert_eq!(
        refusal(store.create(&player(2), "score", number(9))),
        "there is already a shared variable score"
    );
    assert_eq!(
        store.find("score").unwrap(),
        (serial, Owner::Player(key(1)))
    );
    assert_eq!(
        refusal(store.find("other")),
        "there is no shared variable other"
    );
}

// === who may ===

#[test]
fn the_owner_reads_and_writes_and_others_do_neither() {
    let (mut store, serial) = with_score();
    store
        .write(&player(1), "score", serial, number(5), 0)
        .unwrap();
    assert_eq!(read(&store, &player(1), serial, 0), Ok(number(5)));
    let owner = short(&key(1));
    assert_eq!(
        refusal(read(&store, &player(2), serial, 0)),
        format!("you may not read score: it is {owner}'s")
    );
    assert_eq!(
        refusal(store.write(&player(2), "score", serial, number(6), 0)),
        format!("you may not write score: it is {owner}'s")
    );
    assert_eq!(read(&store, &player(1), serial, 0), Ok(number(5)));
}

#[test]
fn root_and_the_console_may_do_anything_and_an_op_is_nobody_special() {
    let (mut store, serial) = with_score();
    assert_eq!(read(&store, &console(), serial, 0), Ok(number(0)));
    store
        .write(&root(3), "score", serial, number(2), 0)
        .unwrap();
    assert!(read(&store, &member(4, "op"), serial, 0).is_err());
    store.delete(&console(), "score", serial).unwrap();
    assert!(store.find("score").is_err());
}

#[test]
fn read_and_write_are_granted_apart() {
    let (mut store, serial) = with_score();
    grant(&mut store, &player(1), one_player(2), Verb::Write);
    store
        .write(&player(2), "score", serial, number(3), 0)
        .unwrap();
    assert!(read(&store, &player(2), serial, 0).is_err());
    grant(&mut store, &player(1), one_player(3), Verb::Read);
    assert_eq!(read(&store, &player(3), serial, 0), Ok(number(3)));
    assert!(
        store
            .write(&player(3), "score", serial, number(4), 0)
            .is_err()
    );
}

#[test]
fn a_grant_to_a_group_covers_whoever_is_in_it_when_they_ask() {
    let (mut store, serial) = with_score();
    grant(
        &mut store,
        &player(1),
        Subject::Group("red".to_owned()),
        Verb::Read,
    );
    assert!(read(&store, &member(2, "red"), serial, 0).is_ok());
    assert!(read(&store, &player(2), serial, 0).is_err());
    grant(&mut store, &player(1), Subject::Everyone, Verb::Read);
    assert!(read(&store, &player(2), serial, 0).is_ok());
}

#[test]
fn a_grant_ends_at_its_time_of_the_world() {
    let (mut store, serial) = with_score();
    store
        .grant(&player(1), "score", one_player(2), Verb::Read, Some(100), 0)
        .unwrap();
    assert!(read(&store, &player(2), serial, 99).is_ok());
    assert!(read(&store, &player(2), serial, 100).is_err());
}

#[test]
fn a_timed_grant_does_not_take_the_place_of_one_that_lasts_longer() {
    let (mut store, _) = with_score();
    grant(&mut store, &player(1), one_player(2), Verb::Read);
    let error = store
        .grant(&player(1), "score", one_player(2), Verb::Read, Some(100), 0)
        .unwrap_err();
    assert_eq!(error, Refused::LongerAlready);
    // a longer one, or one that lasts, takes the place of a shorter one
    store
        .grant(&player(1), "score", one_player(3), Verb::Read, Some(50), 0)
        .unwrap();
    store
        .grant(&player(1), "score", one_player(3), Verb::Read, Some(80), 0)
        .unwrap();
    grant(&mut store, &player(1), one_player(3), Verb::Read);
    // and an ended one is in nobody's way
    store
        .grant(&player(1), "score", one_player(4), Verb::Read, Some(10), 0)
        .unwrap();
    store
        .grant(&player(1), "score", one_player(4), Verb::Read, Some(25), 20)
        .unwrap();
}

#[test]
fn what_was_taken_away_is_said_with_who_took_it_and_when() {
    let (mut store, serial) = with_score();
    grant(&mut store, &player(1), one_player(2), Verb::Read);
    assert_eq!(
        store.revoke(
            &player(1),
            "score",
            &one_player(2),
            &Verb::OF_A_VARIABLE,
            "Alex",
            12_000
        ),
        Ok(vec![Verb::Read])
    );
    let owner = short(&key(1));
    assert_eq!(
        refusal(read(&store, &player(2), serial, 12_001)),
        format!("you may not read score: it is {owner}'s; Alex took that away (tick 12000)")
    );
    // nothing there to take is said so, and leaves no note
    assert_eq!(
        store.revoke(
            &player(1),
            "score",
            &one_player(3),
            &[Verb::Read],
            "Alex",
            12_002
        ),
        Ok(Vec::new())
    );
    assert!(!refusal(read(&store, &player(3), serial, 12_003)).contains("took"));
    // granting again takes the note away
    grant(&mut store, &player(1), one_player(2), Verb::Read);
    assert!(read(&store, &player(2), serial, 12_004).is_ok());
}

#[test]
fn the_owner_cannot_be_granted_or_lose_what_is_theirs() {
    let (mut store, _) = with_score();
    for result in [
        store.grant(&console(), "score", one_player(1), Verb::Read, None, 0),
        store
            .revoke(
                &console(),
                "score",
                &one_player(1),
                &Verb::OF_A_VARIABLE,
                "console",
                0,
            )
            .map(|_| ()),
    ] {
        assert_eq!(result, Err(Refused::TheOwners));
    }
}

#[test]
fn who_holds_share_grants_and_takes_back_what_they_hold_themselves() {
    let (mut store, serial) = with_score();
    grant(&mut store, &player(1), one_player(2), Verb::Share);
    // share alone hands on nothing but share
    assert!(matches!(
        store.grant(&player(2), "score", one_player(3), Verb::Read, None, 0),
        Err(Refused::NotYoursToGive { .. })
    ));
    grant(&mut store, &player(2), one_player(3), Verb::Share);
    grant(&mut store, &player(1), one_player(2), Verb::Read);
    grant(&mut store, &player(2), one_player(3), Verb::Read);
    assert!(read(&store, &player(3), serial, 0).is_ok());
    assert!(matches!(
        store.grant(&player(2), "score", one_player(3), Verb::Write, None, 0),
        Err(Refused::NotYoursToGive { .. })
    ));
    assert_eq!(
        store.revoke(&player(2), "score", &one_player(3), &[Verb::Read], "two", 5),
        Ok(vec![Verb::Read])
    );
    // one without share does neither, whatever else they hold
    grant(&mut store, &player(1), one_player(4), Verb::Read);
    assert!(
        store
            .grant(&player(4), "score", one_player(5), Verb::Read, None, 0)
            .is_err()
    );
    assert!(
        store
            .revoke(
                &player(4),
                "score",
                &one_player(2),
                &[Verb::Read],
                "four",
                0
            )
            .is_err()
    );
    // not even what is not held, or trying would tell who holds what
    assert!(matches!(
        store.revoke(
            &player(4),
            "score",
            &one_player(9),
            &[Verb::Read],
            "four",
            0
        ),
        Err(Refused::NotYoursToGive { .. })
    ));
}

#[test]
fn what_is_held_for_a_while_cannot_be_handed_on_for_longer() {
    let (mut store, _) = with_score();
    grant(&mut store, &player(1), one_player(2), Verb::Share);
    store
        .grant(&player(1), "score", one_player(2), Verb::Read, Some(100), 0)
        .unwrap();
    for until in [None, Some(101)] {
        assert!(
            store
                .grant(&player(2), "score", one_player(3), Verb::Read, until, 0)
                .is_err(),
            "{until:?}"
        );
    }
    store
        .grant(&player(2), "score", one_player(3), Verb::Read, Some(100), 0)
        .unwrap();
    // nor taken back when it outlasts one's own
    grant(&mut store, &player(1), one_player(4), Verb::Read);
    assert!(
        store
            .revoke(&player(2), "score", &one_player(4), &[Verb::Read], "two", 0)
            .is_err()
    );
}

#[test]
fn a_revoke_of_several_that_one_may_not_make_whole_changes_nothing() {
    let (mut store, serial) = with_score();
    grant(&mut store, &player(1), one_player(2), Verb::Share);
    grant(&mut store, &player(1), one_player(2), Verb::Read);
    grant(&mut store, &player(1), one_player(3), Verb::Read);
    grant(&mut store, &player(1), one_player(3), Verb::Write);
    assert!(
        store
            .revoke(
                &player(2),
                "score",
                &one_player(3),
                &Verb::OF_A_VARIABLE,
                "two",
                0
            )
            .is_err()
    );
    assert!(read(&store, &player(3), serial, 0).is_ok());
}

#[test]
fn only_the_owner_root_and_the_console_delete_and_a_new_one_of_the_name_is_another() {
    let (mut store, serial) = with_score();
    for verb in Verb::OF_A_VARIABLE {
        grant(&mut store, &player(1), one_player(2), verb);
    }
    let owner = short(&key(1));
    assert_eq!(
        refusal(store.delete(&player(2), "score", serial)),
        format!("you may not delete score: it is {owner}'s")
    );
    store.delete(&player(1), "score", serial).unwrap();
    let again = store.create(&player(2), "score", number(7)).unwrap();
    assert_ne!(again, serial);
    // what held the first one does not find itself holding the second
    assert_eq!(
        refusal(read(&store, &player(1), serial, 0)),
        "that shared variable score is not there any more"
    );
}

#[test]
fn one_lists_what_one_owns_or_holds_something_on() {
    let mut store = SharedVariables::default();
    store.create(&player(1), "alpha", number(1)).unwrap();
    store.create(&player(2), "beta", number(2)).unwrap();
    store.create(&player(2), "gamma", number(3)).unwrap();
    store
        .grant(&player(2), "gamma", one_player(1), Verb::Write, Some(10), 0)
        .unwrap();
    let names = |asker: &Asker, now: u64| -> Vec<String> {
        store
            .listed(asker, now)
            .map(|(name, _, _)| name.to_owned())
            .collect()
    };
    assert_eq!(names(&player(1), 0), ["alpha", "gamma"]);
    assert_eq!(names(&player(1), 10), ["alpha"]);
    assert_eq!(names(&player(3), 0), Vec::<String>::new());
    assert_eq!(names(&console(), 0), ["alpha", "beta", "gamma"]);
}

// === room ===

#[test]
fn a_variable_and_what_one_owner_keeps_have_limits_and_the_writer_is_told() {
    let mut store = SharedVariables::default();
    let large = |bytes: usize| KeptValue::Text("x".repeat(bytes));
    assert!(matches!(
        store.create(&player(1), "huge", large(VARIABLE_ROOM)),
        Err(Refused::TooLarge { .. })
    ));
    assert!(store.find("huge").is_err());
    let each = VARIABLE_ROOM - 16;
    for name in ["a", "b", "c", "d"] {
        store.create(&player(1), name, large(each)).unwrap();
    }
    assert!(matches!(
        store.create(&player(1), "e", number(0)),
        Err(Refused::OwnerFull { .. })
    ));
    // another owner has room of their own
    store.create(&player(2), "e", large(each)).unwrap();
    // writing is measured against the owner, whoever writes, and what is replaced no longer counts
    let (serial, _) = store.find("a").unwrap();
    store
        .write(&player(1), "a", serial, large(each), 0)
        .unwrap();
    store
        .grant(&player(1), "a", one_player(2), Verb::Write, None, 0)
        .unwrap();
    assert!(matches!(
        store.write(&player(2), "a", serial, large(each + 1), 0),
        Err(Refused::TooLarge { .. })
    ));
    store.write(&player(2), "a", serial, number(1), 0).unwrap();
    store.create(&player(1), "f", number(0)).unwrap();
}

#[test]
fn an_owner_has_a_hundred_variables_at_most() {
    let mut store = SharedVariables::default();
    for index in 0..VARIABLES_PER_OWNER {
        store
            .create(&player(1), &format!("v{index}"), number(0))
            .unwrap();
    }
    assert!(matches!(
        store.create(&player(1), "one_more", number(0)),
        Err(Refused::TooMany(KeptValue::KIND))
    ));
    store.create(&player(2), "one_more", number(0)).unwrap();
}

#[test]
fn the_room_of_a_value_counts_every_value_and_the_bytes_of_texts() {
    assert_eq!(number(1).room(), 16);
    assert_eq!(KeptValue::Text("abcd".to_owned()).room(), 20);
    assert_eq!(
        KeptValue::List(vec![number(1), KeptValue::Bytes(vec![0; 3])]).room(),
        16 + 16 + 19
    );
    assert_eq!(
        KeptValue::Dictionary(vec![(number(1), KeptValue::Tuple(vec![]))]).room(),
        48
    );
}

#[test]
fn a_variable_keeps_only_so_many_grants_and_makes_way_by_dropping_what_is_over() {
    let (mut store, _) = with_score();
    for index in 0..ENTRIES_PER_VARIABLE {
        let group = Subject::Group(format!("g{index}"));
        store
            .grant(&player(1), "score", group, Verb::Read, None, 0)
            .unwrap();
    }
    let one_more = Subject::Group("late".to_owned());
    assert_eq!(
        store.grant(&player(1), "score", one_more.clone(), Verb::Read, None, 0),
        Err(Refused::TooManyGrants(KeptValue::KIND))
    );
    store
        .revoke(
            &player(1),
            "score",
            &Subject::Group("g0".to_owned()),
            &[Verb::Read],
            "one",
            1,
        )
        .unwrap();
    store
        .grant(&player(1), "score", one_more, Verb::Read, None, 2)
        .unwrap();
}
