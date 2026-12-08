//! The words of `/perm`: reading whom, what and how long as they are typed, and writing players, rules and times as a person
//! reads them.

use protocol::{ClientId, PlayerKey};
use server::ServerWorld;

use crate::command::{CommandClass, CommandNode};
use crate::permission::{Permissions, short};
use crate::rules::{Cited, EVERYONE, Effect, Subject, Target};

/// A player as typed: the whole key, or the nickname of one who is connected (without regard to case, as nicknames are told
/// apart).
pub(crate) fn find_player(
    world: &ServerWorld,
    typed: &str,
) -> Result<(PlayerKey, Option<ClientId>), String> {
    let by_key = typed.parse::<PlayerKey>().ok();
    let client = world.clients().find(|&client| match by_key {
        Some(key) => world.player_key(client) == Some(key),
        None => world
            .nickname(client)
            .is_some_and(|nickname| nickname.as_str().eq_ignore_ascii_case(typed)),
    });
    let key = by_key.or_else(|| client.and_then(|client| world.player_key(client)));
    key.map(|key| (key, client)).ok_or_else(|| {
        format!("there is no player {typed} here: name one who is connected, or give their key")
    })
}

pub(crate) fn client_of(world: &ServerWorld, key: &PlayerKey) -> Option<ClientId> {
    world
        .clients()
        .find(|&client| world.player_key(client).as_ref() == Some(key))
}

/// A key as a person reads it: the nickname and the start of the key for one who is connected; otherwise the start of the
/// key, or all of it where it may have to be copied.
pub(crate) fn named(world: &ServerWorld, key: &PlayerKey, whole_key_if_away: bool) -> String {
    match client_of(world, key).and_then(|client| world.nickname(client)) {
        Some(nickname) => format!("{nickname} ({})", short(key)),
        None if whole_key_if_away => key.to_string(),
        None => short(key),
    }
}

/// The group a word names, if it names one: `op` or a group made here, without regard to case.
pub(crate) fn group_named(permissions: &Permissions, typed: &str) -> Option<String> {
    let lower = typed.to_ascii_lowercase();
    permissions
        .groups()
        .into_iter()
        .find(|group| *group == lower)
}

/// The group a word has to name.
pub(crate) fn require_group(permissions: &Permissions, typed: &str) -> Result<String, String> {
    if typed.eq_ignore_ascii_case(EVERYONE) {
        return Err("every player is in everyone: it cannot be changed".to_owned());
    }
    group_named(permissions, typed).ok_or_else(|| {
        format!(
            "there is no group {typed}; there is {}",
            permissions.groups().join(", ")
        )
    })
}

/// Whom a rule is about, as typed: `everyone`, a group, or a player. A word that names a group is the group, whatever a
/// player is called: a player of that name is said as `player:NAME`.
pub(crate) fn subject(
    permissions: &Permissions,
    world: &ServerWorld,
    typed: &str,
) -> Result<Subject, String> {
    if let Some(player) = typed.strip_prefix("player:") {
        return Ok(Subject::Player(find_player(world, player)?.0));
    }
    if let Some(group) = typed.strip_prefix("group:") {
        return Ok(Subject::Group(require_group(permissions, group)?));
    }
    if typed.eq_ignore_ascii_case(EVERYONE) {
        return Ok(Subject::Everyone);
    }
    if let Some(group) = group_named(permissions, typed) {
        return Ok(Subject::Group(group));
    }
    find_player(world, typed)
        .map(|(key, _)| Subject::Player(key))
        .map_err(|_| {
            format!(
                "there is no group or player {typed} here: name a group, a connected player or a key"
            )
        })
}

pub(crate) fn subject_shown(world: &ServerWorld, subject: &Subject) -> String {
    match subject {
        Subject::Everyone => EVERYONE.to_owned(),
        Subject::Group(group) => format!("group {group}"),
        Subject::Player(key) => named(world, key, false),
    }
}

pub(crate) fn target_shown(target: &Target) -> String {
    match target {
        Target::Everything => "every command".to_owned(),
        other => other.to_string(),
    }
}

/// What a rule covers, as typed: `tp`, `ship.push`, `ship.*`, `pack:*`, `class:read` or `*`, the pack left out where the
/// command's name says it.
pub(crate) fn target(typed: &str, nodes: &[CommandNode]) -> Result<Target, String> {
    if typed == "*" {
        return Ok(Target::Everything);
    }
    let text = typed.strip_prefix('/').unwrap_or(typed);
    if let Some(class) = text.strip_prefix("class:") {
        return CommandClass::from_name(class)
            .map(Target::Class)
            .ok_or_else(|| {
                let classes = CommandClass::ALL.map(CommandClass::name).join(", ");
                format!("there is no class {class}; there are {classes}")
            });
    }
    let full = if text.contains(':') {
        text.to_owned()
    } else {
        let name = text.split('.').next().unwrap_or(text);
        let node = nodes
            .iter()
            .find(|node| node.id.path()[0] == name)
            .ok_or_else(|| format!("there is no command {name}; /help lists them"))?;
        format!("{}:{text}", node.id.pack())
    };
    Target::read(&full).ok_or_else(|| {
        format!("{typed} is not a command, a command and .*, a pack:* or a class:NAME")
    })
}

/// Refuses a target that no command there is answers to, so that a slip of the pen is not written down. (What is written
/// already and answers to nothing, its plugin being away, is kept.)
pub(crate) fn check_it_names_something(
    target: &Target,
    effect: Effect,
    nodes: &[CommandNode],
) -> Result<(), String> {
    let runs_under = |target: &Target| {
        nodes
            .iter()
            .any(|node| node.runs && target.covers(&node.id, node.asked().class, effect))
    };
    match target {
        Target::Everything | Target::Class(_) => Ok(()),
        Target::Pack(pack) => runs_under(target)
            .then_some(())
            .ok_or_else(|| format!("there is no pack {pack}")),
        Target::Below(id) => runs_under(target)
            .then_some(())
            .ok_or_else(|| format!("there is nothing below /{}", id.path().join(" "))),
        Target::Command(id) => {
            let typed = format!("/{}", id.path().join(" "));
            let node = nodes
                .iter()
                .find(|node| node.id == *id)
                .ok_or_else(|| format!("there is no command {typed}"))?;
            if effect == Effect::Allow && !node.runs {
                return Err(format!(
                    "{typed} does nothing by itself: name one of its subcommands, or {id}.* for all of them"
                ));
            }
            Ok(())
        }
    }
}

/// Whether nothing there is answers to a target: the plugin whose command it names is away.
pub(crate) fn is_dangling(target: &Target, effect: Effect, nodes: &[CommandNode]) -> bool {
    !matches!(target, Target::Everything | Target::Class(_))
        && !nodes
            .iter()
            .any(|node| target.covers(&node.id, node.asked().class, effect))
}

const SECONDS_A_MINUTE: u64 = 60;
const SECONDS_AN_HOUR: u64 = 60 * SECONDS_A_MINUTE;
const SECONDS_A_DAY: u64 = 24 * SECONDS_AN_HOUR;

/// A length of time as typed (`45s`, `30m`, `2h`, `7d`) in ticks of the world.
pub(crate) fn ticks_of(typed: &str, ticks_per_second: u64) -> Result<u64, String> {
    let wrong = || format!("a time is a whole number and s, m, h or d, like 30m: not {typed}");
    let (number, unit) = typed
        .char_indices()
        .last()
        .map(|(last, _)| typed.split_at(last))
        .ok_or_else(wrong)?;
    let seconds = match unit {
        "s" => 1,
        "m" => SECONDS_A_MINUTE,
        "h" => SECONDS_AN_HOUR,
        "d" => SECONDS_A_DAY,
        _ => return Err(wrong()),
    };
    number
        .parse::<u64>()
        .ok()
        .filter(|&number| number > 0)
        .and_then(|number| number.checked_mul(seconds))
        .and_then(|seconds| seconds.checked_mul(ticks_per_second))
        .ok_or_else(wrong)
}

/// So many ticks as a person reads them, in the two largest units, a part of a second counted as one: `59m 59s`, `1h`.
pub(crate) fn time_shown(ticks: u64, ticks_per_second: u64) -> String {
    let mut seconds = ticks.div_ceil(ticks_per_second.max(1));
    let mut parts = Vec::new();
    for (length, unit) in [
        (SECONDS_A_DAY, 'd'),
        (SECONDS_AN_HOUR, 'h'),
        (SECONDS_A_MINUTE, 'm'),
        (1, 's'),
    ] {
        if seconds >= length {
            parts.push(format!("{}{unit}", seconds / length));
            seconds %= length;
        }
    }
    parts.truncate(2);
    if parts.is_empty() {
        "0s".to_owned()
    } else {
        parts.join(" ")
    }
}

/// A rule as a sentence: `group red may not use cave:tp (for another 59m 59s)`.
pub(crate) fn cited_shown(permissions: &Permissions, world: &ServerWorld, cited: &Cited) -> String {
    let who = subject_shown(world, &cited.subject);
    let what = target_shown(&cited.target);
    let says = match (cited.ban, cited.effect) {
        (true, _) => "is banned from",
        (false, Effect::Allow) => "may use",
        (false, Effect::Deny) => "may not use",
    };
    let left = cited.until.map_or(String::new(), |until| {
        let left = until.saturating_sub(world.world_tick());
        format!(
            " (for another {})",
            time_shown(left, permissions.ticks_per_second())
        )
    });
    format!("{who} {says} {what}{left}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_a_number_and_a_unit_and_is_counted_in_ticks() {
        assert_eq!(ticks_of("1h", 20), Ok(72_000));
        assert_eq!(ticks_of("45s", 30), Ok(1_350));
        assert_eq!(ticks_of("2m", 20), Ok(2_400));
        assert_eq!(ticks_of("1d", 20), Ok(1_728_000));
        for wrong in [
            "",
            "h",
            "1",
            "0m",
            "-1m",
            "1.5h",
            "1w",
            "1h30m",
            "é",
            "99999999999999999999d",
            "999999999999999999d",
        ] {
            assert!(ticks_of(wrong, 20).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_time_left_is_said_in_its_two_largest_units_and_never_less_than_there_is() {
        for (ticks, shown) in [
            (0, "0s"),
            (1, "1s"),
            (20, "1s"),
            (21, "2s"),
            (72_000, "1h"),
            (71_999, "1h"),
            (71_980, "59m 59s"),
            (1_728_000 + 72_000 + 1_200, "1d 1h"),
        ] {
            assert_eq!(time_shown(ticks, 20), shown, "{ticks}");
        }
    }
}
