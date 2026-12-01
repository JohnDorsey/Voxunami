//! The rules an administrator writes of who may use which command (scripting-spec.md section 7): the groups, the everyday rules
//! (allow and deny, which may end at a time of the world), the bans, and who may say who is in a group. A [`RuleBook`] says only
//! what is written in it; what a command proposes, and who is root or an op, are said elsewhere ([`crate::permission`]).
//!
//! **How the rules that match a command decide.** A ban always wins. Otherwise one rule beats another when it is at least as
//! narrow both in what it covers and in whom it is about, and narrower in one; of the rules that nothing beats, a deny wins. So
//! two rules that are each narrower in a different way refuse. A deny of a command covers its subcommands; an allow does not.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use protocol::PlayerKey;

use crate::command::{CommandClass, CommandId};

/// The group of those who run the game. Who is in it is kept apart (see [`crate::Ops`]).
pub(crate) const OPS: &str = "op";
/// The group every player is in.
pub(crate) const EVERYONE: &str = "everyone";
/// The longest name a group may have.
const GROUP_NAME_LIMIT: usize = 32;

/// Whom a rule is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Everyone,
    Group(String),
    Player(PlayerKey),
}

impl Subject {
    /// How narrow it is for one who is `key` and in `groups`: `None` if it is not about them.
    fn rank(&self, who: &Who) -> Option<u8> {
        match self {
            Self::Everyone => Some(0),
            Self::Group(group) => who.groups.contains(group).then_some(1),
            Self::Player(key) => (who.key.as_ref() == Some(key)).then_some(2),
        }
    }

    fn written(&self) -> String {
        match self {
            Self::Everyone => EVERYONE.to_owned(),
            Self::Group(group) => format!("group {group}"),
            Self::Player(key) => format!("player {key}"),
        }
    }
}

/// What a rule covers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    /// Every command there is and will be. Only a ban is written so.
    Everything,
    /// Every command of one class.
    Class(CommandClass),
    /// Every command of one pack.
    Pack(String),
    /// Every subcommand below this command or subcommand, and not itself.
    Below(CommandId),
    /// This command or subcommand (and for a deny, those below it).
    Command(CommandId),
}

/// How narrow what a rule covers is, the widest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Width {
    Everything,
    Class,
    Pack,
    /// Below a command: the deeper the narrower.
    Below(usize),
    Command,
}

/// Whether `id` is a subcommand of `above`, at any depth.
fn is_below(id: &CommandId, above: &CommandId) -> bool {
    id.pack() == above.pack()
        && id.path().len() > above.path().len()
        && id.path().starts_with(above.path())
}

impl Target {
    /// How narrowly this covers the command `id` of class `class` in a rule of that effect: `None` if it does not.
    fn width(&self, id: &CommandId, class: CommandClass, effect: Effect) -> Option<Width> {
        match self {
            Self::Everything => Some(Width::Everything),
            Self::Class(covered) => (*covered == class).then_some(Width::Class),
            Self::Pack(pack) => (pack == id.pack()).then_some(Width::Pack),
            Self::Below(above) => is_below(id, above).then(|| Width::Below(above.path().len())),
            Self::Command(command) if command == id => Some(Width::Command),
            Self::Command(command) => (effect == Effect::Deny && is_below(id, command))
                .then(|| Width::Below(command.path().len())),
        }
    }

    pub(crate) fn covers(&self, id: &CommandId, class: CommandClass, effect: Effect) -> bool {
        self.width(id, class, effect).is_some()
    }

    /// The target written as [`Target`]'s `Display` writes it; `None` for any other text.
    pub(crate) fn read(text: &str) -> Option<Self> {
        if text == "*" {
            return Some(Self::Everything);
        }
        let (pack, rest) = text.split_once(':')?;
        let is_part = |part: &str| {
            !part.is_empty()
                && part.chars().all(|character| {
                    character.is_ascii_lowercase()
                        || character.is_ascii_digit()
                        || matches!(character, '_' | '-')
                })
        };
        if pack == "class" {
            return CommandClass::from_name(rest).map(Self::Class);
        }
        if !is_part(pack) {
            return None;
        }
        if rest == "*" {
            return Some(Self::Pack(pack.to_owned()));
        }
        let (path, below) = match rest.strip_suffix(".*") {
            Some(path) => (path, true),
            None => (rest, false),
        };
        let parts: Vec<&str> = path.split('.').collect();
        if !parts.iter().all(|part| is_part(part)) {
            return None;
        }
        let id = CommandId::new(pack, &parts);
        Some(if below {
            Self::Below(id)
        } else {
            Self::Command(id)
        })
    }
}

impl fmt::Display for Target {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Everything => formatter.write_str("*"),
            Self::Class(class) => write!(formatter, "class:{}", class.name()),
            Self::Pack(pack) => write!(formatter, "{pack}:*"),
            Self::Below(id) => write!(formatter, "{id}.*"),
            Self::Command(id) => write!(formatter, "{id}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Allow,
    Deny,
}

/// What an everyday rule says, and until when: the time of the world at which it is over, if it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub effect: Effect,
    pub until: Option<u64>,
}

/// One rule as it is named in the answer of a check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cited {
    pub subject: Subject,
    pub target: Target,
    pub effect: Effect,
    pub ban: bool,
    pub until: Option<u64>,
}

/// Who is asked about: their key (`None` for one that stands for any member of the groups) and the groups they are in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Who {
    pub key: Option<PlayerKey>,
    pub groups: BTreeSet<String>,
}

/// What the rules say of one who asks for a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Judgement {
    /// A ban covers it: every one that does.
    Banned(Vec<Cited>),
    /// Everyday rules say something of it.
    Ruled {
        allowed: bool,
        /// The rules that nothing beats and that say what came out.
        deciding: Vec<Cited>,
        /// Allows that nothing beats, which lost to a deny that is not narrower than they are.
        conflicting: Vec<Cited>,
        /// Rules that a narrower one beats.
        outweighed: Vec<Cited>,
    },
    /// No rule says anything of it.
    Silent,
}

fn runs_still(until: Option<u64>, now: u64) -> bool {
    until.is_none_or(|until| now < until)
}

/// Whether a group may be called this: lowercase, starting with a letter, and not a word that means something else where a
/// group is named.
pub(crate) fn check_group_name(name: &str) -> Result<(), String> {
    let mut characters = name.chars();
    let clean = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
        && name.len() <= GROUP_NAME_LIMIT;
    if !clean {
        return Err(format!(
            "a group's name is lowercase letters, digits and _, starts with a letter and is at most {GROUP_NAME_LIMIT} long"
        ));
    }
    if [EVERYONE, OPS, "group", "player", "class", "root"].contains(&name) {
        return Err(format!("{name} cannot be the name of a group"));
    }
    Ok(())
}

/// Everything an administrator has written. The group of ops is not among its groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RuleBook {
    groups: BTreeMap<String, BTreeSet<PlayerKey>>,
    /// Who may say who is in a group.
    managers: BTreeSet<(String, Subject)>,
    /// One everyday rule for each subject and target.
    rules: BTreeMap<(Subject, Target), Setting>,
    bans: BTreeMap<(Subject, Target), Option<u64>>,
}

impl RuleBook {
    // ---- the check ----

    pub fn judge(&self, who: &Who, id: &CommandId, class: CommandClass, now: u64) -> Judgement {
        let bans: Vec<Cited> = self
            .bans
            .iter()
            .filter(|((subject, target), until)| {
                runs_still(**until, now)
                    && subject.rank(who).is_some()
                    && target.covers(id, class, Effect::Deny)
            })
            .map(|((subject, target), until)| Cited {
                subject: subject.clone(),
                target: target.clone(),
                effect: Effect::Deny,
                ban: true,
                until: *until,
            })
            .collect();
        if !bans.is_empty() {
            return Judgement::Banned(bans);
        }
        let matching: Vec<(Cited, Width, u8)> = self
            .rules
            .iter()
            .filter(|(_, setting)| runs_still(setting.until, now))
            .filter_map(|((subject, target), setting)| {
                let rank = subject.rank(who)?;
                let width = target.width(id, class, setting.effect)?;
                let cited = Cited {
                    subject: subject.clone(),
                    target: target.clone(),
                    effect: setting.effect,
                    ban: false,
                    until: setting.until,
                };
                Some((cited, width, rank))
            })
            .collect();
        if matching.is_empty() {
            return Judgement::Silent;
        }
        let beaten = |width: Width, rank: u8| {
            matching.iter().any(|&(_, other_width, other_rank)| {
                other_width >= width
                    && other_rank >= rank
                    && (other_width, other_rank) != (width, rank)
            })
        };
        let (outweighed, standing): (Vec<_>, Vec<_>) = matching
            .iter()
            .partition(|&&(_, width, rank)| beaten(width, rank));
        let allowed = standing
            .iter()
            .all(|(cited, ..)| cited.effect == Effect::Allow);
        let of = |effect: Effect| {
            standing
                .iter()
                .filter(|(cited, ..)| cited.effect == effect)
                .map(|(cited, ..)| cited.clone())
                .collect::<Vec<_>>()
        };
        Judgement::Ruled {
            allowed,
            deciding: of(if allowed { Effect::Allow } else { Effect::Deny }),
            conflicting: if allowed {
                Vec::new()
            } else {
                of(Effect::Allow)
            },
            outweighed: outweighed.iter().map(|(cited, ..)| cited.clone()).collect(),
        }
    }

    /// The times after `now` at which some rule or ban ends: between two of them nothing a check says can change by itself.
    pub fn ends_after(&self, now: u64) -> BTreeSet<u64> {
        self.rules
            .values()
            .map(|setting| setting.until)
            .chain(self.bans.values().copied())
            .flatten()
            .filter(|&until| until > now)
            .collect()
    }

    /// Takes out what is over.
    pub fn forget_what_ended(&mut self, now: u64) {
        self.rules
            .retain(|_, setting| runs_still(setting.until, now));
        self.bans.retain(|_, until| runs_still(*until, now));
    }

    // ---- groups ----

    pub fn groups(&self) -> impl Iterator<Item = &String> {
        self.groups.keys()
    }

    pub fn has_group(&self, group: &str) -> bool {
        self.groups.contains_key(group)
    }

    pub fn members(&self, group: &str) -> impl Iterator<Item = &PlayerKey> {
        self.groups.get(group).into_iter().flatten()
    }

    /// The groups made here that `key` is in.
    pub fn groups_of(&self, key: &PlayerKey) -> BTreeSet<String> {
        self.groups
            .iter()
            .filter(|(_, members)| members.contains(key))
            .map(|(group, _)| group.clone())
            .collect()
    }

    /// Whether there was no such group.
    pub fn create_group(&mut self, group: &str) -> bool {
        let new = !self.groups.contains_key(group);
        self.groups.entry(group.to_owned()).or_default();
        new
    }

    /// Takes a group away with every rule and ban about it and every say over it or of it. Returns how many rules and bans
    /// went, or `None` if there was no such group.
    pub fn delete_group(&mut self, group: &str) -> Option<usize> {
        self.groups.remove(group)?;
        let it = Subject::Group(group.to_owned());
        let before = self.rules.len() + self.bans.len();
        self.rules.retain(|(subject, _), _| *subject != it);
        self.bans.retain(|(subject, _), _| *subject != it);
        self.managers
            .retain(|(managed, manager)| managed != group && *manager != it);
        Some(before - self.rules.len() - self.bans.len())
    }

    /// Puts a key into a group there is, or takes it out. Returns whether that changed anything.
    pub fn set_member(&mut self, group: &str, key: PlayerKey, member: bool) -> bool {
        self.groups.get_mut(group).is_some_and(|members| {
            if member {
                members.insert(key)
            } else {
                members.remove(&key)
            }
        })
    }

    // ---- who may say who is in a group ----

    pub fn set_manager(&mut self, group: &str, manager: Subject, may: bool) -> bool {
        let entry = (group.to_owned(), manager);
        if may {
            self.managers.insert(entry)
        } else {
            self.managers.remove(&entry)
        }
    }

    pub fn managers(&self) -> impl Iterator<Item = &(String, Subject)> {
        self.managers.iter()
    }

    pub fn manages(&self, who: &Who, group: &str) -> bool {
        self.managers
            .iter()
            .any(|(managed, manager)| managed == group && manager.rank(who).is_some())
    }

    // ---- rules and bans ----

    /// Writes an everyday rule in the place of any there was for that subject and target, which is returned.
    pub fn set_rule(
        &mut self,
        subject: Subject,
        target: Target,
        setting: Setting,
    ) -> Option<Setting> {
        self.rules.insert((subject, target), setting)
    }

    pub fn rule(&self, subject: &Subject, target: &Target) -> Option<Setting> {
        self.rules.get(&(subject.clone(), target.clone())).copied()
    }

    /// The everyday rules about `subject` that cover exactly `target`, or all of them.
    pub fn rules_of(&self, subject: &Subject, target: Option<&Target>) -> Vec<(Target, Setting)> {
        self.rules
            .iter()
            .filter(|((about, covered), _)| {
                about == subject && target.is_none_or(|target| covered == target)
            })
            .map(|((_, covered), setting)| (covered.clone(), *setting))
            .collect()
    }

    pub fn remove_rule(&mut self, subject: &Subject, target: &Target) {
        self.rules.remove(&(subject.clone(), target.clone()));
    }

    /// Writes a ban. Returns whether that changed anything.
    pub fn set_ban(&mut self, subject: Subject, target: Target, until: Option<u64>) -> bool {
        self.bans.insert((subject, target), until) != Some(until)
    }

    /// Takes away the bans of `subject` that cover exactly `target`, or all of them, and returns what they covered.
    pub fn lift_bans(&mut self, subject: &Subject, target: Option<&Target>) -> Vec<Target> {
        let lifted: Vec<Target> = self
            .bans
            .keys()
            .filter(|(about, covered)| {
                about == subject && target.is_none_or(|target| covered == target)
            })
            .map(|(_, covered)| covered.clone())
            .collect();
        for covered in &lifted {
            self.bans.remove(&(subject.clone(), covered.clone()));
        }
        lifted
    }

    /// Every rule and every ban, the rules first, in order of subject and then target.
    pub fn all(&self) -> impl Iterator<Item = Cited> + '_ {
        let rules = self.rules.iter().map(|((subject, target), setting)| Cited {
            subject: subject.clone(),
            target: target.clone(),
            effect: setting.effect,
            ban: false,
            until: setting.until,
        });
        let bans = self.bans.iter().map(|((subject, target), until)| Cited {
            subject: subject.clone(),
            target: target.clone(),
            effect: Effect::Deny,
            ban: true,
            until: *until,
        });
        rules.chain(bans)
    }

    // ---- the text of its file ----

    /// The lines of the book: groups, their members, who manages them, then the rules and the bans.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for group in self.groups.keys() {
            text.push_str(&format!("group {group}\n"));
        }
        for (group, members) in &self.groups {
            for key in members {
                text.push_str(&format!("member {group} {key}\n"));
            }
        }
        for (group, manager) in &self.managers {
            text.push_str(&format!("manager {group} {}\n", manager.written()));
        }
        for cited in self.all() {
            let word = match (cited.ban, cited.effect) {
                (true, _) => "ban",
                (false, Effect::Allow) => "allow",
                (false, Effect::Deny) => "deny",
            };
            let until = cited
                .until
                .map_or(String::new(), |until| format!(" until {until}"));
            text.push_str(&format!(
                "{word} {} {}{until}\n",
                cited.subject.written(),
                cited.target
            ));
        }
        text
    }

    /// Reads what [`RuleBook::to_text`] writes; blank lines and lines that start with `#` are not read. A group is named
    /// before anything about it. The error names the line: a book that is half read would say less than its owner meant.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut book = Self::default();
        for (number, line) in text.lines().enumerate() {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.first().is_none_or(|first| first.starts_with('#')) {
                continue;
            }
            book.read_line(&words)
                .ok_or_else(|| format!("line {} is not a rule: {}", number + 1, line.trim()))?;
        }
        Ok(book)
    }

    fn read_line(&mut self, words: &[&str]) -> Option<()> {
        match words {
            ["group", group] => {
                check_group_name(group).ok()?;
                self.create_group(group).then_some(())
            }
            ["member", group, key] => {
                let key = key.parse().ok()?;
                self.set_member(group, key, true).then_some(())
            }
            ["manager", group, rest @ ..] => {
                let (manager, rest) = self.read_subject(rest)?;
                if !rest.is_empty() || !self.has_group(group) || manager == Subject::Everyone {
                    return None;
                }
                self.set_manager(group, manager, true).then_some(())
            }
            [word @ ("allow" | "deny" | "ban"), rest @ ..] => {
                let (subject, rest) = self.read_subject(rest)?;
                let (target, rest) = rest.split_first()?;
                let target = Target::read(target)?;
                let until = match rest {
                    [] => None,
                    ["until", tick] => Some(tick.parse().ok()?),
                    _ => return None,
                };
                if *word == "ban" {
                    return self
                        .bans
                        .insert((subject, target), until)
                        .is_none()
                        .then_some(());
                }
                if target == Target::Everything {
                    return None;
                }
                let effect = if *word == "allow" {
                    Effect::Allow
                } else {
                    Effect::Deny
                };
                self.set_rule(subject, target, Setting { effect, until })
                    .is_none()
                    .then_some(())
            }
            _ => None,
        }
    }

    fn read_subject<'words>(
        &self,
        words: &'words [&'words str],
    ) -> Option<(Subject, &'words [&'words str])> {
        match words {
            [EVERYONE, rest @ ..] => Some((Subject::Everyone, rest)),
            ["group", group, rest @ ..] => (*group == OPS || self.has_group(group))
                .then(|| (Subject::Group((*group).to_owned()), rest)),
            ["player", key, rest @ ..] => Some((Subject::Player(key.parse().ok()?), rest)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn key(byte: u8) -> PlayerKey {
        PlayerKey::new([byte; 32])
    }

    fn target(text: &str) -> Target {
        Target::read(text).unwrap_or_else(|| panic!("{text} is not a target"))
    }

    /// A book of the groups red and blue, with these rules: `("allow", subject, target)`.
    fn book(rules: &[(&str, &str, &str)]) -> RuleBook {
        let mut text = String::from("group red\ngroup blue\n");
        for (word, subject, target) in rules {
            let subject = match *subject {
                "everyone" => "everyone".to_owned(),
                "me" => format!("player {}", key(1)),
                "you" => format!("player {}", key(2)),
                group => format!("group {group}"),
            };
            text.push_str(&format!("{word} {subject} {target}\n"));
        }
        RuleBook::read(&text).unwrap()
    }

    /// Player 1, in red and blue.
    fn me() -> Who {
        Who {
            key: Some(key(1)),
            groups: ["red".to_owned(), "blue".to_owned()].into(),
        }
    }

    /// What the rules say of `command` (an id, of the class change unless it is in the pack `engine`).
    fn judged(rules: &[(&str, &str, &str)], command: &str) -> Option<bool> {
        let Target::Command(id) = target(command) else {
            panic!("{command} is not a command");
        };
        let class = if id.pack() == "engine" {
            CommandClass::Permission
        } else {
            CommandClass::Change
        };
        match book(rules).judge(&me(), &id, class, 0) {
            Judgement::Banned(_) => Some(false),
            Judgement::Ruled { allowed, .. } => Some(allowed),
            Judgement::Silent => None,
        }
    }

    const TP: &str = "cave:tp";
    const PUSH: &str = "cave:ship.push";

    #[test]
    fn a_rule_that_is_not_about_one_or_not_about_the_command_says_nothing() {
        for rules in [
            &[][..],
            &[("allow", "you", TP)],
            &[("allow", "red", "cave:fly")],
            &[("allow", "red", "other:*")],
            &[("allow", "red", "class:read")],
            &[("allow", "red", "cave:tp.*")],
            &[("ban", "you", "*")],
        ] {
            assert_eq!(judged(rules, TP), None, "{rules:?}");
        }
    }

    #[test]
    fn the_cases_of_the_playtest_come_out_as_the_rule_the_owner_took_says() {
        let allow = Some(true);
        let deny = Some(false);
        // (the case, the rules, the command, what comes out)
        for (case, rules, command, outcome) in [
            (
                "two groups disagree",
                &[("allow", "red", TP), ("deny", "blue", TP)][..],
                TP,
                deny,
            ),
            (
                "an own allow against a group's deny of the same",
                &[("deny", "red", TP), ("allow", "me", TP)],
                TP,
                allow,
            ),
            (
                "an own allow of everything against a group's deny of one command",
                &[("deny", "red", TP), ("allow", "me", "cave:*")],
                TP,
                deny,
            ),
            (
                "all but one: the one",
                &[("allow", "red", "cave:ship.*"), ("deny", "red", PUSH)],
                PUSH,
                deny,
            ),
            (
                "all but one: another",
                &[("allow", "red", "cave:ship.*"), ("deny", "red", PUSH)],
                "cave:ship.hold",
                allow,
            ),
            (
                "everyone's allow of one command against an own deny of everything",
                &[("allow", "everyone", PUSH), ("deny", "me", "cave:*")],
                PUSH,
                deny,
            ),
            (
                "a deny of a command covers its subcommands",
                &[("allow", "red", "cave:*"), ("deny", "red", "cave:gamemode")],
                "cave:gamemode.creative",
                deny,
            ),
            (
                "a deny of a class is outweighed by an allow of a pack",
                &[
                    ("deny", "red", "class:permission"),
                    ("allow", "red", "engine:*"),
                ],
                "engine:perm.group.add",
                allow,
            ),
        ] {
            assert_eq!(judged(rules, command), outcome, "{case}");
        }
    }

    #[test]
    fn an_allow_does_not_cover_subcommands_and_a_narrower_allow_is_an_exception_to_a_deny_above() {
        assert_eq!(judged(&[("allow", "red", "cave:ship")], PUSH), None);
        let rules = &[("deny", "red", "cave:ship"), ("allow", "red", PUSH)];
        assert_eq!(judged(rules, PUSH), Some(true));
        assert_eq!(judged(rules, "cave:ship.hold"), Some(false));
        assert_eq!(judged(rules, "cave:ship"), Some(false));
        // `ship.*` is what is below `ship`, and not `ship`
        assert_eq!(judged(&[("deny", "red", "cave:ship.*")], "cave:ship"), None);
    }

    #[test]
    fn the_deeper_of_two_rules_below_commands_is_the_narrower() {
        let rules = &[
            ("deny", "red", "cave:ship.*"),
            ("allow", "red", "cave:ship.pilot.*"),
        ];
        assert_eq!(judged(rules, "cave:ship.pilot.sit"), Some(true));
        assert_eq!(judged(rules, "cave:ship.pilot"), Some(false));
    }

    #[test]
    fn the_answer_names_what_decided_what_was_against_it_and_what_was_outweighed() {
        let rules = book(&[
            ("deny", "red", TP),
            ("allow", "me", "cave:*"),
            ("deny", "everyone", "class:change"),
        ]);
        let Target::Command(id) = target(TP) else {
            panic!("a command");
        };
        let Judgement::Ruled {
            allowed,
            deciding,
            conflicting,
            outweighed,
        } = rules.judge(&me(), &id, CommandClass::Change, 0)
        else {
            panic!("rules match");
        };
        assert!(!allowed);
        let named = |cited: &[Cited]| -> Vec<String> {
            cited.iter().map(|cited| cited.target.to_string()).collect()
        };
        assert_eq!(named(&deciding), [TP]);
        assert_eq!(named(&conflicting), ["cave:*"]);
        assert_eq!(named(&outweighed), ["class:change"]);
    }

    #[test]
    fn a_ban_wins_over_any_allow_and_covers_subcommands_and_names_every_ban() {
        let rules = book(&[
            ("allow", "me", PUSH),
            ("ban", "everyone", "cave:ship"),
            ("ban", "red", "*"),
        ]);
        let Target::Command(id) = target(PUSH) else {
            panic!("a command");
        };
        let Judgement::Banned(bans) = rules.judge(&me(), &id, CommandClass::Change, 0) else {
            panic!("banned");
        };
        assert_eq!(bans.len(), 2);
    }

    #[test]
    fn a_rule_that_ends_is_over_at_the_time_it_names_and_not_a_tick_before() {
        let mut rules = book(&[("deny", "everyone", TP)]);
        rules.set_rule(
            Subject::Player(key(1)),
            target(TP),
            Setting {
                effect: Effect::Allow,
                until: Some(100),
            },
        );
        rules.set_ban(Subject::Player(key(1)), target("cave:fly"), Some(50));
        let Target::Command(id) = target(TP) else {
            panic!("a command");
        };
        let allowed = |now| {
            matches!(
                rules.judge(&me(), &id, CommandClass::Change, now),
                Judgement::Ruled { allowed: true, .. }
            )
        };
        assert!(allowed(0) && allowed(99));
        assert!(!allowed(100) && !allowed(101));
        assert_eq!(rules.ends_after(0), [50, 100].into());
        assert_eq!(rules.ends_after(50), [100].into());
        rules.forget_what_ended(99);
        assert_eq!(rules.all().count(), 2, "the ban of 50 is gone");
        rules.forget_what_ended(100);
        assert_eq!(rules.all().count(), 1);
    }

    #[test]
    fn deleting_a_group_takes_its_rules_bans_and_say_with_it() {
        let mut rules = book(&[
            ("allow", "red", TP),
            ("ban", "red", "*"),
            ("allow", "blue", TP),
        ]);
        rules.set_manager("blue", Subject::Group("red".to_owned()), true);
        rules.set_manager("red", Subject::Player(key(2)), true);
        rules.set_member("red", key(1), true);
        assert_eq!(rules.delete_group("red"), Some(2));
        assert_eq!(rules.delete_group("red"), None);
        assert_eq!(rules.managers().count(), 0);
        assert_eq!(rules.all().count(), 1);
        assert!(rules.groups_of(&key(1)).is_empty());
    }

    #[test]
    fn a_line_that_is_not_a_rule_is_an_error_that_names_it() {
        let good = format!(
            "# hers\n\ngroup red\nmember red {0}\nmanager red player {0}\nallow group op gone_pack:old until 7\n",
            key(1)
        );
        assert!(RuleBook::read(&good).is_ok(), "{:?}", RuleBook::read(&good));
        for bad in [
            "group op",
            "group Red",
            "group red\ngroup red",
            "member red abc",
            "allow group red cave:tp",
            "allow everyone cave",
            "allow everyone *",
            "allow everyone class:other",
            "allow everyone cave:tp until never",
            "allow everyone cave:tp\ndeny everyone cave:tp",
            "ban everyone *\nban everyone *",
            "manager red everyone",
            "grant everyone cave:tp",
        ] {
            let error = RuleBook::read(&format!("\n{bad}")).unwrap_err();
            let line = 1 + bad.lines().count();
            assert!(
                error.starts_with(&format!("line {line} ")),
                "{bad}: {error}"
            );
        }
    }

    const TARGETS: [&str; 7] = [
        "cave:tp",
        "cave:*",
        "class:change",
        "cave:ship",
        "cave:ship.*",
        "cave:ship.push",
        "gone:thing.*",
    ];

    prop_compose! {
        fn subjects()(choice in 0..5u8) -> Subject {
            match choice {
                0 => Subject::Everyone,
                1 => Subject::Group("red".to_owned()),
                2 => Subject::Group(OPS.to_owned()),
                3 => Subject::Player(key(1)),
                _ => Subject::Player(key(2)),
            }
        }
    }

    type Entry = (Subject, usize, bool, Option<u64>, bool);

    fn entries() -> impl Strategy<Value = Vec<Entry>> {
        let entry = (
            subjects(),
            0..TARGETS.len(),
            any::<bool>(),
            proptest::option::of(0..1000u64),
            any::<bool>(),
        );
        proptest::collection::vec(entry, 0..12)
    }

    fn book_of(entries: &[Entry]) -> RuleBook {
        let mut book = RuleBook::default();
        book.create_group("red");
        book.set_member("red", key(1), true);
        for (subject, which, allow, until, ban) in entries {
            let target = target(TARGETS[*which]);
            if *ban {
                book.set_ban(subject.clone(), target, *until);
            } else {
                let effect = if *allow { Effect::Allow } else { Effect::Deny };
                let setting = Setting {
                    effect,
                    until: *until,
                };
                book.set_rule(subject.clone(), target, setting);
            }
        }
        book
    }

    proptest! {
        #[test]
        fn what_is_written_is_read_back(entries in entries()) {
            let book = book_of(&entries);
            prop_assert_eq!(RuleBook::read(&book.to_text()), Ok(book));
        }

        /// A refusal is never turned into an allow by adding a deny or a ban.
        #[test]
        fn adding_what_refuses_never_gives_more(entries in entries(), extra in 0..TARGETS.len(),
            about in subjects(), ban in any::<bool>(), now in 0..1000u64)
        {
            let before = book_of(&entries);
            let mut after = before.clone();
            // (only where there is no rule of that subject and target yet: writing over an allow is another matter)
            if ban {
                after.set_ban(about.clone(), target(TARGETS[extra]), None);
            } else if before.rule(&about, &target(TARGETS[extra])).is_none() {
                let setting = Setting { effect: Effect::Deny, until: None };
                after.set_rule(about.clone(), target(TARGETS[extra]), setting);
            }
            let id = CommandId::new("cave", &["ship", "push"]);
            let outcome = |book: &RuleBook| match book.judge(&me(), &id, CommandClass::Change, now) {
                Judgement::Banned(_) => Some(false),
                Judgement::Ruled { allowed, .. } => Some(allowed),
                Judgement::Silent => None,
            };
            let was = outcome(&before);
            let is = outcome(&after);
            // (a new deny that beats the refusing rule refuses in its place, and one that does not leaves it standing)
            if was == Some(false) {
                prop_assert_eq!(is, Some(false));
            }
        }
    }
}
