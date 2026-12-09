//! What the store of shared functions promises beyond what every shared thing has (`shared_variables/tests.rs` says that
//! of the variables, and both are one store): the verbs a function has, the sizes it may be, and that it is kept in a world.

use std::collections::BTreeSet;

use protocol::PlayerKey;

use super::*;
use crate::shared_store::Asker;

fn player(number: u8) -> Asker {
    Asker {
        owner: Owner::Player(PlayerKey::new([number; 32])),
        groups: BTreeSet::new(),
        unrestricted: false,
    }
}

fn console() -> Asker {
    Asker {
        owner: Owner::Console,
        groups: BTreeSet::new(),
        unrestricted: true,
    }
}

fn source(text: &str) -> FunctionSource {
    FunctionSource(text.to_owned())
}

const HOME: &str = "def home(): return 1";

/// A store in which player 1 owns `home`, and its serial.
fn with_home() -> (SharedFunctions, u64) {
    let mut store = SharedFunctions::default();
    let serial = store.create(&player(1), "home", source(HOME)).unwrap();
    (store, serial)
}

#[test]
fn a_function_has_the_verbs_call_call_as_owner_write_and_share_and_not_read() {
    assert_eq!(
        FunctionSource::KIND.verbs,
        [Verb::Call, Verb::CallAsOwner, Verb::Write, Verb::Share]
    );
    let (mut store, _) = with_home();
    for verb in Verb::OF_A_FUNCTION {
        store
            .grant(&player(1), "home", Subject::Everyone, verb, None, 0)
            .unwrap();
    }
    // a verb a function has not is refused, whoever asks
    assert_eq!(
        store.grant(&player(1), "home", Subject::Everyone, Verb::Read, None, 0),
        Err(Refused::NoSuchVerb(FunctionSource::KIND, Verb::Read))
    );
    assert_eq!(
        store.grant(&console(), "home", Subject::Everyone, Verb::Read, None, 0),
        Err(Refused::NoSuchVerb(FunctionSource::KIND, Verb::Read))
    );
    assert_eq!(
        store.revoke(
            &player(1),
            "home",
            &Subject::Everyone,
            &[Verb::Read],
            "one",
            0
        ),
        Err(Refused::NoSuchVerb(FunctionSource::KIND, Verb::Read))
    );
}

#[test]
fn a_function_is_called_by_its_owner_and_those_who_hold_call_and_not_by_the_others() {
    let (mut store, serial) = with_home();
    let call = |store: &SharedFunctions, by: &Asker| {
        store
            .read_with(by, "home", serial, Verb::Call, 0)
            .map(|body| body.0.clone())
    };
    assert_eq!(call(&store, &player(1)).unwrap(), HOME);
    assert!(matches!(
        call(&store, &player(2)),
        Err(Refused::MayNot { doing: "call", .. })
    ));
    store
        .grant(
            &player(1),
            "home",
            Subject::Player(PlayerKey::new([2; 32])),
            Verb::Call,
            None,
            0,
        )
        .unwrap();
    assert_eq!(call(&store, &player(2)).unwrap(), HOME);
    // (holding call is no right to change it, nor to call it with the owner's power)
    assert!(matches!(
        store.write_with(&player(2), "home", serial, Verb::Write, source("x"), 0),
        Err(Refused::MayNot { doing: "write", .. })
    ));
    assert!(matches!(
        store.read_with(&player(2), "home", serial, Verb::CallAsOwner, 0),
        Err(Refused::MayNot {
            doing: "call_as_owner",
            ..
        })
    ));
    // the console and root call any
    assert_eq!(call(&store, &console()).unwrap(), HOME);
}

#[test]
fn what_is_too_large_or_too_many_is_refused_in_words_that_say_function() {
    let mut store = SharedFunctions::default();
    let big = source(&format!(
        "def big():\n    return '{}'",
        "x".repeat(FUNCTION_ROOM)
    ));
    let error = store.create(&player(1), "big", big).unwrap_err();
    assert!(matches!(error, Refused::TooLarge { .. }), "{error:?}");
    assert_eq!(
        error.to_string(),
        "that is too large for big: a shared function holds at most 16 KiB"
    );
    for index in 0..FUNCTIONS_PER_OWNER {
        store
            .create(&player(1), &format!("f{index}"), source(HOME))
            .unwrap();
    }
    let error = store.create(&player(1), "more", source(HOME)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "one owner has at most 100 shared functions"
    );
    // another owner has a hundred of their own
    store.create(&player(2), "mine", source(HOME)).unwrap();
    assert_eq!(
        store
            .create(&player(2), "f0", source(HOME))
            .unwrap_err()
            .to_string(),
        "there is already a shared function f0"
    );
    assert_eq!(
        store.get("nowhere").unwrap_err().to_string(),
        "there is no shared function nowhere"
    );
}

#[test]
fn a_functions_owner_holds_at_most_a_quarter_megabyte_of_them() {
    let mut store = SharedFunctions::default();
    let nearly_full = format!("def f(): return '{}'", "x".repeat(FUNCTION_ROOM - 40));
    for index in 0..(OWNER_FUNCTION_ROOM / FUNCTION_ROOM) {
        store
            .create(&player(1), &format!("f{index}"), source(&nearly_full))
            .unwrap();
    }
    let error = store
        .create(&player(1), "one_too_many", source(&nearly_full))
        .unwrap_err();
    assert!(matches!(error, Refused::OwnerFull { .. }), "{error:?}");
    assert!(error.to_string().contains("its owner's shared functions"));
}

#[test]
fn what_is_kept_in_a_world_comes_back_with_its_grants_and_a_cut_one_is_refused() {
    let (mut store, serial) = with_home();
    store
        .grant(
            &player(1),
            "home",
            Subject::Everyone,
            Verb::Call,
            Some(90),
            0,
        )
        .unwrap();
    store
        .grant(
            &player(1),
            "home",
            Subject::Group("red".to_owned()),
            Verb::CallAsOwner,
            None,
            0,
        )
        .unwrap();
    let section = store
        .section()
        .expect("a store with something in it is saved");
    assert_eq!(section.identifier.to_string(), "engine:shared_functions");
    let back = SharedFunctions::load(std::slice::from_ref(&section));
    assert_eq!(back.get("home").unwrap().serial, serial);
    assert_eq!(back.get("home").unwrap().payload, source(HOME));
    assert_eq!(
        back.get("home").unwrap().entries,
        store.get("home").unwrap().entries
    );
    // a world of the variables' section has no functions, and does not call itself unreadable
    let none = SharedFunctions::load(&[]);
    assert!(none.usable().is_ok());
    assert!(none.section().is_none());
    // a section cut short, or of a version this build does not know, is left alone and nothing is shared
    let mut cut = section.clone();
    cut.payload.pop();
    let unreadable = SharedFunctions::load(&[cut]);
    assert!(unreadable.usable().is_err());
    assert!(unreadable.section().is_none());
    let mut newer = section;
    newer.version += 1;
    assert!(SharedFunctions::load(&[newer]).usable().is_err());
}
