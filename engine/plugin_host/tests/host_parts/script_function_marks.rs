//! Marks: a shared function that runs with its owner's power, cut to what the owner listed
//! (`docs/specs/scripting-functions-review.md` F4, F5, F7 to F9 and F13; `scripting-spec.md` 9.4). `root` (`player`) is
//! root and may use `/warp`; `second` (`player_2`) may run code and is no op, so may not. `/number`, `/ship push` and
//! `/level` are for everyone.

use plugin_host::{RuleKeeper, Rules};

use super::script_commands::{calling, calling_in, calling_with, quietly, run_as_op, said};
use super::*;

pub(super) fn short_key(number: u8) -> String {
    key_of(number).to_string()[..8].to_owned()
}

/// What a command says to the one who typed it; what the other is told is thrown away.
pub(super) fn command(
    rig: &mut Rig,
    client: &mut Client,
    other: &mut Client,
    line: &str,
) -> Vec<String> {
    let lines = said(rig, client, line);
    let _ = other.replies();
    lines
}

/// A command that says one thing.
pub(super) fn one(rig: &mut Rig, client: &mut Client, other: &mut Client, line: &str) -> String {
    let lines = command(rig, client, other, line);
    assert_eq!(lines.len(), 1, "{line}: {lines:?}");
    lines.into_iter().next().unwrap()
}

/// `owner` defines `name` with this source and shares it.
pub(super) fn share(
    rig: &mut Rig,
    owner: &mut Client,
    other: &mut Client,
    name: &str,
    source: &str,
) {
    quietly(rig, owner, &format!(">{source}"));
    quietly(
        rig,
        owner,
        &format!(">{name}_it = server.shared_functions.create('{name}')"),
    );
    let _ = other.replies();
}

/// Says what `/warp` and `/number` did for it.
const BOTH: &str = "def both():\n    w = commands.warp()\n    n = commands.number()\n    return [(w.ok, w.message), (n.ok, n.message)]";
const WARP: &str = "def warp_there():\n    r = commands.warp()\n    return (r.ok, r.message)";

const WARPED: &str = "(True, 'warped')";
const FOR_OPS: &str = "(False, 'you may not use /warp: it is for ops')";

// === what a mark does ===

#[test]
fn a_marked_function_runs_with_its_owners_power_cut_to_what_the_mark_lists() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "both", BOTH);
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function mark both warp"
        ),
        "both is marked: it runs with your power, for test:warp"
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner both",
    );
    // /warp is the owner's to give; /number is everyone's, and still not in the list
    let cut = [
        "warped",
        "[(True, 'warped'), (False, 'you may not use /number: the mark of both does not cover it')]",
    ];
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call both"),
        cut
    );
    // the same from code, and the same for the owner: a marked function behaves alike for all who call it
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            ">r = server.shared_functions.get_by_name('both')()"
        ),
        ["warped"]
    );
    assert_eq!(said(&mut rig, &mut root, "/shared_function call both"), cut);
}

#[test]
fn a_function_says_whether_it_is_marked_to_whoever_may_look_at_it() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "both", BOTH);
    let ask = ">server.shared_functions.get_by_name('both').is_marked()";
    // one who holds nothing of it is told nothing of it, as with `/shared_function rules`
    assert_eq!(
        said(&mut rig, &mut second, ask),
        [format!(
            "PermissionError: you may not look at both: it is {}'s",
            short_key(1)
        )]
    );
    assert_eq!(said(&mut rig, &mut root, ask), ["False"]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call both",
    );
    assert_eq!(said(&mut rig, &mut second, ask), ["False"]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark both warp",
    );
    assert_eq!(said(&mut rig, &mut second, ask), ["True"]);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function unmark both",
    );
    assert_eq!(said(&mut rig, &mut root, ask), ["False"]);
    // a loan is no mark
    quietly(
        &mut rig,
        &mut root,
        ">score = server.shared_variables.create('score', 0)",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function lend both read score",
    );
    assert_eq!(said(&mut rig, &mut root, ask), ["False"]);
}

#[test]
fn the_verb_needed_follows_the_mark_so_that_whose_power_is_used_never_changes_unsaid() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    let grant = "/shared_function grant player_2 call warp_there";
    command(&mut rig, &mut root, &mut second, grant);
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        [FOR_OPS]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        [
            "you may not call warp_there: it is marked, so calling it takes call_as_owner, and you hold call"
        ]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner warp_there",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["warped", WARPED]
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function unmark warp_there"
        ),
        "warp_there is no longer marked: it runs with the power of whoever calls it"
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        [FOR_OPS]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function revoke player_2 call warp_there",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        [
            "you may not call warp_there: it is not marked, so calling it takes call, and you hold call_as_owner"
        ]
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function unmark warp_there"
        ),
        "warp_there is not marked"
    );
}

#[test]
fn only_the_owner_marks_and_gives_call_as_owner_and_root_may_unmark() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            "/shared_function mark warp_there warp"
        ),
        [format!(
            "only its owner marks warp_there: it is {}'s",
            short_key(1)
        )]
    );
    for verb in ["share", "write", "call_as_owner"] {
        command(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/shared_function grant player_2 {verb} warp_there"),
        );
    }
    assert_eq!(
        said(
            &mut rig,
            &mut second,
            "/shared_function grant everyone call_as_owner warp_there"
        ),
        [format!(
            "only its owner grants call_as_owner of warp_there: it is {}'s",
            short_key(1)
        )]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function unmark warp_there"),
        [format!(
            "you may not unmark warp_there: it is {}'s",
            short_key(1)
        )]
    );
    // another's: root may not mark it, and may take its mark away
    share(
        &mut rig,
        &mut second,
        &mut root,
        "mine",
        "def mine(): return 1",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function mark mine warp"
        ),
        format!("only its owner marks mine: it is {}'s", short_key(2))
    );
    command(
        &mut rig,
        &mut second,
        &mut root,
        "/shared_function mark mine warp",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function unmark mine"
        ),
        "mine is no longer marked: it runs with the power of whoever calls it"
    );
}

#[test]
fn a_mark_names_commands_one_by_one_or_all_below_one() {
    let (mut rig, mut root, mut second) = calling();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "move",
        "def move():\n    return [commands.ship.push(1, 2, 3).ok, commands.level.go('x').ok, commands.level().ok]",
    );
    for wide in ["test:*", "class:change", "*"] {
        assert_eq!(
            one(
                &mut rig,
                &mut root,
                &mut second,
                &format!("/shared_function mark move {wide}")
            ),
            format!(
                "a mark names commands one by one or all below one (ship.*), not a pack, a class or everything: {wide}"
            )
        );
    }
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function mark move warp perm.grant"
        ),
        "no function may use perm.grant: it changes who may do what"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function mark move nonsense"
        ),
        "there is no command nonsense; /help lists them"
    );
    // what was refused left nothing marked
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function unmark move"
        ),
        "move is not marked"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function mark move ship.* level"
        ),
        "move is marked: it runs with your power, for test:level, test:ship.*"
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner move",
    );
    // (`level` is /level alone, and not /level go: an allow does not go down, as /perm has it)
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call move"),
        ["pushed 1 2 3", "here", "[True, False, True]"]
    );
    assert_eq!(
        command(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function rules move"
        )
        .iter()
        .filter(|line| line.contains("marked"))
        .collect::<Vec<_>>(),
        ["move is marked: it runs with its owner's power, for test:level, test:ship.*"]
    );
}

#[test]
fn the_power_is_what_the_owner_holds_when_it_is_called() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut second, &mut root, "warp_there", WARP);
    // (they may not warp themselves: marking it is allowed, and gives nothing yet)
    command(
        &mut rig,
        &mut second,
        &mut root,
        "/shared_function mark warp_there warp",
    );
    let nothing = "(False, 'you may not use /warp: the owner of warp_there may not use it')";
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        [nothing]
    );
    // not even root gets more through it than its owner holds: the power used is the owner's instead of the caller's
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call warp_there"),
        [nothing]
    );
    run_as_op(&mut rig, &mut root, &mut second);
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["warped", WARPED]
    );
    command(&mut rig, &mut root, &mut second, "/perm ban player_2 warp");
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call warp_there"),
        [nothing]
    );
}

#[test]
fn a_ban_on_the_caller_holds_inside_a_marked_function() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner warp_there",
    );
    command(&mut rig, &mut root, &mut second, "/perm ban player_2 warp");
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["(False, 'you may not use /warp: you are banned from it')"]
    );
}

#[test]
fn what_a_marked_function_reads_of_others_is_what_its_mark_lists_and_may_still_asks_of_the_caller()
{
    let (mut rig, mut root, mut second) = calling();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "peek",
        "def peek(): return (get_calling_player().may('warp'), server.players.get_by_nickname('player').may('warp'))",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call peek",
    );
    let unmarked = said(&mut rig, &mut second, "/shared_function call peek");
    assert!(
        unmarked[0].contains("you may not read what another player may do"),
        "{unmarked:?}"
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark peek engine:script.observe_other_players",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner peek",
    );
    // the check on a target stays the caller's own, whatever the function runs with
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call peek"),
        ["(False, True)"]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark peek warp",
    );
    run_as_op(&mut rig, &mut root, &mut second);
    let instead = said(&mut rig, &mut second, "/shared_function call peek");
    assert!(
        instead[0].contains("the mark of peek does not cover it"),
        "an op reads others, and not through a mark that does not list it: {instead:?}"
    );
}

#[test]
fn a_marked_function_does_not_turn_text_into_code() {
    let (mut rig, mut root, mut second) = calling();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "work_out",
        "def work_out(text): return eval(text)",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call work_out",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call work_out 6*7"),
        ["42"]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark work_out warp",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner work_out",
    );
    let refused = said(
        &mut rig,
        &mut second,
        "/shared_function call work_out commands.warp()",
    );
    assert_eq!(
        refused,
        [
            "shared function work_out failed: RuntimeError: compiling code while it runs is turned off here (eval, exec and the like)"
        ]
    );
}

#[test]
fn a_marked_function_hands_its_mark_to_nothing_it_calls() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    share(
        &mut rig,
        &mut root,
        &mut second,
        "through",
        "def through(): return server.shared_functions.get_by_name('warp_there')()",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark through warp shared_function.call",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner through",
    );
    let nothing_of_it = said(&mut rig, &mut second, "/shared_function call through");
    assert!(
        nothing_of_it[0].contains("you may not call warp_there"),
        "what it calls is called by the caller, who holds nothing of it: {nothing_of_it:?}"
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call warp_there",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call through"),
        [FOR_OPS]
    );
}

#[test]
fn no_function_changes_who_may_do_what() {
    let (mut rig, mut root, mut second) = calling();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "grab",
        "def grab():\n    return [commands.perm.grant('player_2', 'warp').message, commands.shared_function.grant('player_2', 'write', 'grab').message]",
    );
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call grab"),
        [
            "['you may not use /perm grant: a shared function may not change who may do what', \
             'you may not use /shared_function grant: a shared function may not change who may do what']"
        ]
    );
    // the same line typed by root does it
    assert_eq!(
        command(
            &mut rig,
            &mut root,
            &mut second,
            ">r = commands.perm.grant('player_2', 'warp')"
        )
        .len(),
        1
    );
}

#[test]
fn a_function_calls_only_functions_of_its_own_owner() {
    let (mut rig, mut root, mut second) = calling();
    share(
        &mut rig,
        &mut second,
        &mut root,
        "helper",
        "def helper(): return 1",
    );
    share(
        &mut rig,
        &mut root,
        &mut second,
        "use_it",
        "def use_it(): return server.shared_functions.get_by_name('helper')()",
    );
    let only_ones_own =
        "use_it may not call helper: a function calls only functions of its own owner";
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call use_it"),
        [format!(
            "shared function use_it failed: PermissionError: {only_ones_own}"
        )]
    );
    // and by the command
    share(
        &mut rig,
        &mut root,
        &mut second,
        "by_command",
        "def by_command(): return commands.shared_function.call('helper').message",
    );
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call by_command"),
        ["by_command may not call helper: a function calls only functions of its own owner"]
    );
}

#[test]
fn a_function_cannot_delete_a_shared_function() {
    let (mut rig, mut root, mut second) = calling();
    share(
        &mut rig,
        &mut root,
        &mut second,
        "one",
        "def one(): return 1",
    );
    share(
        &mut rig,
        &mut root,
        &mut second,
        "undo",
        "def undo(): server.shared_functions.get_by_name('one').delete_shared_copy()",
    );
    assert_eq!(
        said(&mut rig, &mut root, "/shared_function call undo"),
        [
            "shared function undo failed: PermissionError: a shared function cannot make or change shared functions"
        ]
    );
}

#[test]
fn an_edit_by_anyone_but_the_owner_clears_the_mark() {
    let (mut rig, mut root, mut second) = calling();
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    for verb in ["write", "call_as_owner"] {
        command(
            &mut rig,
            &mut root,
            &mut second,
            &format!("/shared_function grant player_2 {verb} warp_there"),
        );
    }
    // the owner's own change keeps it
    quietly(
        &mut rig,
        &mut root,
        ">def warp_there(): return commands.warp().message",
    );
    quietly(&mut rig, &mut root, ">warp_there_it.update_shared_copy()");
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["warped", "warped"]
    );
    // another's takes it away
    quietly(
        &mut rig,
        &mut second,
        ">def warp_there(): return 'mine now'",
    );
    quietly(
        &mut rig,
        &mut second,
        ">server.shared_functions.get_by_name('warp_there').update_shared_copy()",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function unmark warp_there"
        ),
        "warp_there is not marked"
    );
}

#[test]
fn deleting_a_function_takes_its_mark_and_its_remembered_calls_with_it() {
    let kept = KeptPowers::default();
    let (mut rig, mut root, mut second) = calling_with(kept.rules_with(""));
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    said(&mut rig, &mut root, "/shared_function call warp_there");
    quietly(&mut rig, &mut root, ">warp_there_it.delete_shared_copy()");
    assert!(!kept.last().contains("warp_there"), "{}", kept.last());
    quietly(
        &mut rig,
        &mut root,
        ">warp_there_it = server.shared_functions.create('warp_there')",
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function unmark warp_there"
        ),
        "warp_there is not marked"
    );
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function calls warp_there"
        ),
        "no call of warp_there is remembered"
    );
}

// === what is written down ===

/// What a program that runs a server is handed of the marks.
#[derive(Clone, Default)]
pub(super) struct KeptPowers {
    pub(super) texts: Log,
    pub(super) notes: Log,
    /// Why the marks cannot be written, if they cannot.
    failure: Option<&'static str>,
}

impl RuleKeeper for KeptPowers {
    fn keep(&mut self, _rules: &str) -> Result<(), String> {
        Ok(())
    }

    fn record(&mut self, _line: &str) -> Result<(), String> {
        Ok(())
    }

    fn keep_function_powers(&mut self, marks: &str) -> Result<(), String> {
        note(&self.texts, marks.to_owned());
        self.failure.map_or(Ok(()), |why| Err(why.to_owned()))
    }

    fn note(&mut self, line: &str) {
        note(&self.notes, line.to_owned());
    }
}

impl KeptPowers {
    pub(super) fn last(&self) -> String {
        lines(&self.texts).pop().expect("the marks were written")
    }

    /// The rules of a server that starts with these marks.
    pub(super) fn rules_with(&self, text: &str) -> Rules {
        Rules::none()
            .with_function_powers(text)
            .unwrap()
            .kept_by(Box::new(self.clone()))
    }
}

#[test]
fn each_call_of_a_marked_function_is_noted_on_behalf_of_the_caller() {
    let kept = KeptPowers::default();
    let (mut rig, mut root, mut second) = calling_with(kept.rules_with(""));
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    for line in [
        "/shared_function grant player_2 call warp_there",
        "/shared_function grant player_2 call_as_owner warp_there",
    ] {
        command(&mut rig, &mut root, &mut second, line);
    }
    // an unmarked call is the caller's own business
    said(&mut rig, &mut second, "/shared_function call warp_there");
    assert_eq!(lines(&kept.notes), Vec::<String>::new());
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function calls warp_there"
        ),
        "no call of warp_there is remembered"
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    said(&mut rig, &mut second, "/shared_function call warp_there");
    said(&mut rig, &mut root, "/shared_function call warp_there");
    let noted = |who: u8, name: &str| {
        format!(
            "function warp_there of {} on behalf of {name} ({})",
            short_key(1),
            short_key(who)
        )
    };
    assert_eq!(
        lines(&kept.notes),
        [noted(2, "player_2"), noted(1, "player")]
    );
    let calls = command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function calls warp_there",
    );
    assert_eq!(calls.len(), 2, "{calls:?}");
    for (line, (name, who)) in calls.iter().zip([("player_2", 2), ("player", 1)]) {
        assert!(line.starts_with("tick "), "{line}");
        assert!(
            line.ends_with(&format!(": on behalf of {name} ({})", short_key(who))),
            "{line}"
        );
    }
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function calls warp_there"),
        [format!(
            "you may not see the calls of warp_there: it is {}'s",
            short_key(1)
        )]
    );
}

#[test]
fn marks_are_kept_by_the_server_and_a_world_carries_none() {
    let kept = KeptPowers::default();
    let (mut rig, mut root, mut second) = calling_with(kept.rules_with(""));
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner warp_there",
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function mark warp_there warp",
    );
    let marks = kept.last();
    drop((root, second));
    let restart = |rig: Rig, marks: &str| {
        let kept = KeptPowers::default();
        let mut rig = calling_in(rig.server.into_world(), kept.rules_with(marks));
        let root = rig.join();
        let second = rig.join();
        rig.server.step();
        (rig, root, second, kept)
    };
    let (mut rig, _root, mut second, noted) = restart(rig, &marks);
    let _ = second.replies();
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["warped", WARPED]
    );
    assert_eq!(lines(&noted.texts), Vec::<String>::new(), "nothing changed");
    // the same world in a server that keeps no such mark has no power in it
    let (mut rig, _root, mut second, _) = restart(rig, "");
    let _ = second.replies();
    let no_mark = "you may not call warp_there: it is not marked, so calling it takes call, and you hold call_as_owner";
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        [no_mark]
    );
    // a mark of a source or an owner that the world does not have is dropped when the server starts, and said
    assert!(marks.contains("commands.warp()"), "{marks}");
    for stale in [
        marks.replace("commands.warp()", "commands.number()"),
        marks.replace(&key_of(1).to_string(), &key_of(2).to_string()),
    ] {
        let (mut after, _root, mut second, noted) = restart(rig, &stale);
        let _ = second.replies();
        assert_eq!(
            said(&mut after, &mut second, "/shared_function call warp_there"),
            [no_mark]
        );
        assert_eq!(
            lines(&noted.notes),
            [
                "what shared function warp_there was given by its owner is gone: the world has no function of that name with the source and the owner it was given to"
            ]
        );
        assert!(!noted.last().contains("warp_there"), "{}", noted.last());
        rig = after;
    }
}

#[test]
fn a_line_of_the_marks_that_cannot_be_read_is_an_error_that_names_it() {
    let error = Rules::none()
        .with_function_powers("# marks\nnonsense\n")
        .unwrap_err();
    assert!(error.contains("line 2"), "{error}");
}

#[test]
fn a_mark_that_cannot_be_written_stands_until_the_server_stops_and_that_is_said() {
    let kept = KeptPowers {
        failure: Some("the disk is full"),
        ..KeptPowers::default()
    };
    let (mut rig, mut root, mut second) = calling_with(kept.rules_with(""));
    share(&mut rig, &mut root, &mut second, "warp_there", WARP);
    assert_eq!(
        one(
            &mut rig,
            &mut root,
            &mut second,
            "/shared_function mark warp_there warp"
        ),
        "warp_there is marked: it runs with your power, for test:warp until the server stops, but the marks and loans of functions could not be written: the disk is full"
    );
    assert_eq!(
        lines(&kept.notes),
        ["the marks and loans of functions could not be written: the disk is full"]
    );
    command(
        &mut rig,
        &mut root,
        &mut second,
        "/shared_function grant player_2 call_as_owner warp_there",
    );
    assert_eq!(
        said(&mut rig, &mut second, "/shared_function call warp_there"),
        ["warped", WARPED]
    );
}
