//! Asking the game from inside the interpreter's own work: a sort key, the function given to `map`, a script's special
//! methods. The interpreter cannot pause there, so it asks on the spot (the fork's `InlineHost`), and everything has to
//! go as it does anywhere else.

use super::*;

#[test]
fn a_sort_key_reads_the_game() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value(
            "[p.nickname for p in sorted(server.players.all(), key=lambda p: p.nickname, reverse=True)]"
        ),
        "['Blake', 'Alex']"
    );
    assert_eq!(
        fixture.value("ordered = server.players.all()\nordered.sort(key=lambda p: p.nickname)\n[p.nickname for p in ordered]"),
        "['Alex', 'Blake']"
    );
    assert_eq!(
        fixture.value("max(server.players.all(), key=lambda p: p.nickname).nickname"),
        "'Blake'"
    );
    assert_eq!(
        fixture.value("min(server.players.all(), key=lambda p: p.nickname).nickname"),
        "'Alex'"
    );
}

#[test]
fn the_functions_given_to_map_and_filter_read_the_game() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("list(map(lambda p: p.nickname, server.players.all()))"),
        "['Alex', 'Blake']"
    );
    assert_eq!(
        fixture.value(
            "[p.key for p in filter(lambda p: p.nickname == 'Blake', server.players.all())]"
        ),
        "['key2']"
    );
}

#[test]
fn a_method_of_the_game_is_called_there_and_getattr_can_be_the_function_itself() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value(
            "[p.key for p in map(lambda name: server.players.get_by_nickname(name), ['blake', 'alex'])]"
        ),
        "['key2', 'key1']"
    );
    assert_eq!(
        fixture.value("list(map(getattr, server.players.all(), ['nickname', 'nickname']))"),
        "['Alex', 'Blake']"
    );
    // (a method of the game is no value of its own, there or anywhere: it is only called)
    assert_eq!(
        fixture.failure("list(map(getattr, [server.players], ['get_by_nickname']))"),
        fixture.failure("server.players.get_by_nickname")
    );
}

#[test]
fn hasattr_and_getattr_see_what_the_game_has() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("list(map(lambda p: hasattr(p, 'nickname'), server.players.all()))"),
        "[True, True]"
    );
    assert_eq!(
        fixture.value("list(map(lambda p: hasattr(p, 'nothing'), server.players.all()))"),
        "[False, False]"
    );
    assert_eq!(
        fixture.value("list(map(lambda p: getattr(p, 'nothing', 3), server.players.all()))"),
        "[3, 3]"
    );
}

#[test]
fn a_name_the_game_answers_for_can_be_used_there_first() {
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture.value("sorted([2, 1], key=lambda n: n * len(me.nickname))"),
        "[1, 2]"
    );
    assert_eq!(
        fixture
            .world
            .asked
            .iter()
            .filter(|asked| *asked == "global me")
            .count(),
        1
    );
    // it is the game's, so no part of what the session saves
    assert!(
        fixture.session.kept().is_empty(),
        "{:?}",
        fixture.session.kept()
    );
}

#[test]
fn a_scripts_own_special_methods_read_the_game() {
    let mut fixture = Fixture::new();
    fixture.run(
        "class First:
    def __repr__(self):
        return me.nickname
    def __str__(self):
        return 'str of ' + me.nickname
    def __bool__(self):
        return server.ticks > 0
    def __len__(self):
        return server.ticks
    def __eq__(self, other):
        return me.nickname == other",
    );
    assert_eq!(fixture.value("First()"), "Alex");
    assert_eq!(fixture.value("str(First())"), "'str of Alex'");
    assert_eq!(fixture.value("f'{First()}!'"), "'str of Alex!'");
    assert_eq!(fixture.value("bool(First())"), "True");
    assert_eq!(fixture.value("len(First())"), "1200");
    assert_eq!(fixture.value("First() == 'Alex'"), "True");
}

#[test]
fn a_scripts_own_item_methods_ask_the_game() {
    let mut fixture = Fixture::new();
    fixture.run(
        "class Keys:
    def __getitem__(self, name):
        return server.players.get_by_nickname(name).key
    def __setitem__(self, name, count):
        self.last = server.players.count_with([name, count])
keys = Keys()",
    );
    assert_eq!(fixture.value("keys['blake']"), "'key2'");
    assert_eq!(fixture.value("keys['blake'] = 1\nkeys.last"), "2");
}

#[test]
fn a_refusal_there_is_the_same_exception_as_anywhere() {
    let mut fixture = Fixture::new();
    fixture.run(
        "def carried(player):
    try:
        return len(player.inventory)
    except PermissionError:
        return -1",
    );
    assert_eq!(
        fixture.value("list(map(carried, server.players.all()))"),
        "[1, -1]"
    );
    let (kind, message) = fixture.failure("list(map(lambda p: p.inventory, server.players.all()))");
    assert_eq!(kind, FailureKind::Raised);
    assert!(message.starts_with("PermissionError"), "{message}");
}

#[test]
fn what_is_not_there_is_missing_as_it_is_anywhere() {
    let mut fixture = Fixture::new();
    for (inside, outside) in [
        ("list(map(lambda n: me.nothing, [1]))", "me.nothing"),
        ("list(map(lambda n: nowhere, [1]))", "nowhere"),
        ("list(map(lambda n: nowhere(n), [1]))", "nowhere(1)"),
    ] {
        let there = fixture.failure(inside);
        let here = fixture.failure(outside);
        assert_eq!(there, here, "{inside}");
    }
    // and the session is whole afterwards
    assert_eq!(fixture.value("me.nickname"), "'Alex'");
}

#[test]
fn questions_asked_there_count_against_the_runs_allowance_and_stop_it() {
    let mut fixture = Fixture::with_limits(ScriptLimits {
        game_requests_per_run: 5,
        ..ScriptLimits::default()
    });
    let (kind, message) = fixture.failure(
        "try:
    list(map(lambda n: server.ticks, range(100)))
except BaseException:
    pass",
    );
    assert_eq!(kind, FailureKind::TooManyGameRequests, "{message}");
    assert_eq!(fixture.world.asked.len(), 5, "{:?}", fixture.world.asked);
    assert_eq!(fixture.value("1 + 1"), "2");
}

#[test]
fn what_was_printed_is_heard_before_a_call_made_there() {
    let mut fixture = Fixture::new();
    fixture.run(
        "players = server.players
def count(n):
    print('counting', n)
    return players.count_with([n])",
    );
    fixture.world.heard.clear();
    let outcome = fixture.run("print('before')\nlist(map(count, [7, 8]))");
    assert_eq!(outcome.printed, "before\ncounting 7\ncounting 8\n");
    assert_eq!(
        fixture.world.heard,
        [
            "printed \"before\\ncounting 7\\n\"",
            "call count_with",
            "printed \"counting 8\\n\"",
            "call count_with",
        ]
    );
}

#[test]
fn a_prelude_may_not_ask_there_either() {
    for prelude in [
        "list(map(lambda n: me, [1]))",
        "list(map(lambda n: ask_something(), [1]))",
    ] {
        let mut fixture = Fixture::new();
        fixture.session = ScriptSession::with_prelude(ScriptLimits::default(), prelude.into());
        let (_, message) = fixture.failure("1");
        assert!(
            message.starts_with("the session could not be prepared"),
            "{message}"
        );
        assert!(fixture.world.asked.is_empty(), "{:?}", fixture.world.asked);
    }
}
