//! What the script host promises, against a stand-in game with two players: Alex (key `key1`) and Blake (key `key2`).

use script_host::{
    ErrorKind, FailureKind, KeptValue, ObjectId, RunOutcome, RunSettings, ScriptCall, ScriptClass,
    ScriptEngine, ScriptError, ScriptLimits, ScriptObject, ScriptSession, ScriptValue, ScriptWorld,
};

#[path = "script_host_parts/asking_inside.rs"]
mod asking_inside;
#[path = "script_host_parts/copying.rs"]
mod copying;
#[path = "script_host_parts/highlighting.rs"]
mod highlighting;
#[path = "script_host_parts/keeping.rs"]
mod keeping;
#[path = "script_host_parts/offers_and_data.rs"]
mod offers_and_data;
#[path = "script_host_parts/references.rs"]
mod references;

const SERVER: u128 = 10;
const PLAYERS: u128 = 11;
const PLAYER_BASE: u128 = 100;
const POSITION_BASE: u128 = 200;

fn class(name: &str, id: u128) -> ScriptClass {
    ScriptClass::new(name, id)
}

fn object(
    class_name: &str,
    class_id: u128,
    id: u128,
    fixed: Vec<(&str, ScriptValue)>,
) -> ScriptValue {
    ScriptValue::Object(ScriptObject {
        class: class(class_name, class_id),
        id: ObjectId(id),
        fixed: fixed
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    })
}

fn player(number: u128) -> ScriptValue {
    object(
        "Player",
        3,
        PLAYER_BASE + number,
        vec![("key", ScriptValue::Text(format!("key{number}")))],
    )
}

fn position(number: u128) -> ScriptValue {
    let x = number as f64;
    object(
        "Position",
        4,
        POSITION_BASE + number,
        vec![
            ("x", ScriptValue::Float(x)),
            ("y", ScriptValue::Float(64.0)),
            ("z", ScriptValue::Float(-3.0)),
        ],
    )
}

fn nickname(number: u128) -> &'static str {
    ["", "Alex", "Blake"][number as usize]
}

/// The stand-in game. It records every question, so a test can see what the script put to it.
#[derive(Default)]
struct StandInWorld {
    asked: Vec<String>,
    /// Whether a player may read another's inventory.
    may_observe_others: bool,
    /// What was handed over as printed, a piece each, with the calls between them.
    heard: Vec<String>,
    /// What the function that takes data was last given.
    stored: Option<KeptValue>,
}

impl ScriptWorld for StandInWorld {
    fn global(&mut self, name: &str) -> Result<Option<ScriptValue>, ScriptError> {
        self.asked.push(format!("global {name}"));
        Ok(match name {
            "server" => Some(object("Server", 1, SERVER, vec![])),
            "me" => Some(player(1)),
            _ => None,
        })
    }

    fn attribute(
        &mut self,
        object_id: ObjectId,
        name: &str,
    ) -> Result<Option<ScriptValue>, ScriptError> {
        self.asked.push(format!("attribute {name}"));
        let number = object_id.0.wrapping_sub(PLAYER_BASE);
        Ok(match (object_id.0, name) {
            (SERVER, "players") => Some(object("Players", 2, PLAYERS, vec![])),
            (SERVER, "ticks") => Some(ScriptValue::Integer(1200)),
            (SERVER, "box") => Some(ScriptValue::Offered("_box".to_owned())),
            (id, "nickname") if id > PLAYER_BASE && id < POSITION_BASE => {
                Some(ScriptValue::text(nickname(number)))
            }
            (id, "position") if id > PLAYER_BASE && id < POSITION_BASE => Some(position(number)),
            (id, "inventory") if id > PLAYER_BASE && id < POSITION_BASE => {
                if number != 1 && !self.may_observe_others {
                    return Err(ScriptError::new(
                        ErrorKind::Permission,
                        "you may not read what other players carry (engine:script.observe_other_players)",
                    ));
                }
                Some(ScriptValue::List(vec![ScriptValue::Tuple(vec![
                    ScriptValue::text("voxunami_cave:iron"),
                    ScriptValue::Integer(3),
                ])]))
            }
            _ => None,
        })
    }

    fn printed(&mut self, text: &str) {
        self.heard.push(format!("printed {text:?}"));
    }

    fn call(&mut self, call: ScriptCall) -> Result<ScriptValue, ScriptError> {
        self.asked.push(format!("call {}", call.function));
        self.heard.push(format!("call {}", call.function));
        match (
            call.receiver,
            call.function.as_str(),
            call.arguments.as_slice(),
        ) {
            (None, "_put", [ScriptValue::Data(value)]) => {
                self.stored = Some(value.clone());
                Ok(ScriptValue::None)
            }
            (None, "_take", []) => Ok(self
                .stored
                .clone()
                .map_or(ScriptValue::None, ScriptValue::Data)),
            (Some(ObjectId(PLAYERS)), "get_by_nickname", [ScriptValue::Text(wanted)]) => [1, 2]
                .into_iter()
                .find(|number| nickname(*number).eq_ignore_ascii_case(wanted))
                .map(player)
                .ok_or_else(|| {
                    ScriptError::new(
                        ErrorKind::Missing,
                        format!("no player is called '{wanted}'"),
                    )
                }),
            (Some(ObjectId(PLAYERS)), "all", []) => {
                Ok(ScriptValue::List(vec![player(1), player(2)]))
            }
            (Some(ObjectId(PLAYERS)), "which", [ScriptValue::Object(handle)]) => {
                let shown: Vec<String> = handle
                    .fixed
                    .iter()
                    .map(|(name, value)| format!("{name}={value:?}"))
                    .collect();
                Ok(ScriptValue::Text(format!(
                    "{} {} {} {}",
                    handle.class.name,
                    handle.class.id,
                    handle.id.0,
                    shown.join(",")
                )))
            }
            (Some(ObjectId(PLAYERS)), "count_with", [ScriptValue::List(items)]) => Ok(
                ScriptValue::Integer(i64::try_from(items.len()).unwrap_or(i64::MAX)),
            ),
            _ => Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("no function {}", call.function),
            )),
        }
    }
}

struct Fixture {
    engine: ScriptEngine,
    session: ScriptSession,
    world: StandInWorld,
    settings: RunSettings,
}

impl Fixture {
    fn new() -> Self {
        Self::with_limits(ScriptLimits::default())
    }

    fn with_limits(limits: ScriptLimits) -> Self {
        Self {
            engine: ScriptEngine::new(),
            session: ScriptSession::new(limits),
            world: StandInWorld::default(),
            settings: RunSettings {
                random_seed: b"secret|key1|7".to_vec(),
                value_through: None,
                inputs: Vec::new(),
            },
        }
    }

    fn run(&mut self, code: &str) -> RunOutcome {
        self.engine
            .run(&mut self.session, code, &self.settings, &mut self.world)
    }

    /// The repr of what the line gave, panicking with the error if it failed.
    fn value(&mut self, code: &str) -> String {
        match self.run(code).result {
            Ok(returned) => returned.repr,
            Err(failure) => panic!("{code}: {failure:?}"),
        }
    }

    /// The failure of a line that must fail.
    fn failure(&mut self, code: &str) -> (FailureKind, String) {
        match self.run(code).result {
            Ok(returned) => panic!("{code} gave {}", returned.repr),
            Err(failure) => (failure.kind, failure.message),
        }
    }
}

// === running a line ===

#[test]
fn a_sum_gives_its_value_in_both_spellings() {
    let mut fixture = Fixture::new();
    let outcome = fixture.run("1 + 1");
    let returned = outcome.result.unwrap();
    assert_eq!(
        (
            returned.repr.as_str(),
            returned.text.as_str(),
            returned.is_none
        ),
        ("2", "2", false)
    );
    assert!(outcome.steps > 0);
}

#[test]
fn a_value_comes_back_as_plain_data_when_it_is_some() {
    let mut fixture = Fixture::new();
    let value = |fixture: &mut Fixture, code: &str| fixture.run(code).result.unwrap().value;
    assert_eq!(
        value(&mut fixture, "40 + 2"),
        Some(ScriptValue::Integer(42))
    );
    assert_eq!(value(&mut fixture, "0.5"), Some(ScriptValue::Float(0.5)));
    assert_eq!(value(&mut fixture, "'a'"), Some(ScriptValue::text("a")));
    assert_eq!(
        value(&mut fixture, "True"),
        Some(ScriptValue::Boolean(true))
    );
    assert_eq!(value(&mut fixture, "None"), Some(ScriptValue::None));
    assert_eq!(
        value(&mut fixture, "[1, (2, 'b')]"),
        Some(ScriptValue::List(vec![
            ScriptValue::Integer(1),
            ScriptValue::Tuple(vec![ScriptValue::Integer(2), ScriptValue::text("b")]),
        ]))
    );
    assert_eq!(value(&mut fixture, "{'a': 1}"), None);
    assert_eq!(value(&mut fixture, "lambda: 1"), None);
}

#[test]
fn a_text_is_shown_with_quotes_by_repr_and_without_by_text() {
    let mut fixture = Fixture::new();
    let returned = fixture.run("'ab'").result.unwrap();
    assert_eq!(
        (returned.repr.as_str(), returned.text.as_str()),
        ("'ab'", "ab")
    );
}

#[test]
fn a_statement_gives_none() {
    let mut fixture = Fixture::new();
    assert!(fixture.run("x = 5").result.unwrap().is_none);
}

#[test]
fn what_is_printed_is_collected() {
    let mut fixture = Fixture::new();
    let outcome = fixture.run("print('hello', 3)\nprint('again')");
    assert_eq!(outcome.printed, "hello 3\nagain\n");
}

#[test]
fn variables_and_functions_stay_in_the_session() {
    let mut fixture = Fixture::new();
    fixture.run("total = 40");
    fixture.run("def add_two(n): return n + 2");
    assert_eq!(fixture.value("add_two(total)"), "42");
}

#[test]
fn a_syntax_error_is_named_as_one_and_the_session_goes_on() {
    let mut fixture = Fixture::new();
    fixture.run("kept = 1");
    let (kind, message) = fixture.failure("1 +");
    assert_eq!(kind, FailureKind::Syntax, "{message}");
    assert_eq!(fixture.value("kept"), "1");
}

#[test]
fn a_failure_says_which_line_of_what_was_run_it_came_from() {
    let mut fixture = Fixture::new();
    let line = |fixture: &mut Fixture, code: &str| match fixture.run(code).result {
        Ok(returned) => panic!("{code} gave {}", returned.repr),
        Err(failure) => failure.line,
    };
    assert_eq!(line(&mut fixture, "1 / 0"), Some(1));
    assert_eq!(line(&mut fixture, "x = 1\ny = x / 0"), Some(2));
    assert_eq!(
        line(&mut fixture, "\n\n1 / 0"),
        Some(3),
        "empty lines count"
    );
    assert_eq!(line(&mut fixture, "a = 1\nif a:\n    b = (\n"), Some(4));
    // inside a function of the same run it is the line in the function
    assert_eq!(
        line(&mut fixture, "def f():\n    return 1 / 0\n\nf()"),
        Some(2)
    );
    // a function of an earlier run is not in these lines: the line that called it is
    assert_eq!(line(&mut fixture, "z = 1\nf()"), Some(2));
    // what failed after the code ran, in making its value, came from no line of it
    fixture.settings.value_through = Some("no_such_function".to_owned());
    assert_eq!(
        line(&mut fixture, "class Thing:\n    pass\n\nThing()"),
        None
    );
}

#[test]
fn code_says_whether_it_is_waiting_for_more_lines() {
    for waiting in [
        "def f():",
        "for x in y:",
        "x = [1,",
        "total(1,",
        "s = '''abc",
        "@decorated",
        "if x:\n    y = 1\nelse:",
    ] {
        assert!(script_host::needs_more_lines(waiting), "{waiting:?}");
    }
    for whole in [
        "1 + 1",
        "def f(): return 1",
        "x = [1]",
        "def f():\n    return 1",
        // a mistake that more lines would not mend is for running, which says what it is
        "1 +* 2",
        "x = )",
    ] {
        assert!(!script_host::needs_more_lines(whole), "{whole:?}");
    }
}

#[test]
fn an_exception_is_reported_with_its_last_line() {
    let mut fixture = Fixture::new();
    let (kind, message) = fixture.failure("1 / 0");
    assert_eq!(
        (kind, message.as_str()),
        (FailureKind::Raised, "ZeroDivisionError: division by zero")
    );
}

#[test]
fn an_unknown_name_is_asked_of_the_game_and_is_a_name_error() {
    let mut fixture = Fixture::new();
    let (kind, message) = fixture.failure("nothing_here");
    assert_eq!(kind, FailureKind::Raised);
    assert!(message.starts_with("NameError"), "{message}");
    assert_eq!(fixture.world.asked, ["global nothing_here"]);
}

// === the budget ===

#[test]
fn a_runaway_loop_is_stopped_by_the_step_budget() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        steps_per_run: 50_000,
        ..ScriptLimits::default()
    });
    let outcome = fixture.run("while True:\n    pass");
    let failure = outcome.result.unwrap_err();
    assert_eq!(failure.kind, FailureKind::OutOfSteps, "{}", failure.message);
    assert!(outcome.steps >= 50_000, "{}", outcome.steps);
    // The session is still there.
    assert_eq!(fixture.value("1 + 1"), "2");
}

#[test]
fn objects_that_all_have_one_hash_are_stopped_by_the_step_budget() {
    // (a lookup among them walks all of them: the interpreter charges the walk)
    let code = "class Same:\n    def __hash__(self):\n        return 1\nlen({Same() for _ in range(3000)})";
    let (kind, message) = Fixture::new().failure(code);
    assert_eq!(kind, FailureKind::OutOfSteps, "{message}");
}

#[test]
fn a_set_of_block_centres_is_spread_and_fits_an_ordinary_budget() {
    // (floats halfway between whole numbers differ only high in their hashes: in one chain, filling this set would
    // walk it twenty thousand times, far past the budget)
    let code = "len({x + 0.5 for x in range(20_000)})";
    assert_eq!(Fixture::new().value(code), "20000");
}

#[test]
fn the_budget_cuts_off_at_the_same_step_in_every_engine() {
    let code = "n = 0\nwhile True:\n    n += 3";
    let mut counts = Vec::new();
    for _ in 0..3 {
        let mut fixture = Fixture::with_limits(ScriptLimits {
            steps_per_run: 20_000,
            ..ScriptLimits::default()
        });
        let outcome = fixture.run(code);
        assert_eq!(outcome.result.unwrap_err().kind, FailureKind::OutOfSteps);
        counts.push((outcome.steps, fixture.value("n")));
    }
    assert!(counts.iter().all(|count| *count == counts[0]), "{counts:?}");
}

#[test]
fn the_budget_is_for_each_run_not_for_the_session() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        steps_per_run: 5_000,
        ..ScriptLimits::default()
    });
    for _ in 0..10 {
        let outcome = fixture.run("t = 0\nfor i in range(300):\n    t += i");
        assert!(outcome.result.is_ok(), "{:?}", outcome.result);
    }
}

#[test]
fn a_session_that_grows_too_big_is_stopped_and_still_works() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        memory_bytes: 1024 * 1024,
        steps_per_run: 100_000_000,
        ..ScriptLimits::default()
    });
    let (kind, message) =
        fixture.failure("blocks = []\nwhile True:\n    blocks.append([0] * 1000)");
    assert_eq!(kind, FailureKind::OutOfMemory, "{message}");
    fixture.run("blocks = None");
    assert_eq!(fixture.value("2 + 2"), "4");
}

#[test]
fn runaway_recursion_is_an_error_the_script_can_see() {
    let mut fixture = Fixture::new();
    fixture.run("def deeper(n): return deeper(n + 1)");
    let (kind, message) = fixture.failure("deeper(0)");
    assert_eq!(kind, FailureKind::Raised);
    assert!(message.starts_with("RecursionError"), "{message}");
}

#[test]
fn printing_too_much_stops_the_run() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        printed_bytes: 100,
        ..ScriptLimits::default()
    });
    let (kind, message) = fixture.failure("for i in range(1000):\n    print('xxxxxxxxxx')");
    assert_eq!(kind, FailureKind::OutOfMemory, "{message}");
}

#[test]
fn asking_the_game_too_often_is_stopped_and_named() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        game_requests_per_run: 5,
        ..ScriptLimits::default()
    });
    let outcome = fixture.run("t = 0\nfor i in range(100):\n    t += server.ticks");
    let failure = outcome.result.unwrap_err();
    assert_eq!(
        failure.kind,
        FailureKind::TooManyGameRequests,
        "{}",
        failure.message
    );
    assert_eq!(outcome.game_requests, 5);
}

const NEST: &str = "
a = {}
b = {}
for i in range(DEPTH):
    a = {'k': a}
    b = {'k': b}
";

#[test]
fn a_nested_comparison_within_the_limit_works() {
    let mut fixture = Fixture::new();
    let code = format!(
        "{}
a == b",
        NEST.replace("DEPTH", "900")
    );
    assert_eq!(fixture.value(&code), "True");
}

#[test]
fn a_value_nested_past_the_limit_is_stopped_or_shortened_not_a_crash() {
    // Equality, repr and returning a value recurse natively inside the interpreter; the recursion limit stops them.
    // Without it a script of a few lines overflows the thread's stack and aborts the whole process.
    let mut fixture = Fixture::new();
    let (kind, message) = fixture.failure(&format!(
        "{}
a == b",
        NEST.replace("DEPTH", "5000")
    ));
    assert_eq!(kind, FailureKind::Raised);
    assert!(message.starts_with("RecursionError"), "{message}");
    for tail in ["repr(a)", "a", "str(a)"] {
        let outcome = fixture.run(&format!(
            "{}
{tail}",
            NEST.replace("DEPTH", "5000")
        ));
        match outcome.result {
            Ok(returned) => assert!(
                returned.repr.contains("{...}") || returned.repr.len() < 100_000,
                "{tail}"
            ),
            Err(failure) => assert!(
                failure.message.starts_with("RecursionError"),
                "{tail}: {}",
                failure.message
            ),
        }
    }
    assert_eq!(fixture.value("1 + 1"), "2");
}

#[test]
fn the_recursion_limit_cannot_be_raised_past_what_the_stack_holds() {
    // Measured: with the limit at 100,000 a 20,000-deep value overflows even the 16 MiB stack.
    let mut fixture = Fixture::with_limits(ScriptLimits {
        recursion_depth: 100_000,
        steps_per_run: 100_000_000,
        ..ScriptLimits::default()
    });
    let (_, message) = fixture.failure(&format!(
        "{}
a == b",
        NEST.replace("DEPTH", "20000")
    ));
    assert!(message.starts_with("RecursionError"), "{message}");
}

// === what a script cannot do ===

#[test]
fn eight_modules_are_not_there() {
    let mut fixture = Fixture::new();
    for module in [
        "re", "os", "pathlib", "asyncio", "csv", "tomllib", "time", "datetime",
    ] {
        let (kind, message) = fixture.failure(&format!("import {module}"));
        assert_eq!(kind, FailureKind::Raised);
        assert_eq!(
            message,
            format!("ModuleNotFoundError: No module named '{module}'")
        );
    }
}

#[test]
fn the_nineteen_kept_modules_import() {
    let mut fixture = Fixture::new();
    for module in [
        "math",
        "random",
        "itertools",
        "functools",
        "collections",
        "dataclasses",
        "json",
        "statistics",
        "copy",
        "bisect",
        "fnmatch",
        "decimal",
        "hashlib",
        "base64",
        "binascii",
        "unicodedata",
        "typing",
        "annotationlib",
        "sys",
    ] {
        let outcome = fixture.run(&format!("import {module}"));
        assert!(outcome.result.is_ok(), "{module}: {:?}", outcome.result);
    }
}

#[test]
fn assigning_to_a_game_object_is_refused_and_changes_nothing() {
    let mut fixture = Fixture::new();
    let (kind, message) = fixture.failure("me.flying = True");
    assert_eq!(kind, FailureKind::Raised);
    assert_eq!(
        message,
        "AttributeError: cannot assign to attribute 'flying' of 'Player': host objects are read-only"
    );
    let (_, message) = fixture.failure("server.ticks = 0");
    assert!(message.contains("read-only"), "{message}");
}

#[test]
fn the_operating_system_is_out_of_reach() {
    let mut fixture = Fixture::new();
    let (_, message) = fixture.failure("open('somefile')");
    assert!(message.contains("Error"), "{message}");
}

// === reading the game ===

#[test]
fn a_player_is_found_by_nickname_and_read_live() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("server.players.get_by_nickname('Alex').nickname"),
        "'Alex'"
    );
    assert_eq!(
        fixture.value("server.players.get_by_nickname('blake').key"),
        "'key2'"
    );
    assert_eq!(fixture.value("me.nickname"), "'Alex'");
}

#[test]
fn a_nickname_nobody_has_is_an_error_that_says_so() {
    let mut fixture = Fixture::new();
    let (kind, message) = fixture.failure("server.players.get_by_nickname('Nobody')");
    assert_eq!(
        (kind, message.as_str()),
        (
            FailureKind::Raised,
            "LookupError: no player is called 'Nobody'"
        )
    );
}

#[test]
fn a_script_can_catch_what_the_game_refuses() {
    let mut fixture = Fixture::new();
    let code = "
try:
    server.players.get_by_nickname('Nobody')
    found = True
except LookupError:
    found = False
found
";
    assert_eq!(fixture.value(code), "False");
}

#[test]
fn two_players_are_equal_only_when_they_are_the_same_player() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("server.players.get_by_nickname('Alex') == me"),
        "True"
    );
    assert_eq!(
        fixture.value("server.players.get_by_nickname('Blake') == me"),
        "False"
    );
    assert_eq!(fixture.value("me in server.players.all()"), "True");
}

#[test]
fn a_game_object_is_not_hashable_not_iterable_and_has_no_length() {
    let mut fixture = Fixture::new();
    for code in [
        "{me: 1}",
        "{me}",
        "[p for p in server.players]",
        "len(server.players)",
        "server.players['Alex']",
    ] {
        let (kind, message) = fixture.failure(code);
        assert_eq!(kind, FailureKind::Raised, "{code}");
        assert!(message.starts_with("TypeError"), "{code}: {message}");
    }
}

#[test]
fn a_player_prints_with_its_identity() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.value("repr(me)"), "\"Player(key='key1')\"");
    assert_eq!(
        fixture.value("[p for p in server.players.all()]"),
        "[Player(key='key1'), Player(key='key2')]"
    );
}

#[test]
fn a_position_has_numbers_and_no_arithmetic() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.value("me.position.x + 5"), "6.0");
    assert_eq!(fixture.value("me.position.y"), "64.0");
    for code in [
        "me.position + 1",
        "me.position + (0, 0, 5)",
        "me.position - me.position",
        "me.position * 2",
        "x, y, z = me.position",
        "me.position[0]",
    ] {
        let (kind, message) = fixture.failure(code);
        assert_eq!(kind, FailureKind::Raised, "{code}");
        assert!(message.starts_with("TypeError"), "{code}: {message}");
    }
}

#[test]
fn two_positions_are_equal_when_their_three_numbers_are() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.value("me.position == me.position"), "True");
    assert_eq!(
        fixture.value("me.position == server.players.get_by_nickname('Blake').position"),
        "False"
    );
}

#[test]
fn what_the_game_refuses_to_show_this_actor_is_a_permission_error() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.value("me.inventory"), "[('voxunami_cave:iron', 3)]");
    let (kind, message) = fixture.failure("server.players.get_by_nickname('Blake').inventory");
    assert_eq!(kind, FailureKind::Raised);
    assert_eq!(
        message,
        "PermissionError: you may not read what other players carry (engine:script.observe_other_players)"
    );
    fixture.world.may_observe_others = true;
    assert_eq!(
        fixture.value("len(server.players.get_by_nickname('Blake').inventory)"),
        "1"
    );
}

#[test]
fn only_plain_data_goes_back_to_the_game() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("server.players.count_with([1, (2, 3), 'a', None, 1.5, True])"),
        "6"
    );
    for code in [
        "server.players.count_with([{'a': 1}])",
        "server.players.count_with([lambda: 1])",
    ] {
        let (kind, message) = fixture.failure(code);
        assert_eq!(kind, FailureKind::Raised, "{code}");
        assert!(message.starts_with("TypeError"), "{code}: {message}");
    }
}

#[test]
fn a_value_nested_too_deeply_does_not_go_to_the_game() {
    let mut fixture = Fixture::new();
    let (_, message) =
        fixture.failure("x = []\nfor i in range(40):\n    x = [x]\nserver.players.count_with(x)");
    assert!(
        message.starts_with("TypeError") && message.contains("nests"),
        "{message}"
    );
}

// === a value that repeats itself ===
//
// A few lines make a value that holds one list (or text) over and over. In the interpreter that costs almost nothing, but a
// host that copied it out would build every repetition: found 2026-12-02, `[s] * 1000` of a 100 kB text made 100 MB for 2
// steps, and a list nested once more would have taken all of the server's memory.

const A_MILLION_ITEMS: &str = "x = [0] * 100\ny = [x] * 100\nz = [y] * 100";
const A_HUNDRED_MEGABYTES: &str = "s = 'x' * 100000\nmany = [s] * 1000";

#[test]
fn a_value_that_repeats_itself_is_not_copied_out() {
    for (setup, code) in [(A_MILLION_ITEMS, "z"), (A_HUNDRED_MEGABYTES, "many")] {
        let mut fixture = Fixture::new();
        fixture.run(setup);
        // the session is asked for the text instead, under its own budget, which ends it or gives it
        match fixture.run(code).result {
            Ok(returned) => assert_eq!(returned.value, None, "{code}"),
            Err(failure) => assert!(
                matches!(
                    failure.kind,
                    FailureKind::OutOfSteps | FailureKind::OutOfMemory
                ),
                "{code}: {failure:?}"
            ),
        }
        // and the session goes on
        assert_eq!(fixture.value("1 + 1"), "2");
    }
}

#[test]
fn a_value_of_thousands_of_items_still_crosses() {
    let mut fixture = Fixture::new();
    let returned = fixture.run("[0] * 9000").result.unwrap();
    assert!(
        matches!(&returned.value, Some(ScriptValue::List(items)) if items.len() == 9000),
        "{:?}",
        returned.value.map(|_| "something else")
    );
    let returned = fixture.run("[0] * 11000").result.unwrap();
    assert_eq!(returned.value, None);
    assert!(returned.repr.starts_with("[0, 0,"));
    let returned = fixture.run("'x' * 1000000").result.unwrap();
    assert!(returned.value.is_some());
    let returned = fixture.run("'x' * 1100000").result.unwrap();
    assert_eq!(returned.value, None);
}

#[test]
fn a_value_that_repeats_itself_is_not_given_to_a_call() {
    for (setup, code) in [
        (A_MILLION_ITEMS, "server.players.count_with(z)"),
        (A_HUNDRED_MEGABYTES, "server.players.count_with(many)"),
        // each argument within bounds, all of them together not
        ("x = [0] * 4000", "server.players.which(x, x, x)"),
    ] {
        let mut fixture = Fixture::new();
        fixture.run(setup);
        let (kind, message) = fixture.failure(code);
        assert_eq!(kind, FailureKind::Raised, "{code}: {message}");
        assert!(
            message.starts_with("TypeError") && message.contains("too large"),
            "{code}: {message}"
        );
    }
}

#[test]
fn a_value_that_repeats_itself_is_not_copied_out_of_the_function_values_are_asked_through() {
    let mut fixture = Fixture::new();
    fixture.run(A_MILLION_ITEMS);
    fixture.run("class Box:\n    pass");
    fixture.run("def opened(box):\n    return z");
    fixture.settings.value_through = Some("opened".to_owned());
    match fixture.run("Box()").result {
        Ok(returned) => assert_eq!(returned.value, None),
        Err(failure) => assert!(
            matches!(
                failure.kind,
                FailureKind::OutOfSteps | FailureKind::OutOfMemory
            ),
            "{failure:?}"
        ),
    }
}

// === handles given back ===

#[test]
fn a_handle_given_back_to_the_game_is_the_handle_it_gave() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("server.players.which(me)"),
        "'Player 3 101 key=Text(\"key1\")'"
    );
    // also one kept from an earlier line, and one inside a list
    fixture.run("kept = server.players.get_by_nickname('Blake')");
    assert!(
        fixture
            .value("server.players.which(kept)")
            .starts_with("'Player 3 102")
    );
    assert_eq!(fixture.value("server.players.count_with([me, kept])"), "2");
}

#[test]
fn an_object_of_the_scripts_own_is_still_not_given_to_the_game() {
    let mut fixture = Fixture::new();
    // not even one that is named as a class of the game is
    fixture.run("class Player:\n    key = 'key1'");
    for code in [
        "server.players.which(Player())",
        "server.players.which(Player)",
    ] {
        let (kind, message) = fixture.failure(code);
        assert_eq!(kind, FailureKind::Raised, "{code}");
        assert!(message.starts_with("TypeError"), "{code}: {message}");
    }
}

// === randomness ===

#[test]
fn the_random_stream_comes_from_the_games_seed_and_nothing_else() {
    let draw = |seed: &[u8]| {
        let mut fixture = Fixture::new();
        fixture.settings.random_seed = seed.to_vec();
        fixture.value("import random\n[random.random() for i in range(3)]")
    };
    assert_eq!(draw(b"one"), draw(b"one"));
    assert_ne!(draw(b"one"), draw(b"two"));
}

// === the interpreter's thread ===

#[test]
fn one_engine_serves_many_sessions() {
    let mut engine = ScriptEngine::new();
    let mut world = StandInWorld::default();
    let settings = RunSettings::default();
    let mut first = ScriptSession::new(ScriptLimits::default());
    let mut second = ScriptSession::new(ScriptLimits::default());
    engine.run(&mut first, "owner = 'first'", &settings, &mut world);
    engine.run(&mut second, "owner = 'second'", &settings, &mut world);
    let first_owner = engine.run(&mut first, "owner", &settings, &mut world);
    let second_owner = engine.run(&mut second, "owner", &settings, &mut world);
    assert_eq!(first_owner.result.unwrap().repr, "'first'");
    assert_eq!(second_owner.result.unwrap().repr, "'second'");
}

#[test]
fn a_session_reports_what_it_holds() {
    let mut fixture = Fixture::new();
    let empty = fixture.session.memory_bytes().unwrap();
    fixture.run("big = list(range(5000))");
    assert!(fixture.session.memory_bytes().unwrap() > empty + 10_000);
}

// === what an object of the script's own shows ===

const SHOWY: &str = "
class Showy:
    def __init__(self, n):
        self.n = n
    def __repr__(self):
        return f'<showy {self.n}>'
    def __str__(self):
        return f'showy number {self.n}'
";

#[test]
fn a_scripts_own_repr_is_what_a_line_shows() {
    let mut fixture = Fixture::new();
    fixture.run(SHOWY);
    assert_eq!(fixture.value("Showy(1)"), "<showy 1>");
    assert_eq!(fixture.value("[Showy(2), 3]"), "[<showy 2>, 3]");
    assert_eq!(fixture.value("{'a': Showy(4)}"), "{'a': <showy 4>}");
}

#[test]
fn underscore_is_the_last_value_and_asking_about_a_value_leaves_it_so() {
    let mut fixture = Fixture::new();
    fixture.run(SHOWY);
    fixture.run("Showy(7)");
    assert_eq!(fixture.value("_.n"), "7");
    fixture.run("Showy(8)");
    fixture.run("print('nothing new')");
    assert_eq!(fixture.value("_"), "<showy 8>");
}

#[test]
fn a_repr_that_raises_fails_the_line() {
    let mut fixture = Fixture::new();
    fixture.run("class Bad:\n    def __repr__(self): raise ValueError('no picture')");
    let (kind, message) = fixture.failure("Bad()");
    assert_eq!(
        (kind, message.as_str()),
        (FailureKind::Raised, "ValueError: no picture")
    );
    assert_eq!(fixture.value("1 + 1"), "2");
}

#[test]
fn a_place_that_needs_a_value_says_how_the_session_turns_its_object_into_one() {
    let mut fixture = Fixture::new();
    fixture.run(SHOWY);
    fixture.run("def number_of(thing): return thing.n * 10");
    fixture.settings.value_through = Some("number_of".to_owned());
    let returned = fixture.run("Showy(4)").result.unwrap();
    assert_eq!(returned.value, Some(ScriptValue::Integer(40)));
    // plain data is not passed through it
    let returned = fixture.run("5").result.unwrap();
    assert_eq!(returned.value, Some(ScriptValue::Integer(5)));
}

#[test]
fn what_a_script_prints_while_it_is_looked_at_is_collected_too() {
    let mut fixture = Fixture::new();
    fixture.run(
        "class Loud:\n    def __repr__(self):\n        print('looking')\n        return 'loud'",
    );
    let outcome = fixture.run("print('making')\nLoud()");
    assert_eq!(outcome.printed, "making\nlooking\n");
    assert_eq!(outcome.result.unwrap().repr, "loud");
}

#[test]
fn what_is_printed_before_a_call_is_handed_over_before_it() {
    let mut fixture = Fixture::new();
    let outcome =
        fixture.run("print('one')\nprint('two', end='')\nserver.players.all()\nprint('three')");
    assert_eq!(
        fixture.world.heard,
        ["printed \"one\\ntwo\"", "call all", "printed \"three\\n\""]
    );
    assert_eq!(outcome.printed, "one\ntwothree\n");
}

#[test]
fn the_printing_allowance_is_for_the_whole_run_however_it_is_handed_over() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        printed_bytes: 100,
        ..ScriptLimits::default()
    });
    let (kind, _) =
        fixture.failure("for i in range(50):\n    print('xxxxxxxxxx')\n    server.players.all()");
    assert_eq!(kind, FailureKind::OutOfMemory);
}

// === a prelude ===

fn with_prelude(prelude: &str) -> Fixture {
    let mut fixture = Fixture::new();
    fixture.session = ScriptSession::with_prelude(ScriptLimits::default(), prelude.into());
    fixture
}

#[test]
fn a_prelude_gives_every_session_its_definitions() {
    let mut fixture = with_prelude("def double(n): return n * 2\nstart = 21");
    assert_eq!(fixture.value("double(start)"), "42");
    // once: what the script changed stays
    fixture.run("start = 1");
    assert_eq!(fixture.value("double(start)"), "2");
}

#[test]
fn a_prelude_is_not_the_scripts_last_value_and_its_steps_are_not_the_lines() {
    let mut fixture = with_prelude("filler = [n for n in range(2000)]\nlen(filler)");
    let outcome = fixture.run("1");
    assert!(outcome.steps < 100, "{}", outcome.steps);
    let (_, message) = fixture.failure("something_never_defined");
    assert!(message.starts_with("NameError"), "{message}");
}

#[test]
fn a_prelude_cannot_ask_the_game() {
    let mut fixture = with_prelude("early = server");
    let (_, message) = fixture.failure("1");
    assert!(
        message.starts_with("the session could not be prepared: NameError"),
        "{message}"
    );
    assert!(fixture.world.asked.is_empty(), "{:?}", fixture.world.asked);
}

#[test]
fn each_session_is_held_to_its_own_limits() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        printed_bytes: 4,
        ..ScriptLimits::default()
    });
    assert_eq!(fixture.run("print('abc')").printed, "abc\n");
    // another session on the same engine, with room for more
    fixture.session = ScriptSession::new(ScriptLimits::default());
    assert_eq!(fixture.run("print('abcdefgh')").printed, "abcdefgh\n");
}
