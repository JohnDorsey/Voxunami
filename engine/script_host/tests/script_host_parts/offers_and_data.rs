//! Two things a game's prelude needs for objects of its own that hold plain data: an object the prelude made that the
//! game answers with (`ScriptValue::Offered`), and functions of the game that are given, and answer with, plain data of
//! every kind a session's record keeps (`ScriptValue::Data`).

use script_host::{Kept, KeptSession, MAXIMUM_VALUE_ITEMS};

use super::*;

const PRELUDE: &str = "
class _Box:
    def __init__(self):
        self.uses = 0
    def put(self, value):
        self.uses += 1
        _put(value)
    def take(self):
        return _take()
_box = _Box()
";

fn boxed() -> Fixture {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::with_prelude(ScriptLimits::default(), PRELUDE.into())
        .offering(&["_box"])
        .giving_data_to(&["_put"]);
    fixture
}

#[test]
fn the_game_answers_with_an_object_the_prelude_made_and_it_is_that_object() {
    let mut fixture = boxed();
    assert_eq!(fixture.value("server.box is _box"), "True");
    fixture.run("server.box.put(1)\nserver.box.put(2)");
    assert_eq!(fixture.value("server.box.uses"), "2");
}

#[test]
fn an_offer_is_there_in_a_session_that_was_brought_back() {
    let mut first = boxed();
    first.run("kept = 5");
    let record = KeptSession::decode(&first.session.kept().encode()).unwrap();
    let mut fixture = boxed();
    fixture.session = ScriptSession::with_prelude(ScriptLimits::default(), PRELUDE.into())
        .offering(&["_box"])
        .with_kept(record);
    assert_eq!(fixture.value("kept, server.box.uses"), "(5, 0)");
}

#[test]
fn an_offer_of_what_the_prelude_does_not_have_stops_the_session_from_being_prepared() {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::with_prelude(ScriptLimits::default(), "x = 1".into())
        .offering(&["_missing"]);
    let (_, message) = fixture.failure("1");
    assert!(
        message.starts_with("the session could not be prepared"),
        "{message}"
    );
}

#[test]
fn a_function_that_takes_data_is_given_every_kind_a_record_keeps_and_gives_it_back() {
    let mut fixture = boxed();
    let line = "value = {'a': [1, 2.5, None, True], ('b', 2): {3}, 'c': frozenset([4]), 'd': b'xy', 'e': 2 ** 80}";
    fixture.run(line);
    fixture.run("server.box.put(value)");
    assert_eq!(fixture.value("server.box.take() == value"), "True");
    assert_eq!(fixture.value("server.box.take() is value"), "False");
    assert!(
        matches!(&fixture.world.stored, Some(KeptValue::Dictionary(pairs)) if pairs.len() == 5),
        "{:?}",
        fixture.world.stored
    );
}

#[test]
fn what_is_no_plain_data_is_not_given() {
    let mut fixture = boxed();
    for (code, named) in [
        ("server.box.put(me)", "Player"),
        ("server.box.put([lambda: 1])", "a function"),
        ("server.box.put({'k': _box})", "_Box"),
    ] {
        let (_, message) = fixture.failure(code);
        assert!(
            message.starts_with("TypeError") && message.contains(named),
            "{code}: {message}"
        );
    }
    assert_eq!(fixture.world.stored, None);
}

#[test]
fn data_is_copied_out_within_the_same_bounds_as_any_value() {
    let mut fixture = boxed();
    for code in [
        // one list, over and over, in a handful of steps
        "inner = [0] * 1000\nserver.box.put([inner] * 1000)",
        "server.box.put({n: n for n in range(20_000)})",
        "server.box.put('x' * 2_000_000)",
        "server.box.put(b'x' * 2_000_000)",
        "deep = []\nfor n in range(100):\n    deep = [deep]\nserver.box.put(deep)",
        "loop = []\nloop.append(loop)\nserver.box.put(loop)",
    ] {
        let (_, message) = fixture.failure(code);
        assert!(message.starts_with("TypeError"), "{code}: {message}");
    }
    assert_eq!(fixture.world.stored, None);
    let within = MAXIMUM_VALUE_ITEMS - 10;
    fixture.run(&format!("server.box.put(list(range({within})))"));
    assert!(fixture.world.stored.is_some());
}

#[test]
fn other_functions_are_still_not_given_a_dictionary() {
    let mut fixture = boxed();
    let (_, message) = fixture.failure("server.players.count_with({'a': 1})");
    assert_eq!(
        message,
        "TypeError: a value of type 'dict' cannot be given to the game"
    );
}

const KEEPING: &str = "
class Tag:
    def __init__(self, number):
        self.number = number
_Tag = Tag
def _again(number):
    return _Tag(number)
def _kept(value, bound_to):
    if type(value) is _Tag:
        return bound_to + ' = _again(' + repr(value.number) + ')'
    return None
";

fn tagging() -> Fixture {
    let mut fixture = Fixture::new();
    fixture.session = keeping_session(None);
    fixture
}

fn keeping_session(record: Option<KeptSession>) -> ScriptSession {
    let session = ScriptSession::with_prelude(ScriptLimits::default(), KEEPING.into())
        .keeping_objects(&["Tag"], "_kept");
    match record {
        Some(record) => session.with_kept(record),
        None => session,
    }
}

#[test]
fn an_object_of_the_preludes_is_kept_as_the_prelude_writes_it() {
    let mut fixture = tagging();
    fixture.run("tag = _Tag(7)");
    assert_eq!(fixture.value("5"), "5");
    // asking for the statement is no line of the session's
    assert_eq!(fixture.value("_"), "5");
    let record = fixture.session.kept().clone();
    fixture.session = keeping_session(Some(record));
    let outcome = fixture.run("tag.number");
    assert_eq!(outcome.result.unwrap().repr, "7");
    assert!(
        outcome.not_restored.is_empty(),
        "{:?}",
        outcome.not_restored
    );
}

#[test]
fn a_function_a_script_bound_anew_to_write_them_can_do_no_harm() {
    // it prints and asks the game: neither is heard
    let mut fixture = tagging();
    fixture.run("tag = _Tag(7)");
    let outcome =
        fixture.run("def _kept(value, bound_to):\n    print('loud')\n    return me.nickname");
    assert_eq!(outcome.printed, "");
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    assert!(fixture.world.asked.is_empty(), "{:?}", fixture.world.asked);
    assert_eq!(fixture.value("me.nickname"), "'Alex'");
}

#[test]
fn writing_them_down_has_the_steps_of_one_run_for_all_of_them() {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::with_prelude(
        ScriptLimits {
            steps_per_run: 20_000,
            ..ScriptLimits::default()
        },
        KEEPING.into(),
    )
    .keeping_objects(&["Tag"], "_kept");
    // each writing takes some thousands of steps: a few fit into the one allowance, and not all of twenty
    fixture.run(
        "def _kept(value, bound_to):
    for step in range(1000):
        pass
    return bound_to + ' = _again(1)'",
    );
    fixture.run(
        "a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s, t = [_Tag(1) for x in range(20)]",
    );
    let (written, not): (Vec<_>, Vec<_>) = fixture
        .session
        .kept()
        .entries()
        .iter()
        .filter(|entry| entry.name.len() == 1 && entry.name != "x")
        .partition(|entry| matches!(entry.kept, Kept::Statement(_)));
    assert!(!written.is_empty(), "{not:?}");
    assert!(!not.is_empty(), "{written:?}");
    assert_eq!(written.len() + not.len(), 20);
}
