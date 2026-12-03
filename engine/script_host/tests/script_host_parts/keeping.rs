//! What a session keeps, for a game that saves it: plain values, and the statements that make the rest
//! (`docs/specs/scripting-spec.md` section 9.3, "As built (phase 6)").

use script_host::{
    FailureKind, Kept, KeptGlobal, KeptSession, KeptValue, MAXIMUM_KEPT_NAMES, NotRestored,
    ScriptLimits, ScriptSession, Unkept, Unrestored,
};

use super::Fixture;

/// A prelude as a game has one: a class, a function that uses a name of the game's, and a value.
const PRELUDE: &str =
    "class Wrapped:\n    pass\n\ndef greeting():\n    return 'hello'\n\nlimit = 10\n";

fn session(limits: ScriptLimits) -> ScriptSession {
    ScriptSession::with_prelude(limits, PRELUDE.into())
}

/// A session with a prelude, as a player has.
fn fixture() -> Fixture {
    let mut fixture = Fixture::new();
    fixture.session = session(ScriptLimits::default());
    fixture
}

/// What a game does between a sign-off and a sign-on: the record is written out, and a new session starts from what was
/// read back.
fn signed_on_again(before: &Fixture) -> Fixture {
    let bytes = before.session.kept().encode();
    let kept = KeptSession::decode(&bytes).expect("a record reads back");
    assert_eq!(&kept, before.session.kept());
    let mut fixture = Fixture::new();
    fixture.session = session(before.session.limits().clone()).with_kept(kept);
    fixture
}

fn kept<'session>(fixture: &'session Fixture, name: &str) -> Option<&'session Kept> {
    fixture
        .session
        .kept()
        .entries()
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| &entry.kept)
}

/// The names of the record in order of name: the order of a record is that in which its session first named them,
/// which coming back does not keep.
fn names(fixture: &Fixture) -> Vec<&str> {
    let mut names = names_in_order(fixture);
    names.sort_unstable();
    names
}

fn names_in_order(fixture: &Fixture) -> Vec<&str> {
    fixture
        .session
        .kept()
        .entries()
        .iter()
        .map(|entry| entry.name.as_str())
        .collect()
}

fn entries_by_name(record: &KeptSession) -> Vec<KeptGlobal> {
    let mut entries = record.entries().to_vec();
    entries.sort_by(|first, second| first.name.cmp(&second.name));
    entries
}

#[test]
fn variables_and_definitions_come_back_in_a_new_session() {
    let mut before = fixture();
    for line in [
        "number = 7",
        "huge = -(10 ** 30)",
        "ratio = 2.5",
        "word = 'sky'",
        "raw = b'\\x00\\xff'",
        "nested = [None, True, (1,), {'a': [2], (3, 4): {5}}, frozenset({6}), set()]",
        "def double(x):\n    return x * 2",
        "import math",
        "from collections import deque as queue",
        "class Point:\n    def __init__(self, x):\n        self.x = x",
    ] {
        before.value(line);
    }
    let mut after = signed_on_again(&before);
    let first = after.run("(number, huge, ratio, word, raw)");
    assert_eq!(first.not_restored, []);
    assert_eq!(
        first.result.unwrap().repr,
        "(7, -1000000000000000000000000000000, 2.5, 'sky', b'\\x00\\xff')"
    );
    assert_eq!(
        after.value("nested"),
        "[None, True, (1,), {'a': [2], (3, 4): {5}}, frozenset({6}), set()]"
    );
    assert_eq!(
        after.value("(double(4), math.floor(2.5), len(queue([1])), Point(3).x)"),
        "(8, 2, 1, 3)"
    );
    // and what came back is kept again
    assert_eq!(
        entries_by_name(after.session.kept()),
        entries_by_name(before.session.kept())
    );
}

#[test]
fn what_the_prelude_and_the_game_bound_is_not_kept() {
    let mut before = fixture();
    before.value("me.nickname");
    before.value("server");
    before.value("greeting()");
    before.value("x = 1");
    before.value("5");
    assert_eq!(names(&before), ["x"]);
}

#[test]
fn what_the_prelude_keeps_to_itself_is_no_part_of_the_record_however_it_changes() {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::with_prelude(
        ScriptLimits::default(),
        "_seen = []

def note():
    _seen.append(lambda: 1)
"
        .into(),
    );
    fixture.value("note()");
    fixture.value("_mine = 1");
    assert_eq!(names(&fixture), ["_mine"]);
}

#[test]
fn a_name_of_the_prelude_or_the_game_that_the_player_bound_anew_is_kept() {
    let mut before = fixture();
    before.value("me.nickname");
    before.value("limit = 99");
    before.value("def greeting():\n    return 'hi'");
    before.value("me = 'someone'");
    assert_eq!(names(&before), ["greeting", "limit", "me"]);
    let mut after = signed_on_again(&before);
    assert_eq!(
        after.value("(limit, greeting(), me)"),
        "(99, 'hi', 'someone')"
    );
}

#[test]
fn what_cannot_be_kept_is_said_when_the_session_comes_back() {
    let mut before = fixture();
    before.value("class Point:\n    pass");
    before.value("here = Point()");
    before.value("quick = lambda: 1");
    before.value("friend = me");
    before.value("x = 1");
    assert_eq!(
        kept(&before, "friend"),
        Some(&Kept::NotKept(Unkept::Kind("Player".to_owned())))
    );
    let mut after = signed_on_again(&before);
    let first = after.run("x");
    assert_eq!(first.result.unwrap().repr, "1");
    let not_restored = |name: &str, kind: &str| NotRestored {
        name: name.to_owned(),
        why: Unrestored::NotKept(Unkept::Kind(kind.to_owned())),
    };
    assert_eq!(
        first.not_restored,
        [
            not_restored("here", "Point"),
            not_restored("quick", "function"),
            not_restored("friend", "Player"),
        ]
    );
    // said once: they are gone from the record after the run that said so
    assert_eq!(names(&after), ["Point", "x"]);
    assert_eq!(after.run("x").not_restored, []);
}

#[test]
fn definitions_that_need_one_another_come_back_in_whatever_order_they_were_first_named() {
    let mut before = fixture();
    before.value("Higher = None");
    before.value("class Base:\n    size = 2");
    before.value("class Higher(Base):\n    pass");
    before.value("def twice(f):\n    return f");
    before.value("@twice\ndef decorated():\n    return Higher.size");
    assert_eq!(
        names_in_order(&before),
        ["Higher", "Base", "twice", "decorated"]
    );
    let mut after = signed_on_again(&before);
    let first = after.run("decorated()");
    assert_eq!(first.not_restored, []);
    assert_eq!(first.result.unwrap().repr, "2");
}

#[test]
fn a_definition_that_fails_stays_in_the_record_until_its_name_is_bound_again() {
    let mut before = fixture();
    before.value("class Gone:\n    pass");
    before.value("Base = type('Base', (), {})");
    before.value("class Higher(Base):\n    pass");
    let statement = Kept::Statement("class Higher(Base):\n    pass".to_owned());
    assert_eq!(kept(&before, "Higher"), Some(&statement));

    let mut after = signed_on_again(&before);
    let first = after.run("1");
    let [base, higher] = first.not_restored.as_slice() else {
        panic!("{:?}", first.not_restored);
    };
    assert_eq!(base.name, "Base");
    assert_eq!(higher.name, "Higher");
    assert!(
        matches!(&higher.why, Unrestored::Failed(message) if message.starts_with("NameError")),
        "{higher:?}"
    );
    // it is not lost: later runs and another sign-off keep it, and it comes back once what it needs is there
    after.value("2");
    assert_eq!(kept(&after, "Higher"), Some(&statement));
    after.value("class Base:\n    pass");
    let mut later = signed_on_again(&after);
    assert_eq!(later.run("Higher.__name__").not_restored, []);

    // binding the name anew drops the old statement
    after.value("Higher = 5");
    assert_eq!(
        kept(&after, "Higher"),
        Some(&Kept::Value(KeptValue::Integer(5)))
    );
    assert_eq!(names(&after), ["Base", "Gone", "Higher"]);
}

#[test]
fn coming_back_asks_nothing_of_the_game() {
    let mut before = fixture();
    before.value("def f(who=me):\n    return 1");
    let mut after = signed_on_again(&before);
    let first = after.run("1");
    assert_eq!(first.game_requests, 0);
    assert_eq!(after.world.asked, Vec::<String>::new());
    assert_eq!(first.not_restored.len(), 1, "{:?}", first.not_restored);
    assert_eq!(first.not_restored[0].name, "f");
}

#[test]
fn statements_that_change_values_while_coming_back_leave_them_as_they_were_kept() {
    let mut before = fixture();
    before.value("count = 0");
    before.value("def counted(f):\n    global count\n    count += 1\n    return f");
    before.value("@counted\ndef f():\n    return 1");
    assert_eq!(before.value("count"), "1");
    let mut after = signed_on_again(&before);
    assert_eq!(after.value("count"), "1");
}

#[test]
fn what_is_too_large_to_keep_is_said_when_it_first_is() {
    let mut fixture = fixture();
    fixture.value("small = [1]");
    let outcome = fixture.run("big = 'x' * 300_000");
    assert_eq!(outcome.newly_too_large, ["big"]);
    assert_eq!(
        kept(&fixture, "big"),
        Some(&Kept::NotKept(Unkept::TooLarge))
    );
    assert_eq!(fixture.run("1").newly_too_large, Vec::<String>::new());
    fixture.value("big = 1");
    assert_eq!(fixture.run("big = 'x' * 300_000").newly_too_large, ["big"]);
}

#[test]
fn statements_have_a_limit_of_their_own() {
    let limits = ScriptLimits {
        kept_bytes: 200,
        ..ScriptLimits::default()
    };
    let mut fixture = Fixture::new();
    fixture.session = session(limits);
    fixture.value(&format!("def first():\n    return '{}'", "a".repeat(100)));
    let outcome = fixture.run(&format!("def second():\n    return '{}'", "b".repeat(100)));
    assert_eq!(outcome.newly_too_large, ["second"]);
    assert!(matches!(kept(&fixture, "first"), Some(Kept::Statement(_))));
}

#[test]
fn only_so_many_names_are_listed() {
    let mut fixture = fixture();
    fixture.value(&format!(
        "for i in range({}):\n    exec(f'v{{i}} = {{i}}')",
        MAXIMUM_KEPT_NAMES + 5
    ));
    let record = fixture.session.kept();
    assert_eq!(record.entries().len(), MAXIMUM_KEPT_NAMES);
    // `i`, and the names past the limit
    assert_eq!(record.left_out(), 6);
}

#[test]
fn coming_back_has_a_step_budget_for_all_of_it() {
    let limits = ScriptLimits {
        steps_per_run: 20_000,
        ..ScriptLimits::default()
    };
    let slow = |name: &str| KeptGlobal {
        name: name.to_owned(),
        kept: Kept::Statement(format!("def {name}(x=sum(range(15_000))):\n    return x")),
    };
    let record = KeptSession::new(vec![slow("a"), slow("b"), slow("c"), slow("d")]);
    let mut fixture = Fixture::new();
    fixture.session = session(limits).with_kept(record);
    let first = fixture.run("1");
    assert_eq!(first.result.unwrap().repr, "1");
    let left: Vec<&str> = first
        .not_restored
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    // the first two use up the budget of one run; the others are not tried
    assert_eq!(left, ["c", "d"]);
    assert_eq!(names(&fixture), ["a", "b", "c", "d"]);
}

#[test]
fn a_line_that_fails_keeps_what_it_did() {
    let mut fixture = fixture();
    assert_eq!(fixture.failure("x = 3\n1 / 0").0, FailureKind::Raised);
    assert_eq!(
        kept(&fixture, "x"),
        Some(&Kept::Value(KeptValue::Integer(3)))
    );
}

#[test]
fn a_session_not_yet_run_keeps_what_it_was_given() {
    let record = KeptSession::new(vec![KeptGlobal {
        name: "x".to_owned(),
        kept: Kept::Value(KeptValue::Integer(3)),
    }]);
    let session = session(ScriptLimits::default()).with_kept(record.clone());
    assert_eq!(session.kept(), &record);
}

#[test]
fn a_value_that_cannot_go_back_does_not_stop_the_others() {
    // a record someone wrote by hand: a list cannot be a member of a set
    let record = KeptSession::new(vec![
        KeptGlobal {
            name: "wrong".to_owned(),
            kept: Kept::Value(KeptValue::Set(vec![KeptValue::List(vec![])])),
        },
        KeptGlobal {
            name: "right".to_owned(),
            kept: Kept::Value(KeptValue::Integer(1)),
        },
    ]);
    let mut fixture = Fixture::new();
    fixture.session = session(ScriptLimits::default()).with_kept(record);
    let first = fixture.run("right");
    assert_eq!(first.result.unwrap().repr, "1");
    assert_eq!(first.not_restored.len(), 1, "{:?}", first.not_restored);
    assert_eq!(first.not_restored[0].name, "wrong");
}

#[test]
fn a_record_that_cannot_be_read_is_refused() {
    let mut before = fixture();
    before.value("x = [1, 'two', {3: 4.5}]");
    before.value("def f():\n    return x");
    let bytes = before.session.kept().encode();
    for length in 0..bytes.len() {
        assert!(KeptSession::decode(&bytes[..length]).is_err(), "{length}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(KeptSession::decode(&longer).is_err());
    let mut newer = bytes;
    newer[0] += 1;
    assert!(KeptSession::decode(&newer).is_err());
}

#[test]
fn a_record_nested_without_end_is_refused_rather_than_walked() {
    let mut value = KeptValue::Integer(0);
    for _ in 0..100 {
        value = KeptValue::List(vec![value]);
    }
    let record = KeptSession::new(vec![KeptGlobal {
        name: "deep".to_owned(),
        kept: Kept::Value(value),
    }]);
    assert!(KeptSession::decode(&record.encode()).is_err());
}

#[test]
fn a_session_told_to_keep_nothing_keeps_nothing() {
    let limits = ScriptLimits {
        kept_bytes: 0,
        ..ScriptLimits::default()
    };
    let mut fixture = Fixture::new();
    fixture.session = session(limits);
    fixture.value("x = 1");
    assert_eq!(fixture.session.kept(), &KeptSession::default());
}
