//! `/perm`, the host's own command for who may use what (scripting-spec.md 7): the ops and the groups and who is in them, the
//! rules and bans, the setup code, and (in [`crate::perm_queries`]) the questions about them.
//!
//! The host asks the check before this runs, as for any command. What is checked here depends on what was named: which group
//! is managed, and that nobody gives what they do not hold themselves.

use server::ServerWorld;

use crate::command::{Argument, Arguments, CommandClass, CommandNode, CommandSpec, DefaultAccess};
use crate::perm_queries;
use crate::perm_words::{
    self, check_it_names_something, client_of, find_player, named, require_group, subject_shown,
    target_shown,
};
use crate::permission::{Actor, Permissions, Rule, only_ever_root};
use crate::rules::{Effect, OPS, Setting, Subject, Target, check_group_name};

pub(crate) const PERM_COMMAND: &str = "perm";

/// The tree. `with_become_root` is false for a list of commands where there is no code to give: the subcommand is accepted
/// all the same, and answers that there is none.
pub(crate) fn spec(with_become_root: bool) -> CommandSpec {
    let group = || Argument::word("group");
    let player = || Argument::word("player");
    let who = || Argument::word("who");
    let what = || Argument::word("what");
    // the changes of rules are for nobody until an administrator is given them; the questions are for ops
    let change =
        |name, summary| CommandSpec::new(name, summary).default_access(DefaultAccess::Nobody);
    let question = |name, summary| {
        CommandSpec::new(name, summary)
            .class(CommandClass::Read)
            .default_access(DefaultAccess::Ops)
    };
    let timed = |name, summary| {
        change(name, summary)
            .argument(who())
            .argument(what())
            .argument(Argument::rest("time").optional())
            .shown_as(&["WHO WHAT [for TIME]"])
    };
    let mut perm = CommandSpec::new(PERM_COMMAND, "says what you may use")
        .class(CommandClass::Permission)
        .runs_alone();
    if with_become_root {
        perm = perm.subcommand(
            CommandSpec::new(
                "become_root",
                "makes you root, with the code the server printed on its console",
            )
            .argument(Argument::word("code")),
        );
    }
    let of_a_group = |name, summary| CommandSpec::new(name, summary).argument(group());
    perm.subcommand(
        change("group", "says and changes who is in a group")
            .subcommand(
                CommandSpec::new(
                    "add",
                    "puts a player in a group: a connected player's nickname, or anyone's key",
                )
                .argument(group())
                .argument(player()),
            )
            .subcommand(
                CommandSpec::new("remove", "takes a player out of a group")
                    .argument(group())
                    .argument(player()),
            )
            .subcommand(of_a_group("members", "says who is in a group").class(CommandClass::Read))
            .subcommand(
                CommandSpec::new("list", "says which groups there are").class(CommandClass::Read),
            )
            .subcommand(of_a_group("create", "makes a group"))
            .subcommand(of_a_group(
                "delete",
                "takes a group away, with every rule about it",
            ))
            .subcommand(
                CommandSpec::new("manage", "lets a player or a group say who is in a group")
                    .argument(group())
                    .argument(who()),
            )
            .subcommand(
                CommandSpec::new("unmanage", "takes that back")
                    .argument(group())
                    .argument(who()),
            ),
    )
    .subcommand(timed(
        "grant",
        "allows a player or a group a command, a command.*, a pack:* or a class:NAME",
    ))
    .subcommand(timed(
        "deny",
        "refuses it to them; a deny of a command covers its subcommands",
    ))
    .subcommand(
        change("revoke", "takes a rule back: * for all of theirs")
            .argument(who())
            .argument(what()),
    )
    .subcommand(
        change(
            "ban",
            "refuses what no rule can undo: everything, if none is named",
        )
        .argument(who())
        .argument(Argument::rest("what").optional())
        .shown_as(&["WHO [WHAT] [for TIME]"]),
    )
    .subcommand(
        change("unban", "takes a ban back")
            .argument(who())
            .argument(what().optional()),
    )
    .subcommand(
        question(
            "why",
            "says why a player may or may not, or what they were refused",
        )
        .argument(player())
        .argument(Argument::rest("action").optional())
        .shown_as(&["PLAYER [ACTION]"]),
    )
    .subcommand(question("what", "says what a player may use").argument(player()))
    .subcommand(
        question("who", "says who may use a command")
            .argument(Argument::rest("action"))
            .shown_as(&["ACTION"]),
    )
    .subcommand(question("rules", "lists the rules").argument(who().optional()))
    .subcommand(
        question("log", "lists the latest changes").argument(Argument::integer("n").optional()),
    )
}

/// Runs a call that has been allowed. The lines are for whoever called. `nodes` are all the commands of the server.
pub(crate) fn run(
    permissions: &mut Permissions,
    actor: &Actor,
    arguments: &Arguments<'_>,
    nodes: &[CommandNode],
    world: &mut ServerWorld,
) -> Result<Vec<String>, String> {
    let mut call = Call {
        permissions,
        actor,
        nodes,
        world,
    };
    match arguments.subcommand() {
        [] => Ok(call.what_one_is()),
        ["become_root"] => {
            let now = call.world.tick();
            call.permissions
                .become_root(actor, arguments.word(0), now)?;
            let (when, change) = (call.now(), format!("{actor} is root"));
            call.permissions
                .record(when, actor, &change)
                .map_err(|ending| format!("you are root now{ending}"))?;
            Ok(vec!["you are root now: you may use everything".to_owned()])
        }
        ["group", "list"] => Ok(vec![format!(
            "the groups: everyone, {}",
            call.permissions.groups().join(", ")
        )]),
        ["group", "create"] => call.create(arguments.word(0)).map(one),
        ["group", "delete"] => call.delete(arguments.word(0)).map(one),
        ["group", "members"] => call.members(arguments.word(0)).map(one),
        ["group", change @ ("add" | "remove")] => call
            .set_member(arguments.word(0), arguments.word(1), *change == "add")
            .map(one),
        ["group", change @ ("manage" | "unmanage")] => call
            .set_manager(arguments.word(0), arguments.word(1), *change == "manage")
            .map(one),
        ["grant"] => call
            .set_rule(
                arguments.word(0),
                arguments.word(1),
                arguments.rest(2),
                Effect::Allow,
            )
            .map(one),
        ["deny"] => call
            .set_rule(
                arguments.word(0),
                arguments.word(1),
                arguments.rest(2),
                Effect::Deny,
            )
            .map(one),
        ["revoke"] => call.revoke(arguments.word(0), arguments.word(1)).map(one),
        ["ban"] => call.ban(arguments.word(0), arguments.rest(1)).map(one),
        ["unban"] => {
            let what = arguments.present(1).then(|| arguments.word(1));
            call.unban(arguments.word(0), what).map(one)
        }
        ["why"] => perm_queries::why(
            call.permissions,
            call.world,
            call.nodes,
            arguments.word(0),
            arguments.rest(1),
        ),
        ["what"] => perm_queries::what(call.permissions, call.world, call.nodes, arguments.word(0)),
        ["who"] => perm_queries::who(call.permissions, call.world, call.nodes, arguments.rest(0)),
        ["rules"] => {
            let about = arguments.present(0).then(|| arguments.word(0));
            perm_queries::rules(call.permissions, call.world, call.nodes, about)
        }
        ["log"] => {
            let count = arguments.present(0).then(|| arguments.integer(0));
            perm_queries::log(call.permissions, call.world, count)
        }
        other => unreachable!("/perm has no subcommand {other:?}"),
    }
}

fn one(line: String) -> Vec<String> {
    vec![line]
}

/// Whether a rule or ban that ends at `new` would take the place of one that lasts longer, `old` being when that one ends:
/// when the new one ran out, the old would be gone for good with it.
fn cuts_short(new: Option<u64>, old: Option<u64>) -> bool {
    new.is_some_and(|new| old.is_none_or(|old| old > new))
}

/// `[for TIME]`, as the words that are left of a call.
pub(crate) fn for_how_long<'word>(
    words: &[&'word str],
    usage: &str,
) -> Result<Option<&'word str>, String> {
    match words {
        [] => Ok(None),
        ["for", time] => Ok(Some(time)),
        _ => Err(format!("usage: {usage}")),
    }
}

/// One call of `/perm`.
struct Call<'call> {
    permissions: &'call mut Permissions,
    actor: &'call Actor,
    nodes: &'call [CommandNode],
    world: &'call mut ServerWorld,
}

impl Call<'_> {
    /// The time of the world, which the ends of rules are times of.
    fn now(&self) -> u64 {
        self.world.world_tick()
    }

    fn what_one_is(&self) -> Vec<String> {
        let first = match self.actor {
            Actor::Console => "you are the console: you may use everything",
            _ if self.permissions.is_root(self.actor) => "you are root: you may use everything",
            Actor::Player { key, .. } if self.permissions.is_op(key) => "you are an op",
            Actor::Player { .. } => "you may use what everyone may",
        };
        let mut lines = vec![first.to_owned()];
        let Actor::Player { key, .. } = self.actor else {
            return lines;
        };
        if self.permissions.is_root(self.actor) {
            return lines;
        }
        let who = self.permissions.who(key);
        let made: Vec<&str> = who
            .groups
            .iter()
            .filter(|group| *group != OPS)
            .map(String::as_str)
            .collect();
        if !made.is_empty() {
            lines.push(format!("your groups: {}", made.join(", ")));
        }
        let book = self.permissions.book();
        let managed: Vec<&str> = book
            .groups()
            .filter(|group| book.manages(&who, group))
            .map(String::as_str)
            .collect();
        if !managed.is_empty() {
            lines.push(format!("you say who is in: {}", managed.join(", ")));
        }
        let now = self.now();
        for cited in book.all() {
            let about_me = match &cited.subject {
                Subject::Everyone => true,
                Subject::Group(group) => who.groups.contains(group),
                Subject::Player(other) => other == key,
            };
            if cited.ban && about_me && cited.until.is_none_or(|until| now < until) {
                lines.push(perm_words::cited_shown(
                    self.permissions,
                    self.world,
                    &cited,
                ));
            }
        }
        lines
    }

    /// Writes a change of the rules, which stands even where it could not be kept.
    fn change(
        &mut self,
        said: &str,
        edit: impl FnOnce(&mut crate::rules::RuleBook),
    ) -> Result<(), String> {
        let now = self.now();
        self.permissions
            .change_rules(now, self.actor, said, edit)
            .map_err(|ending| format!("{said}{ending}"))
    }

    /// A player is told what an administrator did to them, unless they did it themselves.
    fn tell(&mut self, key: &protocol::PlayerKey, text: &str) {
        let own = matches!(self.actor, Actor::Player { key: caller, .. } if caller == key);
        if let Some(client) = client_of(self.world, key)
            && !own
        {
            self.world.reply(client, text);
        }
    }

    // ---- groups ----

    fn create(&mut self, typed: &str) -> Result<String, String> {
        let name = typed.to_ascii_lowercase();
        if self.permissions.book().has_group(&name) {
            return Ok(format!("there is a group {name} already"));
        }
        check_group_name(&name)?;
        let said = format!("there is now a group {name}");
        self.change(&said, |book| {
            book.create_group(&name);
        })?;
        Ok(said)
    }

    fn delete(&mut self, typed: &str) -> Result<String, String> {
        let group = require_group(self.permissions, typed)?;
        if group == OPS {
            return Err("the ops cannot be taken away".to_owned());
        }
        let about = Subject::Group(group.clone());
        let rules = self
            .permissions
            .book()
            .all()
            .filter(|cited| cited.subject == about)
            .count();
        let said = match rules {
            0 => format!("the group {group} is gone"),
            1 => format!("the group {group} is gone, with 1 rule about it"),
            count => format!("the group {group} is gone, with {count} rules about it"),
        };
        self.change(&said, |book| {
            book.delete_group(&group);
        })?;
        Ok(said)
    }

    /// The group named, if the caller may say who is in it.
    fn group_of_the_callers(&self, typed: &str, change: &str) -> Result<String, String> {
        let group = require_group(self.permissions, typed)?;
        if self.permissions.manages(self.actor, &group) {
            return Ok(group);
        }
        Err(if group == OPS {
            format!("you may not use /perm group {change}: only root says who is an op")
        } else {
            format!("you may not use /perm group {change}: you do not manage {group}")
        })
    }

    fn members(&mut self, typed: &str) -> Result<String, String> {
        // (one who may ask only because they manage a group may ask of the groups they manage)
        let node = self
            .nodes
            .iter()
            .find(|node| node.id.to_string() == "engine:perm.group.members")
            .expect("the host's own command is among the nodes");
        let rule = self
            .permissions
            .decide(self.actor, &node.asked(), self.now())
            .rule;
        let group = if rule == Rule::Manages {
            self.group_of_the_callers(typed, "members")?
        } else {
            require_group(self.permissions, typed)?
        };
        let keys: Vec<_> = if group == OPS {
            self.permissions.ops().copied().collect()
        } else {
            self.permissions.book().members(&group).copied().collect()
        };
        let members: Vec<String> = keys
            .iter()
            .map(|key| named(self.world, key, true))
            .collect();
        Ok(match (group.as_str(), members.is_empty()) {
            (OPS, true) => "there are no ops".to_owned(),
            (OPS, false) => format!("the ops: {}", members.join(", ")),
            (_, true) => format!("{group} has no members"),
            (_, false) => format!("the members of {group}: {}", members.join(", ")),
        })
    }

    fn set_member(&mut self, typed: &str, player: &str, member: bool) -> Result<String, String> {
        let change = if member { "add" } else { "remove" };
        let group = self.group_of_the_callers(typed, change)?;
        let (key, _) = find_player(self.world, player)?;
        let name = named(self.world, &key, false);
        let word = if member { "now" } else { "no longer" };
        let (said, told, unchanged) = if group == OPS {
            (
                format!("{name} is {word} an op"),
                format!("you are {word} an op"),
                if member { "an op already" } else { "not an op" }.to_owned(),
            )
        } else {
            (
                format!("{name} is {word} in {group}"),
                format!("you are {word} in {group}"),
                if member {
                    format!("in {group} already")
                } else {
                    format!("not in {group}")
                },
            )
        };
        let kept = if group == OPS {
            match self.permissions.set_op(key, member) {
                Ok(false) => return Ok(format!("{name} is {unchanged}")),
                Ok(true) => {
                    let now = self.now();
                    self.permissions
                        .record(now, self.actor, &said)
                        .map_err(|ending| format!("{said}{ending}"))
                }
                Err(error) => Err(format!(
                    "{said} until the server stops, but the list of ops could not be written: {error}"
                )),
            }
        } else {
            let is_one = self
                .permissions
                .book()
                .members(&group)
                .any(|one| *one == key);
            if is_one == member {
                return Ok(format!("{name} is {unchanged}"));
            }
            self.change(&said, |book| {
                book.set_member(&group, key, member);
            })
        };
        self.tell(&key, &told);
        kept.map(|()| said)
    }

    fn set_manager(&mut self, typed: &str, who: &str, may: bool) -> Result<String, String> {
        let group = require_group(self.permissions, typed)?;
        if group == OPS {
            return Err("only root says who is an op".to_owned());
        }
        let manager = perm_words::subject(self.permissions, self.world, who)?;
        if manager == Subject::Everyone {
            return Err(
                "a group that everyone manages has no manager: name a player or a group".to_owned(),
            );
        }
        let name = subject_shown(self.world, &manager);
        let is_one = self
            .permissions
            .book()
            .managers()
            .any(|(managed, one)| *managed == group && *one == manager);
        if is_one == may {
            let state = if may { "does already" } else { "does not" };
            return Ok(format!("{name} {state} say who is in {group}"));
        }
        let word = if may { "now" } else { "no longer" };
        let said = format!("{name} {word} says who is in {group}");
        self.change(&said, |book| {
            book.set_manager(&group, manager, may);
        })?;
        Ok(said)
    }

    // ---- rules and bans ----

    /// Root may change any rule. Anyone else may change one only about commands they may use themselves, and for no longer
    /// than they may: nobody gives, or takes from another, what they do not hold.
    fn check_it_is_held(
        &self,
        target: &Target,
        effect: Effect,
        until: Option<u64>,
    ) -> Result<(), String> {
        if self.permissions.is_root(self.actor) {
            return Ok(());
        }
        let covered: Vec<&CommandNode> = self
            .nodes
            .iter()
            .filter(|node| node.runs && target.covers(&node.id, node.asked().class, effect))
            .collect();
        if covered.is_empty() {
            return Err("only root may change rules about commands that are not there".to_owned());
        }
        let now = self.now();
        // what a check says changes by itself only where a rule ends, so these are all the times to ask about
        let moments = std::iter::once(now).chain(
            self.permissions
                .book()
                .ends_after(now)
                .into_iter()
                .filter(|&end| until.is_none_or(|until| end < until)),
        );
        for moment in moments {
            for node in &covered {
                if self
                    .permissions
                    .decide(self.actor, &node.asked(), moment)
                    .allowed
                {
                    continue;
                }
                let typed = node.typed();
                return Err(if moment == now {
                    format!("you may not use {typed} yourself, so you may not change who does")
                } else {
                    format!(
                        "you may use {typed} only for another {}: give a time no longer than that",
                        perm_words::time_shown(moment - now, self.permissions.ticks_per_second())
                    )
                });
            }
        }
        Ok(())
    }

    /// The time a rule ends, and what to say of how long it lasts.
    fn ending(&self, time: Option<&str>) -> Result<(Option<u64>, String), String> {
        let Some(time) = time else {
            return Ok((None, String::new()));
        };
        let rate = self.permissions.ticks_per_second();
        let ticks = perm_words::ticks_of(time, rate)?;
        let said = format!(
            " for {} of the server running",
            perm_words::time_shown(ticks, rate)
        );
        Ok((Some(self.now().saturating_add(ticks)), said))
    }

    /// A target typed where one rule is written: it has to name a command there is, and one a rule can be about.
    fn target_of_a_new_rule(&self, typed: &str, effect: Effect) -> Result<Target, String> {
        let target = perm_words::target(typed, self.nodes)?;
        check_it_names_something(&target, effect, self.nodes)?;
        if let Target::Command(id) = &target
            && let Some(node) = self.nodes.iter().find(|node| node.id == *id)
            && effect == Effect::Allow
            && only_ever_root(&node.asked())
        {
            return Err(format!(
                "{} is only ever root's: it cannot be granted",
                node.typed()
            ));
        }
        Ok(target)
    }

    fn set_rule(
        &mut self,
        who: &str,
        what: &str,
        rest: &[&str],
        effect: Effect,
    ) -> Result<String, String> {
        let word = match effect {
            Effect::Allow => "grant",
            Effect::Deny => "deny",
        };
        let time = for_how_long(rest, &format!("/perm {word} WHO WHAT [for TIME]"))?;
        let subject = perm_words::subject(self.permissions, self.world, who)?;
        let target = self.target_of_a_new_rule(what, effect)?;
        if target == Target::Everything {
            return Err(match effect {
                Effect::Allow => "name what to allow: a command, a pack:* or a class:NAME",
                Effect::Deny => "to refuse everything, use /perm ban",
            }
            .to_owned());
        }
        let (until, lasting) = self.ending(time)?;
        self.check_it_is_held(&target, effect, until)?;
        let name = subject_shown(self.world, &subject);
        let shown = target_shown(&target);
        let now = self.now();
        // (one that has ended and is not yet forgotten is none)
        let before = self
            .permissions
            .book()
            .rule(&subject, &target)
            .filter(|before| before.until.is_none_or(|end| now < end));
        let setting = Setting { effect, until };
        let word_of = |effect| match effect {
            Effect::Allow => "allowed",
            Effect::Deny => "denied",
        };
        let state = word_of(effect);
        if before == Some(setting) {
            return Ok(format!("{name} is {state} {shown} already"));
        }
        if let Some(before) = before
            && cuts_short(until, before.until)
        {
            return Err(format!(
                "{name} is {} {shown} for longer than that already: take it back first with /perm revoke",
                word_of(before.effect)
            ));
        }
        let said = format!("{name} is now {state} {shown}{lasting}");
        let mut notes = String::new();
        if before.is_some_and(|before| before.effect != effect) {
            notes.push_str(match effect {
                Effect::Allow => " (in the place of a deny)",
                Effect::Deny => " (in the place of an allow)",
            });
        }
        if let Subject::Player(key) = &subject
            && self.permissions.is_root_key(key)
        {
            notes.push_str(" (root is not bound by it)");
        }
        self.change(&said, |book| {
            book.set_rule(subject, target, setting);
        })?;
        Ok(said + &notes)
    }

    fn revoke(&mut self, who: &str, what: &str) -> Result<String, String> {
        let subject = perm_words::subject(self.permissions, self.world, who)?;
        let target = match what {
            "*" => None,
            // (it need not name anything: a rule about a plugin that is away can be taken back)
            typed => Some(perm_words::target(typed, self.nodes)?),
        };
        let name = subject_shown(self.world, &subject);
        let found = self.permissions.book().rules_of(&subject, target.as_ref());
        if found.is_empty() {
            let banned = self.permissions.book().all().any(|cited| {
                cited.ban
                    && cited.subject == subject
                    && target.as_ref().is_none_or(|target| cited.target == *target)
            });
            let hint = if banned {
                " (what is banned is taken back with /perm unban)"
            } else {
                ""
            };
            let on = target.map_or(String::new(), |target| {
                format!(" on {}", target_shown(&target))
            });
            return Ok(format!("{name} has no rule{on}{hint}"));
        }
        for (covered, setting) in &found {
            self.check_it_is_held(covered, setting.effect, None)?;
        }
        let taken: Vec<String> = found
            .iter()
            .map(|(covered, setting)| {
                let state = match setting.effect {
                    Effect::Allow => "allow",
                    Effect::Deny => "deny",
                };
                format!("the {state} of {}", target_shown(covered))
            })
            .collect();
        let said = format!("taken back from {name}: {}", taken.join(", "));
        self.change(&said, |book| {
            for (covered, _) in &found {
                book.remove_rule(&subject, covered);
            }
        })?;
        Ok(said)
    }

    fn ban(&mut self, who: &str, rest: &[&str]) -> Result<String, String> {
        let usage = "/perm ban WHO [WHAT] [for TIME]";
        let (what, rest) = match rest {
            [first, ..] if *first != "for" => (Some(*first), &rest[1..]),
            _ => (None, rest),
        };
        let time = for_how_long(rest, usage)?;
        let subject = perm_words::subject(self.permissions, self.world, who)?;
        let target = match what {
            None => Target::Everything,
            Some(typed) => self.target_of_a_new_rule(typed, Effect::Deny)?,
        };
        if let Subject::Player(key) = &subject
            && self.permissions.is_root_key(key)
        {
            return Err("root cannot be banned".to_owned());
        }
        let (until, lasting) = self.ending(time)?;
        let name = subject_shown(self.world, &subject);
        let now = self.now();
        let before = self
            .permissions
            .book()
            .all()
            .find(|cited| cited.ban && cited.subject == subject && cited.target == target)
            .filter(|before| before.until.is_none_or(|end| now < end));
        if let Some(before) = before
            && cuts_short(until, before.until)
        {
            return Err(format!(
                "{name} is banned from {} for longer than that already: take it back first with /perm unban",
                target_shown(&target)
            ));
        }
        let from = format!("banned from {}{lasting}", target_shown(&target));
        let said = format!("{name} is now {from}");
        self.change(&said, |book| {
            book.set_ban(subject.clone(), target, until);
        })?;
        if let Subject::Player(key) = &subject {
            self.tell(key, &format!("you are now {from}"));
        }
        Ok(said)
    }

    fn unban(&mut self, who: &str, what: Option<&str>) -> Result<String, String> {
        let subject = perm_words::subject(self.permissions, self.world, who)?;
        let target = what
            .map(|typed| perm_words::target(typed, self.nodes))
            .transpose()?;
        let name = subject_shown(self.world, &subject);
        let found: Vec<Target> = self
            .permissions
            .book()
            .all()
            .filter(|cited| {
                cited.ban
                    && cited.subject == subject
                    && target.as_ref().is_none_or(|target| cited.target == *target)
            })
            .map(|cited| cited.target)
            .collect();
        if found.is_empty() {
            return Ok(format!("{name} has no such ban"));
        }
        let lifted: Vec<String> = found.iter().map(target_shown).collect();
        let said = format!("{name} is no longer banned from {}", lifted.join(", "));
        self.change(&said, |book| {
            book.lift_bans(&subject, target.as_ref());
        })?;
        if let Subject::Player(key) = &subject {
            let told = format!("you are no longer banned from {}", lifted.join(", "));
            self.tell(key, &told);
        }
        Ok(said)
    }
}
