//! The questions `/perm` answers (scripting-spec.md 7.4): why a player may or may not, what a player may, who may, the rules
//! there are and the latest changes. Each names every rule that decided.

use std::collections::BTreeSet;

use protocol::PlayerKey;
use server::ServerWorld;

use crate::command::CommandNode;
use crate::perm_words::{
    self, cited_shown, find_player, is_dangling, named, subject_shown, time_shown,
};
use crate::permission::{Decision, Permissions, Rule};
use crate::rules::{Cited, EVERYONE, Effect, OPS, Subject, Target, Who};

/// The rule in words: what every explanation quotes the part of that applied, and `/help perm` says all of.
pub(crate) const A_BAN_WINS: &str = "A ban always wins.";
pub(crate) const NARROWER_WINS: &str = "A rule beats another when it is at least as narrow both in what it covers and in whom it is about, and narrower in one; of the rules that none beats, a deny wins.";
pub(crate) const A_DENY_GOES_DOWN: &str =
    "A deny of a command covers its subcommands; an allow does not.";

/// How many changes `/perm log` says when no number is given.
const LOG_SHOWN: usize = 10;

/// What a key may use, whether it is a player here or not.
fn decide(permissions: &Permissions, key: &PlayerKey, node: &CommandNode, now: u64) -> Decision {
    if permissions.is_root_key(key) {
        Decision {
            allowed: true,
            rule: Rule::Root,
            deciding: Vec::new(),
            conflicting: Vec::new(),
            outweighed: Vec::new(),
        }
    } else {
        permissions.judge(&permissions.who(key), &node.asked(), now)
    }
}

/// The command or subcommand typed as `/ship push`, `ship.push` or `cave:ship.push`, which must be one that runs.
fn action<'node>(
    nodes: &'node [CommandNode],
    words: &[&str],
) -> Result<&'node CommandNode, String> {
    let typed = words.join(".");
    let target = perm_words::target(&typed, nodes)?;
    let shown = words.join(" ");
    let Target::Command(id) = target else {
        return Err(format!(
            "{shown} is not one command: name one, like /ship push"
        ));
    };
    let node = nodes
        .iter()
        .find(|node| node.id == id)
        .ok_or_else(|| format!("there is no command {shown}"))?;
    if !node.runs {
        return Err(format!(
            "{} does nothing by itself: name one of its subcommands",
            node.typed()
        ));
    }
    Ok(node)
}

/// Why a decision came out as it did, in one piece.
fn reason(permissions: &Permissions, world: &ServerWorld, decision: &Decision) -> String {
    let rules = |cited: &[Cited]| {
        cited
            .iter()
            .map(|cited| cited_shown(permissions, world, cited))
            .collect::<Vec<_>>()
            .join("; ")
    };
    match decision.rule {
        Rule::Console | Rule::Root => "root may use everything".to_owned(),
        Rule::Banned | Rule::Granted => rules(&decision.deciding),
        Rule::Denied if decision.conflicting.is_empty() => rules(&decision.deciding),
        Rule::Denied => format!(
            "{}, though {}",
            rules(&decision.deciding),
            rules(&decision.conflicting)
        ),
        Rule::Manages => "managing a group lets one".to_owned(),
        Rule::Everyone => "no rule, and it is for everyone".to_owned(),
        Rule::Op => "no rule, and it is for ops".to_owned(),
        Rule::NeedsOp => "no rule, and it is for ops only".to_owned(),
        Rule::NeedsRoot => "no rule, and only root may".to_owned(),
    }
}

/// `/perm why PLAYER ACTION`; with no action, what the player was refused lately.
pub(crate) fn why(
    permissions: &Permissions,
    world: &ServerWorld,
    nodes: &[CommandNode],
    player: &str,
    words: &[&str],
) -> Result<Vec<String>, String> {
    let (key, _) = find_player(world, player)?;
    let name = named(world, &key, false);
    let now = world.world_tick();
    let rate = permissions.ticks_per_second();
    if words.is_empty() {
        let lines: Vec<String> = permissions
            .refusals_of(&key)
            .map(|refusal| {
                format!(
                    "{} ago {name} was refused {}: {}",
                    time_shown(now.saturating_sub(refusal.when), rate),
                    refusal.typed,
                    refusal.reason
                )
            })
            .collect();
        return Ok(if lines.is_empty() {
            vec![format!("{name} has been refused nothing lately")]
        } else {
            lines
        });
    }
    let node = action(nodes, words)?;
    let decision = decide(permissions, &key, node, now);
    let may = if decision.allowed { "may" } else { "may not" };
    let mut lines = vec![format!("{name} {may} use {}", node.typed())];
    let mut say = |label: &str, cited: &[Cited]| {
        lines.extend(
            cited
                .iter()
                .map(|cited| format!("{label}: {}", cited_shown(permissions, world, cited))),
        );
    };
    match decision.rule {
        Rule::Banned | Rule::Granted | Rule::Denied => {
            say("decided by", &decision.deciding);
            say("not narrower, so the deny wins over", &decision.conflicting);
            say("beaten by a narrower rule", &decision.outweighed);
            if decision.rule == Rule::Banned {
                lines.push(A_BAN_WINS.to_owned());
            } else {
                lines.push(NARROWER_WINS.to_owned());
                // a deny of a command above that reached down to this one
                let reached_down = decision.deciding.iter().any(|cited| {
                    cited.effect == Effect::Deny
                        && matches!(&cited.target, Target::Command(id) if *id != node.id)
                });
                if reached_down {
                    lines.push(A_DENY_GOES_DOWN.to_owned());
                }
            }
        }
        _ => lines.push(reason(permissions, world, &decision)),
    }
    Ok(lines)
}

/// `/perm what PLAYER`.
pub(crate) fn what(
    permissions: &Permissions,
    world: &ServerWorld,
    nodes: &[CommandNode],
    player: &str,
) -> Result<Vec<String>, String> {
    let (key, _) = find_player(world, player)?;
    let name = named(world, &key, false);
    if permissions.is_root_key(&key) {
        return Ok(vec![format!("{name} is root and may use everything")]);
    }
    let now = world.world_tick();
    let (may, may_not): (Vec<&CommandNode>, Vec<&CommandNode>) = nodes
        .iter()
        .filter(|node| node.runs)
        .partition(|node| decide(permissions, &key, node, now).allowed);
    let listed = |nodes: Vec<&CommandNode>| {
        if nodes.is_empty() {
            "nothing".to_owned()
        } else {
            let typed: Vec<String> = nodes.iter().map(|node| node.typed()).collect();
            typed.join(", ")
        }
    };
    Ok(vec![
        format!("{name} may use: {}", listed(may)),
        format!("{name} may not use: {}", listed(may_not)),
    ])
}

/// Every key the server has anything written of, and every player here.
fn known_keys(permissions: &Permissions, world: &ServerWorld) -> BTreeSet<PlayerKey> {
    let book = permissions.book();
    let mut keys: BTreeSet<PlayerKey> = permissions.ops().copied().collect();
    for group in book.groups() {
        keys.extend(book.members(group).copied());
    }
    let managers = book.managers().map(|(_, manager)| manager);
    let subjects: Vec<Subject> = book.all().map(|cited| cited.subject).collect();
    keys.extend(
        subjects
            .iter()
            .chain(managers)
            .filter_map(|subject| match subject {
                Subject::Player(key) => Some(*key),
                _ => None,
            }),
    );
    keys.extend(
        world
            .clients()
            .filter_map(|client| world.player_key(client)),
    );
    keys
}

/// `/perm who ACTION`: what a player nobody has written of may, and every group and known player that is otherwise.
pub(crate) fn who(
    permissions: &Permissions,
    world: &ServerWorld,
    nodes: &[CommandNode],
    words: &[&str],
) -> Result<Vec<String>, String> {
    let node = action(nodes, words)?;
    let now = world.world_tick();
    let may = |allowed: bool| if allowed { "may" } else { "may not" };
    let newcomer = permissions.judge(&Who::default(), &node.asked(), now);
    let mut lines = vec![format!(
        "a new player {} use {}: {}",
        may(newcomer.allowed),
        node.typed(),
        reason(permissions, world, &newcomer)
    )];
    let (everyone_is_root, roots) = permissions.roots();
    if everyone_is_root {
        lines.push("but every player here is root".to_owned());
        return Ok(lines);
    }
    let roots: Vec<String> = roots.map(|key| named(world, key, false)).collect();
    if !roots.is_empty() {
        lines.push(format!("root may: {}", roots.join(", ")));
    }
    let unlike = !newcomer.allowed;
    let mut others = Vec::new();
    for group in permissions.groups() {
        let member = Who {
            key: None,
            groups: [group.clone()].into(),
        };
        let decision = permissions.judge(&member, &node.asked(), now);
        if decision.allowed == unlike {
            let name = if group == OPS {
                "the ops".to_owned()
            } else {
                format!("group {group}")
            };
            others.push(format!(
                "{name} {}: {}",
                may(unlike),
                reason(permissions, world, &decision)
            ));
        }
    }
    for key in known_keys(permissions, world) {
        if permissions.is_root_key(&key) {
            continue;
        }
        let decision = decide(permissions, &key, node, now);
        if decision.allowed == unlike {
            others.push(format!(
                "{} {}: {}",
                named(world, &key, false),
                may(unlike),
                reason(permissions, world, &decision)
            ));
        }
    }
    if others.is_empty() {
        let line = if newcomer.allowed {
            "and so may every group and player known here"
        } else {
            "and no group or player known here may either"
        };
        lines.push(line.to_owned());
    }
    lines.extend(others);
    Ok(lines)
}

/// `/perm rules [WHO]`: what is written, bans and managers among it.
pub(crate) fn rules(
    permissions: &Permissions,
    world: &ServerWorld,
    nodes: &[CommandNode],
    about: Option<&str>,
) -> Result<Vec<String>, String> {
    let about = about
        .map(|typed| perm_words::subject(permissions, world, typed))
        .transpose()?;
    let wanted = |subject: &Subject| about.as_ref().is_none_or(|about| about == subject);
    let now = world.world_tick();
    let book = permissions.book();
    let mut lines: Vec<String> = book
        .all()
        .filter(|cited| wanted(&cited.subject) && cited.until.is_none_or(|until| now < until))
        .map(|cited| {
            let line = cited_shown(permissions, world, &cited);
            if is_dangling(&cited.target, cited.effect, nodes) {
                format!("{line} (no command here is called that)")
            } else {
                line
            }
        })
        .collect();
    lines.extend(
        book.managers()
            .filter(|(_, manager)| wanted(manager))
            .map(|(group, manager)| {
                format!("{} says who is in {group}", subject_shown(world, manager))
            }),
    );
    if lines.is_empty() {
        lines.push(match &about {
            None => "there are no rules".to_owned(),
            Some(Subject::Everyone) => format!("no rule is about {EVERYONE}"),
            Some(subject) => format!("no rule is about {}", subject_shown(world, subject)),
        });
    }
    Ok(lines)
}

/// `/perm log [N]`: the latest changes, the oldest of them first.
pub(crate) fn log(
    permissions: &Permissions,
    world: &ServerWorld,
    count: Option<i64>,
) -> Result<Vec<String>, String> {
    let count = match count {
        None => LOG_SHOWN,
        Some(count) => usize::try_from(count)
            .ok()
            .filter(|&count| count > 0)
            .ok_or_else(|| "say how many changes: 1 or more".to_owned())?,
    };
    let now = world.world_tick();
    let rate = permissions.ticks_per_second();
    let entries = permissions.log();
    let skipped = entries.len().saturating_sub(count);
    let lines: Vec<String> = entries
        .skip(skipped)
        .map(|entry| {
            format!(
                "{} ago, {}: {}",
                time_shown(now.saturating_sub(entry.when), rate),
                entry.actor,
                entry.change
            )
        })
        .collect();
    Ok(if lines.is_empty() {
        vec!["nothing has been changed".to_owned()]
    } else {
        lines
    })
}
