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

#[test]
fn a_run_is_handed_the_values_it_is_given_by_name_before_its_code() {
    let mut fixture = Fixture::new();
    fixture.settings.inputs = vec![
        (
            "_arguments".to_owned(),
            KeptValue::List(vec![KeptValue::Integer(2), KeptValue::Text("x".to_owned())]),
        ),
        ("_more".to_owned(), KeptValue::Boolean(true)),
    ];
    assert_eq!(fixture.value("_arguments, _more"), "([2, 'x'], True)");
    // (they are the session's own from then on, like what a record brings back)
    fixture.settings.inputs.clear();
    assert_eq!(fixture.value("len(_arguments)"), "2");
}

#[test]
fn a_value_that_cannot_be_handed_in_ends_the_run_with_words_and_runs_nothing() {
    let mut fixture = Fixture::new();
    // (a name that is none)
    fixture.settings.inputs = vec![("not a name".to_owned(), KeptValue::Integer(1))];
    let (_, message) = fixture.failure("print('ran')");
    assert!(
        message.starts_with("what the run was given could not be handed in"),
        "{message}"
    );
    assert_eq!(fixture.world.heard, Vec::<String>::new());
}

#[test]
fn a_session_without_runtime_compilation_turns_no_text_into_code() {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::with_prelude(ScriptLimits::default(), "x = 1".into())
        .without_runtime_compilation();
    for code in ["eval('x')", "exec('y = 2')"] {
        let (_, message) = fixture.failure(code);
        assert!(
            message.starts_with("RuntimeError") && message.contains("turned off"),
            "{code}: {message}"
        );
    }
    // ordinary code runs, and a session with nothing said compiles as before
    assert_eq!(fixture.value("x + 1"), "2");
    let mut plain = Fixture::new();
    assert_eq!(plain.value("eval('6 * 7')"), "42");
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

/// An object of the prelude's that asks the game, as it is made again, for something the game can answer from nothing
/// but its arguments (a player's handle from a key, the owner of a shared variable).
const ASKING: &str = "
class Tag:
    def __init__(self, number, taken):
        self.number = number
        self.taken = taken
_Tag = Tag
def _again(number):
    return _Tag(number, _take())
def _kept(value, bound_to):
    if type(value) is _Tag:
        return bound_to + ' = _again(' + repr(value.number) + ')'
    return None
";

fn asking_session(
    limits: ScriptLimits,
    record: Option<KeptSession>,
    allowed: &[&str],
) -> ScriptSession {
    let session = ScriptSession::with_prelude(limits, ASKING.into())
        .keeping_objects(&["Tag"], "_kept")
        .answering_while_restoring(allowed);
    match record {
        Some(record) => session.with_kept(record),
        None => session,
    }
}

#[test]
fn a_record_is_put_back_asking_the_game_only_what_the_session_may_ask_then() {
    let mut fixture = Fixture::new();
    fixture.session = asking_session(ScriptLimits::default(), None, &["_take"]);
    fixture.world.stored = Some(KeptValue::Integer(42));
    fixture.run("tag = _again(7)");
    assert_eq!(fixture.value("tag.taken"), "42");
    let record = fixture.session.kept().clone();

    // the game answers as it does then, not as it did when the record was written
    fixture.world.stored = Some(KeptValue::Integer(43));
    fixture.world.asked.clear();
    fixture.session = asking_session(ScriptLimits::default(), Some(record.clone()), &["_take"]);
    let outcome = fixture.run("tag.taken");
    assert_eq!(outcome.result.unwrap().repr, "43");
    assert!(
        outcome.not_restored.is_empty(),
        "{:?}",
        outcome.not_restored
    );
    assert!(
        fixture.world.asked.contains(&"call _take".to_owned()),
        "{:?}",
        fixture.world.asked
    );

    // what it is not told it may ask stays refused, and the entry waits in the record
    fixture.session = asking_session(ScriptLimits::default(), Some(record), &[]);
    let outcome = fixture.run("2");
    assert_eq!(outcome.not_restored.len(), 1, "{:?}", outcome.not_restored);
    assert_eq!(outcome.not_restored[0].name, "tag");
    assert!(
        format!("{:?}", outcome.not_restored[0].why).contains("cannot ask anything of the game"),
        "{:?}",
        outcome.not_restored
    );
    assert!(
        fixture
            .session
            .kept()
            .entries()
            .iter()
            .any(|entry| entry.name == "tag"),
        "the entry stays in the record"
    );
}

#[test]
fn what_a_record_asks_of_the_game_as_it_comes_back_is_no_part_of_the_runs_allowance() {
    let limits = || ScriptLimits {
        game_requests_per_run: 5,
        ..ScriptLimits::default()
    };
    let mut fixture = Fixture::new();
    fixture.session = asking_session(limits(), None, &["_take"]);
    fixture.run("a = _again(1)\nb = _again(2)\nc = _again(3)\nd = _again(4)");
    let record = fixture.session.kept().clone();
    fixture.session = asking_session(limits(), Some(record), &["_take"]);
    // four questions came back with the record; the line may still ask its five
    let outcome = fixture.run("[_take() for n in range(5)]");
    assert!(outcome.result.is_ok(), "{:?}", outcome.result);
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
