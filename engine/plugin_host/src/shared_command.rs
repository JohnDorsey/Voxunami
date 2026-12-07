//! `/shared_variable` and `/shared_function`: who may do what with the variables and the functions scripts keep on the
//! server (`docs/specs/scripting-sharing-review.md` V5 to V8, `scripting-functions-review.md` F3 to F5 and F13). The values
//! and the sources are written by code (`shared.py`); who may, and which functions are marked, is said here.
//!
//! The commands are for everyone: what each of their subcommands may do with a thing is a matter of that thing.

use std::collections::BTreeSet;

use server::ServerWorld;

use crate::command::{Argument, Arguments, CommandClass, CommandNode, CommandSpec};
use crate::function_powers::{Loan, Powers};
use crate::perm_command::for_how_long;
use crate::perm_words::{self, named, subject_shown, time_shown};
use crate::permission::{Actor, Permissions};
use crate::rules::{Effect, Subject, Target};
use crate::scripts::Owner;
use crate::shared_functions::SharedFunctions;
use crate::shared_store::{Asker, Entry, Item, Payload, Refused, SharedStore, Verb, whose};
use crate::shared_variables::SharedVariables;

pub(crate) const SHARED_COMMAND: &str = "shared_variable";
pub(crate) const FUNCTION_COMMAND: &str = "shared_function";

/// What `revoke` takes for every verb.
const EVERY_VERB: &str = "*";

pub(crate) fn spec() -> CommandSpec {
    let who = || Argument::word("who");
    let name = || Argument::word("name");
    let change =
        |called, summary| CommandSpec::new(called, summary).class(CommandClass::Permission);
    CommandSpec::new(
        SHARED_COMMAND,
        "says who may use the variables scripts share",
    )
    .class(CommandClass::Read)
    .subcommand(
        change(
            "grant",
            "lets a player or a group read, write or share one of your shared variables",
        )
        .argument(who())
        .argument(Argument::choice("verb", &["read", "write", "share"]))
        .argument(name())
        .argument(Argument::rest("time").optional())
        .shown_as(&["WHO read|write|share NAME [for TIME]"]),
    )
    .subcommand(
        change("revoke", "takes that back: * for all three")
            .argument(who())
            .argument(Argument::choice(
                "verb",
                &["read", "write", "share", EVERY_VERB],
            ))
            .argument(name()),
    )
    .subcommand(CommandSpec::new(
        "list",
        "lists the shared variables you own or may use",
    ))
    .subcommand(
        CommandSpec::new("rules", "says who holds what on a shared variable").argument(name()),
    )
    .subcommand(
        CommandSpec::new(
            "why",
            "says what someone may do with a shared variable, and why",
        )
        .argument(who())
        .argument(name()),
    )
}

/// `/shared_function`: the same, with the verbs of a function, and a way for one who may not run code to call one.
pub(crate) fn function_spec() -> CommandSpec {
    let who = || Argument::word("who");
    let name = || Argument::word("name");
    let change =
        |called, summary| CommandSpec::new(called, summary).class(CommandClass::Permission);
    CommandSpec::new(
        FUNCTION_COMMAND,
        "says who may call and change the functions scripts share, and calls one",
    )
    .class(CommandClass::Read)
    .subcommand(
        CommandSpec::new(
            "call",
            "calls a shared function, with your own power, or with its owner's if it is marked",
        )
        .class(CommandClass::Automation)
        .argument(name())
        .argument(Argument::rest("words").optional())
        .shown_as(&["NAME [WORDS...]"]),
    )
    .subcommand(
        change(
            "grant",
            "lets a player or a group call, change or share one of your shared functions",
        )
        .argument(who())
        .argument(Argument::choice(
            "verb",
            &["call", "call_as_owner", "write", "share"],
        ))
        .argument(name())
        .argument(Argument::rest("time").optional())
        .shown_as(&["WHO call|call_as_owner|write|share NAME [for TIME]"]),
    )
    .subcommand(
        change("revoke", "takes that back: * for all four")
            .argument(who())
            .argument(Argument::choice(
                "verb",
                &["call", "call_as_owner", "write", "share", EVERY_VERB],
            ))
            .argument(name()),
    )
    .subcommand(
        change(
            "mark",
            "lets one of your shared functions use your power, for the commands you name",
        )
        .argument(name())
        .argument(Argument::rest("what"))
        .shown_as(&["NAME WHAT..."]),
    )
    .subcommand(change("unmark", "takes the mark of a shared function away").argument(name()))
    .subcommand(
        change(
            "lend",
            "lets one of your shared functions read or write a shared variable for whoever calls it",
        )
        .argument(name())
        .argument(Argument::choice("verb", &["read", "write"]))
        .argument(Argument::word("variable")),
    )
    .subcommand(
        change("take_back", "takes that back: * for both")
            .argument(name())
            .argument(Argument::choice("verb", &["read", "write", EVERY_VERB]))
            .argument(Argument::word("variable")),
    )
    .subcommand(CommandSpec::new(
        "list",
        "lists the shared functions you own or may use",
    ))
    .subcommand(
        CommandSpec::new("rules", "says who holds what on a shared function").argument(name()),
    )
    .subcommand(
        CommandSpec::new(
            "why",
            "says what someone may do with a shared function, and why",
        )
        .argument(who())
        .argument(name()),
    )
    .subcommand(
        CommandSpec::new(
            "calls",
            "says who has called a marked function of yours lately",
        )
        .argument(name()),
    )
}

/// One who does something to shared things, as the store sees them.
pub(crate) fn asker(permissions: &Permissions, actor: &Actor) -> Asker {
    asker_of(
        permissions,
        match actor {
            Actor::Console => Owner::Console,
            Actor::Player { key, .. } => Owner::Player(*key),
        },
    )
}

/// The same of an owner of something, who need not be here.
pub(crate) fn asker_of(permissions: &Permissions, owner: Owner) -> Asker {
    match owner {
        Owner::Console => Asker {
            owner,
            groups: Default::default(),
            unrestricted: true,
        },
        Owner::Player(key) => Asker {
            owner,
            groups: permissions.who(&key).groups,
            unrestricted: permissions.is_root_key(&key),
        },
    }
}

/// Runs a call. The lines are for whoever called.
pub(crate) fn run<P: Payload>(
    store: &mut SharedStore<P>,
    permissions: &Permissions,
    actor: &Actor,
    arguments: &Arguments<'_>,
    world: &ServerWorld,
) -> Result<Vec<String>, String> {
    let words = |refused: Refused| refused.to_string();
    store.usable().map_err(words)?;
    let asker = asker(permissions, actor);
    let now = world.world_tick();
    let subject = |typed: &str| perm_words::subject(permissions, world, typed);
    match arguments.subcommand() {
        ["grant"] => {
            let to = subject(arguments.word(0))?;
            let verb = Verb::from_name(arguments.word(1)).expect("the tree takes only a verb");
            let name = arguments.word(2);
            let usage = format!(
                "/shared_{} grant WHO {} NAME [for TIME]",
                P::KIND.noun,
                verbs_written(P::KIND.verbs)
            );
            let length = for_how_long(arguments.rest(3), &usage)?
                .map(|typed| perm_words::ticks_of(typed, permissions.ticks_per_second()))
                .transpose()?;
            let until = length.map(|length| now.saturating_add(length));
            store
                .grant(&asker, name, to.clone(), verb, until, now)
                .map_err(words)?;
            let for_so_long = length.map_or(String::new(), |length| {
                format!(
                    " for {}",
                    time_shown(length, permissions.ticks_per_second())
                )
            });
            Ok(vec![format!(
                "{} may now {} {name}{for_so_long}",
                subject_shown(world, &to),
                verb.name()
            )])
        }
        ["revoke"] => {
            let from = subject(arguments.word(0))?;
            let verbs = match arguments.word(1) {
                EVERY_VERB => P::KIND.verbs.to_vec(),
                one => vec![Verb::from_name(one).expect("the tree takes only a verb or *")],
            };
            let name = arguments.word(2);
            let taken = store
                .revoke(&asker, name, &from, &verbs, &actor.to_string(), now)
                .map_err(words)?;
            let who = subject_shown(world, &from);
            Ok(vec![if taken.is_empty() {
                format!("{who} held no grant of that on {name}")
            } else {
                format!("{who} may no longer {} {name}", listed(&taken))
            }])
        }
        ["list"] => {
            let lines: Vec<String> = store
                .listed(&asker, now)
                .map(|(name, serial, owner)| {
                    if owner == asker.owner {
                        return format!("{name}: yours");
                    }
                    let may: Vec<Verb> = P::KIND
                        .verbs
                        .iter()
                        .copied()
                        .filter(|&verb| store.may(&asker, name, serial, verb, now))
                        .collect();
                    format!("{name}: {}; you may {}", whose(owner), listed(&may))
                })
                .collect();
            Ok(if lines.is_empty() {
                vec![format!(
                    "you own no shared {} and may use none",
                    P::KIND.noun
                )]
            } else {
                lines
            })
        }
        ["rules"] => {
            let name = arguments.word(0);
            let variable = looked_at(store, &asker, name, now)?;
            let owner = match variable.owner {
                Owner::Console => "the console's".to_owned(),
                Owner::Player(key) => format!("{}'s", named(world, &key, false)),
            };
            let mut lines = vec![format!("{name} is {owner}")];
            for ((subject, verb), entry) in &variable.entries {
                let who = subject_shown(world, subject);
                match entry {
                    Entry::Granted { until } if entry.holds(now) => lines.push(format!(
                        "{who} may {}{}",
                        verb.name(),
                        left(permissions, *until, now)
                    )),
                    Entry::Granted { .. } => {}
                    Entry::TakenAway(note) => lines.push(format!(
                        "{who} may not {}: {} took it away (tick {})",
                        verb.name(),
                        note.by,
                        note.at
                    )),
                }
            }
            Ok(lines)
        }
        ["why"] => {
            let about = subject(arguments.word(0))?;
            let name = arguments.word(1);
            let variable = looked_at(store, &asker, name, now)?;
            Ok(why(variable, name, &about, permissions, world, now))
        }
        other => unreachable!("/shared_{} has no subcommand {other:?}", P::KIND.noun),
    }
}

/// What the function of a name has been given, if that was to its owner and the source it has now.
pub(crate) fn powers_of<'a>(
    store: &SharedFunctions,
    permissions: &'a Permissions,
    name: &str,
) -> Option<&'a Powers> {
    let function = store.get(name).ok()?;
    permissions
        .function_powers()
        .of(name, function.owner, &function.payload.0)
}

/// The same, of a function that is marked.
pub(crate) fn mark_of<'a>(
    store: &SharedFunctions,
    permissions: &'a Permissions,
    name: &str,
) -> Option<&'a Powers> {
    powers_of(store, permissions, name).filter(|powers| powers.ceiling.is_some())
}

/// What `/shared_function rules` says of what the function of a name was given: its mark, and the loans of variables that
/// are still there.
pub(crate) fn powers_said(
    store: &SharedFunctions,
    variables: &SharedVariables,
    permissions: &Permissions,
    name: &str,
) -> Vec<String> {
    let Some(powers) = powers_of(store, permissions, name) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if powers.ceiling.is_some() {
        lines.push(format!(
            "{name} is marked: it runs with its owner's power, for {}",
            powers.ceiling_written()
        ));
    }
    let lent: Vec<String> = powers
        .loans
        .iter()
        .filter(|loan| variables.the_one(&loan.variable, loan.serial).is_ok())
        .map(|loan| format!("{} {}", loan.verb.name(), loan.variable))
        .collect();
    if !lent.is_empty() {
        lines.push(format!("{name} is lent: {}", lent.join(", ")));
    }
    lines
}

/// What `/shared_variable rules` says of the functions the variable of a name is lent to.
pub(crate) fn loans_of_variable(
    functions: &SharedFunctions,
    variables: &SharedVariables,
    permissions: &Permissions,
    variable: &str,
    now: u64,
) -> Vec<String> {
    let Ok((serial, _)) = variables.find(variable) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for (function, _) in permissions.function_powers().all() {
        let Some(powers) = powers_of(functions, permissions, function) else {
            continue;
        };
        let lender = asker_of(permissions, powers.owner);
        let (stands, empty): (Vec<Verb>, Vec<Verb>) = powers
            .loans
            .iter()
            .filter(|loan| loan.variable == variable && loan.serial == serial)
            .map(|loan| loan.verb)
            .partition(|&verb| variables.may_pass_on(&lender, variable, serial, verb, now));
        if !stands.is_empty() {
            lines.push(format!(
                "shared function {function} may {} it for whoever calls it",
                both(&stands)
            ));
        }
        if !empty.is_empty() {
            lines.push(format!(
                "shared function {function} was lent {} of it, which gives nothing: its owner may not hand that on now",
                both(&empty)
            ));
        }
    }
    lines
}

/// `read and write`.
fn both(verbs: &[Verb]) -> String {
    verbs
        .iter()
        .map(|verb| verb.name())
        .collect::<Vec<_>>()
        .join(" and ")
}

/// `/shared_function mark`, `unmark`, `lend`, `take_back` and `calls`. `nodes` are all the commands of the server.
pub(crate) fn run_powers(
    (store, variables): (&SharedFunctions, &SharedVariables),
    permissions: &mut Permissions,
    actor: &Actor,
    arguments: &Arguments<'_>,
    nodes: &[CommandNode],
    world: &ServerWorld,
) -> Result<Vec<String>, String> {
    let words = |refused: Refused| refused.to_string();
    store.usable().map_err(words)?;
    let asker = asker(permissions, actor);
    let now = world.world_tick();
    let name = arguments.word(0);
    let function = store.get(name).map_err(words)?;
    // the owner's, and what root and the console may do besides marking
    let theirs_or_roots = |doing| {
        if asker.unrestricted || asker.owner == function.owner {
            Ok(())
        } else {
            Err(words(Refused::MayNot {
                name: name.to_owned(),
                doing,
                owner: function.owner,
                taken: None,
            }))
        }
    };
    match arguments.subcommand() {
        ["mark"] => {
            if asker.owner != function.owner {
                return Err(words(Refused::OnlyTheOwner {
                    name: name.to_owned(),
                    doing: "marks",
                    owner: function.owner,
                }));
            }
            let (owner, source) = (function.owner, function.payload.0.clone());
            let ceiling = arguments
                .rest(1)
                .iter()
                .map(|typed| ceiling_of(typed, nodes))
                .collect::<Result<BTreeSet<_>, _>>()?;
            let mut written: Vec<String> = ceiling.iter().map(Target::to_string).collect();
            written.sort();
            let covered = written.join(", ");
            let done = format!("{name} is marked: it runs with your power, for {covered}");
            permissions
                .change_function_powers(
                    now,
                    actor,
                    &format!("marked shared function {name} for {covered}"),
                    |powers| powers.mark(name, owner, &source, ceiling),
                )
                .map_err(|ending| format!("{done}{ending}"))?;
            Ok(vec![done])
        }
        ["unmark"] => {
            theirs_or_roots("unmark")?;
            if mark_of(store, permissions, name).is_none() {
                return Ok(vec![format!("{name} is not marked")]);
            }
            let done =
                format!("{name} is no longer marked: it runs with the power of whoever calls it");
            permissions
                .change_function_powers(
                    now,
                    actor,
                    &format!("unmarked shared function {name}"),
                    |powers| powers.unmark(name),
                )
                .map_err(|ending| format!("{done}{ending}"))?;
            Ok(vec![done])
        }
        ["lend"] => {
            if asker.owner != function.owner {
                return Err(words(Refused::OnlyTheOwner {
                    name: name.to_owned(),
                    doing: "lends to",
                    owner: function.owner,
                }));
            }
            let verb = Verb::from_name(arguments.word(1)).expect("the tree takes only a verb");
            let variable = arguments.word(2);
            variables.usable().map_err(words)?;
            let (serial, _) = variables.find(variable).map_err(words)?;
            // (lending hands the right on to whoever may call, so it takes what granting it takes)
            if !variables.may_pass_on(&asker, variable, serial, verb, now) {
                return Err(format!(
                    "you may not lend {} of {variable}: that takes owning it, or share and {} of it",
                    verb.name(),
                    verb.name()
                ));
            }
            let (owner, source) = (function.owner, function.payload.0.clone());
            let loan = Loan {
                variable: variable.to_owned(),
                serial,
                verb,
            };
            let done = format!(
                "{name} may now {} {variable} for whoever calls it",
                verb.name()
            );
            permissions
                .change_function_powers(
                    now,
                    actor,
                    &format!(
                        "lent {} of shared variable {variable} to shared function {name}",
                        verb.name()
                    ),
                    |powers| powers.lend(name, owner, &source, loan),
                )
                .map_err(|ending| format!("{done}{ending}"))?;
            Ok(vec![done])
        }
        ["take_back"] => {
            theirs_or_roots("take back from")?;
            let verbs = match arguments.word(1) {
                EVERY_VERB => Verb::LENT.to_vec(),
                one => vec![Verb::from_name(one).expect("the tree takes only a verb or *")],
            };
            let variable = arguments.word(2);
            let had: Vec<Verb> = powers_of(store, permissions, name)
                .into_iter()
                .flat_map(|powers| &powers.loans)
                .filter(|loan| loan.variable == variable && verbs.contains(&loan.verb))
                .map(|loan| loan.verb)
                .collect();
            if had.is_empty() {
                return Ok(vec![format!(
                    "{name} was lent nothing of that of {variable}"
                )]);
            }
            let done = format!(
                "{name} may no longer {} {variable} for whoever calls it",
                both(&had)
            );
            permissions
                .change_function_powers(
                    now,
                    actor,
                    &format!(
                        "took {} of shared variable {variable} back from shared function {name}",
                        both(&had)
                    ),
                    |powers| {
                        powers.take_back(name, variable, &had);
                    },
                )
                .map_err(|ending| format!("{done}{ending}"))?;
            Ok(vec![done])
        }
        ["calls"] => {
            theirs_or_roots("see the calls of")?;
            let lines: Vec<String> = permissions
                .function_powers()
                .calls_of(name)
                .map(|call| format!("tick {}: on behalf of {}", call.when, call.caller))
                .collect();
            Ok(if lines.is_empty() {
                vec![format!("no call of {name} is remembered")]
            } else {
                lines
            })
        }
        other => unreachable!("/shared_function has no subcommand {other:?} of marks and loans"),
    }
}

/// One thing a mark covers, as typed. A mark names commands one by one or all below one, and none that changes who may do
/// what, which no function may.
fn ceiling_of(typed: &str, nodes: &[CommandNode]) -> Result<Target, String> {
    let target = perm_words::target(typed, nodes)?;
    if !matches!(target, Target::Command(_) | Target::Below(_)) {
        return Err(format!(
            "a mark names commands one by one or all below one (ship.*), not a pack, a class or everything: {typed}"
        ));
    }
    perm_words::check_it_names_something(&target, Effect::Allow, nodes)?;
    let changes_nothing_of_rights = nodes.iter().any(|node| {
        let asked = node.asked();
        node.runs
            && asked.class != CommandClass::Permission
            && target.covers(&asked.id, asked.class, Effect::Allow)
    });
    if !changes_nothing_of_rights {
        return Err(format!(
            "no function may use {typed}: it changes who may do what"
        ));
    }
    Ok(target)
}

/// The variable of a name, for one who may look at who holds what on it: its owner, who holds anything on it, root and
/// the console.
fn looked_at<'store, P: Payload>(
    store: &'store SharedStore<P>,
    asker: &Asker,
    name: &str,
    now: u64,
) -> Result<&'store Item<P>, String> {
    let variable = store.get(name).map_err(|refused| refused.to_string())?;
    if variable.is_known_to(asker, now) {
        Ok(variable)
    } else {
        Err(Refused::MayNot {
            name: name.to_owned(),
            doing: "look at",
            owner: variable.owner,
            taken: None,
        }
        .to_string())
    }
}

/// A line for each verb: whether `about` may, and what says so.
fn why<P: Payload>(
    variable: &Item<P>,
    name: &str,
    about: &Subject,
    permissions: &Permissions,
    world: &ServerWorld,
    now: u64,
) -> Vec<String> {
    let shown = subject_shown(world, about);
    // the grants that are about them: everyone's, their groups' and their own
    let (theirs, root, groups) = match about {
        Subject::Everyone => (false, false, Default::default()),
        Subject::Group(group) => (false, false, [group.clone()].into()),
        Subject::Player(key) => (
            variable.owner == Owner::Player(*key),
            permissions.is_root_key(key),
            permissions.who(key).groups,
        ),
    };
    let is_about = |subject: &Subject| match subject {
        Subject::Everyone => true,
        Subject::Group(group) => groups.contains(group),
        Subject::Player(key) => *about == Subject::Player(*key),
    };
    let mut lines = vec![format!("{shown} and {name}:")];
    for &verb in P::KIND.verbs {
        let written = || {
            variable
                .entries
                .iter()
                .filter(|((subject, of), _)| *of == verb && is_about(subject))
        };
        let answer = if theirs {
            "yes, it is theirs".to_owned()
        } else if root {
            "yes, they are root".to_owned()
        } else if let Some(((subject, _), until)) = written().find_map(|(key, entry)| match entry {
            Entry::Granted { until } if entry.holds(now) => Some((key, *until)),
            _ => None,
        }) {
            format!(
                "yes, {} may{}",
                subject_shown(world, subject),
                left(permissions, until, now)
            )
        } else if let Some(note) = written()
            .filter_map(|(_, entry)| match entry {
                Entry::TakenAway(note) => Some(note),
                Entry::Granted { .. } => None,
            })
            .max_by_key(|note| note.at)
        {
            format!("no, {} took it away (tick {})", note.by, note.at)
        } else {
            "no, nothing grants it".to_owned()
        };
        lines.push(format!("{}: {answer}", verb.name()));
    }
    lines
}

/// ` (for another 59m 59s)`, of a grant that ends.
fn left(permissions: &Permissions, until: Option<u64>, now: u64) -> String {
    until.map_or(String::new(), |until| {
        format!(
            " (for another {})",
            time_shown(until.saturating_sub(now), permissions.ticks_per_second())
        )
    })
}

/// The verbs of a kind as a command line writes them: `read|write|share`.
fn verbs_written(verbs: &[Verb]) -> String {
    verbs
        .iter()
        .map(|verb| verb.name())
        .collect::<Vec<_>>()
        .join("|")
}

fn listed(verbs: &[Verb]) -> String {
    verbs
        .iter()
        .map(|verb| verb.name())
        .collect::<Vec<_>>()
        .join(", ")
}
