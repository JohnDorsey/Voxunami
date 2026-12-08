//! Who may use which command (scripting-spec.md sections 6 and 7): an actor, the root keys, the group of ops, the rules an
//! administrator has written ([`crate::rules`]), and the check that puts them together.
//!
//! The console and root may use everything. For anyone else a ban refuses; else the everyday rules about them decide; else an
//! op may use what is for ops or everyone; else what the command proposes holds ([`crate::CommandSpec::default_access`]):
//! everyone (the default), the ops, or nobody. A few of the host's own commands answer to more than the rules (`/help` is
//! anyone's, a ban is only ever root's, and so on: [`Permissions::judge`]).
//!
//! Which keys are root and which are ops, and the rules, are for the program that runs the server to say ([`Roots`], [`Ops`],
//! [`Rules`]) and to keep ([`ListKeeper`], [`RuleKeeper`]). What shared functions have been given of their owners' power
//! ([`crate::function_powers`]) is kept with the rules. None of it is part of the world: a world that someone else made says
//! nothing of who may do what with the server that runs it. The times at which rules end are times of the world
//! (`ServerWorld::world_tick`), which goes on across a restart and stands still while no server runs.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;

use protocol::{Nickname, PlayerKey, Tick};

use crate::command::{Asked, DefaultAccess};
use crate::function_powers::{FunctionPowers, MarkedCall, Powers};
use crate::rules::{Cited, Judgement, OPS, RuleBook, Subject, Who};
use crate::scripts::Owner;

/// How long after a wrong setup code anyone has to wait before the next attempt counts, in ticks.
pub const SETUP_CODE_WAIT_TICKS: u64 = 100;

/// How many changes are kept at hand (a file keeps them all).
const LOG_KEPT: usize = 200;
/// How many refusals are kept, of all players together.
const REFUSALS_KEPT: usize = 256;

/// Who is doing something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Actor {
    /// A player, who is their key; the nickname is what they are called now and decides nothing.
    Player { key: PlayerKey, nickname: Nickname },
    /// Whoever types at the server's own console.
    Console,
}

/// The first eight hexadecimal digits of a key, enough to tell two players of one nickname apart in what a person reads.
pub(crate) fn short(key: &PlayerKey) -> String {
    key.to_string()[..8].to_owned()
}

impl fmt::Display for Actor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player { key, nickname } => write!(formatter, "{nickname} ({})", short(key)),
            Self::Console => formatter.write_str("console"),
        }
    }
}

/// Why a check came out as it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The console may do everything.
    Console,
    /// The player's key is a root key.
    Root,
    /// A ban covers the command.
    Banned,
    /// Everyday rules allow it.
    Granted,
    /// Everyday rules deny it.
    Denied,
    /// The player may say who is in a group.
    Manages,
    /// The command is for everyone.
    Everyone,
    /// The command is for ops and the player is one.
    Op,
    /// The command is for ops and the player is not one.
    NeedsOp,
    /// The command is for nobody by default, so only root may use it.
    NeedsRoot,
}

/// The answer of a check: never a bare yes or no.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub allowed: bool,
    pub rule: Rule,
    /// The bans that cover it, or the everyday rules that nothing beats and that say what came out.
    pub(crate) deciding: Vec<Cited>,
    /// Allows that lost to a deny that is not narrower than they are.
    pub(crate) conflicting: Vec<Cited>,
    /// Rules that a narrower one beats.
    pub(crate) outweighed: Vec<Cited>,
}

impl Decision {
    fn of(allowed: bool, rule: Rule) -> Self {
        Self {
            allowed,
            rule,
            deciding: Vec::new(),
            conflicting: Vec::new(),
            outweighed: Vec::new(),
        }
    }

    /// What one who was refused is told.
    pub(crate) fn reason_for_the_refused(&self) -> String {
        let about = self.deciding.first().map(|cited| &cited.subject);
        match (self.rule, about) {
            (Rule::Banned, Some(Subject::Group(group))) => {
                format!("group {group} is banned from it")
            }
            (Rule::Banned, Some(Subject::Everyone)) => "it is banned for everyone".to_owned(),
            (Rule::Banned, _) => "you are banned from it".to_owned(),
            (Rule::Denied, Some(Subject::Group(group))) => {
                format!("a rule denies it to group {group}")
            }
            (Rule::Denied, Some(Subject::Everyone)) => "a rule denies it to everyone".to_owned(),
            (Rule::Denied, _) => "a rule denies it to you".to_owned(),
            (Rule::NeedsOp, _) => "it is for ops".to_owned(),
            _ => "only root may".to_owned(),
        }
    }
}

/// How one of the host's own commands is checked, beyond the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Special {
    /// Anyone may, banned or not: how a player finds out what they may do, and becomes root.
    Anyone,
    /// Only root, whatever the rules say: the bans, and the groups and who manages them.
    RootOnly,
    /// Root, and one who manages a group (which one is checked when it is named). A ban or an everyday deny still refuses.
    Managers,
    /// The rules, and one who manages a group too.
    RulesOrManagers,
}

fn special(asked: &Asked) -> Option<Special> {
    if asked.id.pack() != "engine" {
        return None;
    }
    let path: Vec<&str> = asked.id.path().iter().map(String::as_str).collect();
    match path.as_slice() {
        ["help"] | ["perm"] | ["perm", "become_root"] => Some(Special::Anyone),
        ["perm", "ban" | "unban"]
        | ["perm", "group", "create" | "delete" | "manage" | "unmanage"] => Some(Special::RootOnly),
        ["perm", "group", "add" | "remove"] => Some(Special::Managers),
        ["perm", "group", "members"] => Some(Special::RulesOrManagers),
        _ => None,
    }
}

/// Whether a command is only ever root's, so that granting it would give nothing.
pub(crate) fn only_ever_root(asked: &Asked) -> bool {
    special(asked) == Some(Special::RootOnly)
}

/// Where one of the server's lists of keys is kept, and who is told what an administrator should know.
pub trait ListKeeper: Send {
    /// The list changed. The error is why it could not be kept.
    fn keep(&mut self, keys: &BTreeSet<PlayerKey>) -> Result<(), String>;

    /// Something for the server's console, such as a wrong setup code. Never the code itself.
    fn note(&mut self, line: &str);
}

/// Where the server's rules and the log of changes are kept.
pub trait RuleKeeper: Send {
    /// The rules changed; this is the whole text of them. The error is why they could not be kept.
    fn keep(&mut self, rules: &str) -> Result<(), String>;

    /// One more line of the log, which only ever grows.
    fn record(&mut self, line: &str) -> Result<(), String>;

    /// What shared functions were given by their owners, their marks and loans, changed; this is the whole text of it. The
    /// error is why it could not be kept.
    fn keep_function_powers(&mut self, text: &str) -> Result<(), String>;

    /// Something for the server's console.
    fn note(&mut self, line: &str);
}

/// What the program that runs a server says of who is root. A server it says nothing of has none: an empty list always means
/// nobody.
#[derive(Default)]
pub struct Roots {
    /// Every player is root: for a server only this process can reach.
    everyone: bool,
    keys: BTreeSet<PlayerKey>,
    /// The code that makes the first player to give it root, while there is no root key.
    setup_code: Option<String>,
    keeper: Option<Box<dyn ListKeeper>>,
}

impl fmt::Debug for Roots {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // (not the code)
        formatter
            .debug_struct("Roots")
            .field("everyone", &self.everyone)
            .field("keys", &self.keys)
            .field("has_setup_code", &self.setup_code.is_some())
            .finish_non_exhaustive()
    }
}

impl Roots {
    pub fn nobody() -> Self {
        Self::default()
    }

    /// Every player is root. **Only for a server nothing but this process can reach.**
    pub fn everyone() -> Self {
        Self {
            everyone: true,
            ..Self::default()
        }
    }

    pub fn of(keys: impl IntoIterator<Item = PlayerKey>) -> Self {
        Self {
            keys: keys.into_iter().collect(),
            ..Self::default()
        }
    }

    /// With a code that makes the first player to give it root (`/perm become_root CODE`). It counts only while there is no
    /// root key. The code must be hard to guess; dashes and the case of letters do not matter.
    pub fn with_setup_code(mut self, code: &str) -> Self {
        self.setup_code = Some(normalized(code));
        self
    }

    pub fn kept_by(mut self, keeper: Box<dyn ListKeeper>) -> Self {
        self.keeper = Some(keeper);
        self
    }
}

fn normalized(code: &str) -> String {
    code.chars()
        .filter(|&character| character != '-')
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// The ops of a server: who they are when it starts, and where a change is kept. A server told nothing has none.
#[derive(Default)]
pub struct Ops {
    keys: BTreeSet<PlayerKey>,
    keeper: Option<Box<dyn ListKeeper>>,
}

impl fmt::Debug for Ops {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Ops")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

impl Ops {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn of(keys: impl IntoIterator<Item = PlayerKey>) -> Self {
        Self {
            keys: keys.into_iter().collect(),
            keeper: None,
        }
    }

    /// With somewhere to keep the list. Without one, a change lasts as long as the server.
    pub fn kept_by(mut self, keeper: Box<dyn ListKeeper>) -> Self {
        self.keeper = Some(keeper);
        self
    }
}

/// One change of who may do what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LogEntry {
    /// The time of the world.
    pub when: u64,
    pub actor: String,
    pub change: String,
}

impl LogEntry {
    fn written(&self) -> String {
        format!("{}\t{}\t{}", self.when, self.actor, self.change)
    }

    fn read(line: &str) -> Option<Self> {
        let mut parts = line.splitn(3, '\t');
        Some(Self {
            when: parts.next()?.parse().ok()?,
            actor: parts.next()?.to_owned(),
            change: parts.next()?.to_owned(),
        })
    }
}

/// The rules of a server: what is written when it starts, the changes made before, and where both are kept. A server told
/// nothing has no rules.
#[derive(Default)]
pub struct Rules {
    book: RuleBook,
    log: VecDeque<LogEntry>,
    function_powers: FunctionPowers,
    keeper: Option<Box<dyn RuleKeeper>>,
}

impl fmt::Debug for Rules {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Rules")
            .field("book", &self.book)
            .finish_non_exhaustive()
    }
}

impl Rules {
    pub fn none() -> Self {
        Self::default()
    }

    /// The rules of the text a [`RuleKeeper`] was given, and the lines of its log. A line of the rules that cannot be read is
    /// an error that names it; a line of the log that cannot be read decides nothing and is passed over.
    pub fn read(rules: &str, log: &str) -> Result<Self, String> {
        let mut entries: VecDeque<LogEntry> = log.lines().filter_map(LogEntry::read).collect();
        while entries.len() > LOG_KEPT {
            entries.pop_front();
        }
        Ok(Self {
            book: RuleBook::read(rules)?,
            log: entries,
            function_powers: FunctionPowers::default(),
            keeper: None,
        })
    }

    /// With what shared functions were given, from the text a [`RuleKeeper`] was given. A line that cannot be read is an
    /// error that names it.
    pub fn with_function_powers(mut self, text: &str) -> Result<Self, String> {
        self.function_powers = FunctionPowers::read(text)?;
        Ok(self)
    }

    /// With somewhere to keep them. Without one, a change lasts as long as the server.
    pub fn kept_by(mut self, keeper: Box<dyn RuleKeeper>) -> Self {
        self.keeper = Some(keeper);
        self
    }
}

/// One command a player was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub key: PlayerKey,
    pub when: u64,
    /// What they asked for: `/ship push`.
    pub typed: String,
    pub reason: String,
}

/// Who may do what on one running server, and the state of the setup code.
#[derive(Debug, Default)]
pub(crate) struct Permissions {
    roots: Roots,
    ops: Ops,
    rules: Rules,
    refusals: VecDeque<Refusal>,
    wrong_codes: u32,
    next_attempt: Tick,
    ticks_per_second: Option<u32>,
}

impl Permissions {
    pub fn set_roots(&mut self, roots: Roots) {
        self.roots = roots;
    }

    pub fn set_ops(&mut self, ops: Ops) {
        self.ops = ops;
    }

    pub fn set_rules(&mut self, rules: Rules) {
        self.rules = rules;
    }

    pub fn set_ticks_per_second(&mut self, ticks_per_second: u32) {
        self.ticks_per_second = Some(ticks_per_second.max(1));
    }

    /// How many ticks of the world's clock a second of a running server is.
    pub fn ticks_per_second(&self) -> u64 {
        u64::from(self.ticks_per_second.unwrap_or(20))
    }

    pub fn book(&self) -> &RuleBook {
        &self.rules.book
    }

    pub fn is_root(&self, actor: &Actor) -> bool {
        match actor {
            Actor::Console => true,
            Actor::Player { key, .. } => self.is_root_key(key),
        }
    }

    pub fn is_root_key(&self, key: &PlayerKey) -> bool {
        self.roots.everyone || self.roots.keys.contains(key)
    }

    /// The root keys, and whether every player is root.
    pub fn roots(&self) -> (bool, impl Iterator<Item = &PlayerKey>) {
        (self.roots.everyone, self.roots.keys.iter())
    }

    pub fn is_op(&self, key: &PlayerKey) -> bool {
        self.ops.keys.contains(key)
    }

    pub fn ops(&self) -> impl Iterator<Item = &PlayerKey> {
        self.ops.keys.iter()
    }

    /// Every group that can be changed or written of: the ops, then those made here.
    pub fn groups(&self) -> Vec<String> {
        std::iter::once(OPS.to_owned())
            .chain(self.rules.book.groups().cloned())
            .collect()
    }

    /// The player of `key` and the groups they are in, as the rules see them.
    pub fn who(&self, key: &PlayerKey) -> Who {
        let mut groups = self.rules.book.groups_of(key);
        if self.is_op(key) {
            groups.insert(OPS.to_owned());
        }
        Who {
            key: Some(*key),
            groups,
        }
    }

    /// Whether `actor` may use what is asked about, at the time `now` of the world.
    pub fn decide(&self, actor: &Actor, asked: &Asked, now: u64) -> Decision {
        match actor {
            Actor::Console => Decision::of(true, Rule::Console),
            Actor::Player { key, .. } if self.is_root_key(key) => Decision::of(true, Rule::Root),
            Actor::Player { key, .. } => self.judge(&self.who(key), asked, now),
        }
    }

    /// Whether the player of `key` may use what is asked about, at the time `now` of the world: what [`Permissions::decide`]
    /// says of that player as the actor.
    pub(crate) fn key_may(&self, key: &PlayerKey, asked: &Asked, now: u64) -> bool {
        self.is_root_key(key) || self.judge(&self.who(key), asked, now).allowed
    }

    /// The groups a block with no owner is in: the ops.
    pub(crate) fn ownerless_block_groups(&self) -> BTreeSet<String> {
        BTreeSet::from([OPS.to_owned()])
    }

    /// Whether a block with no owner may use what is asked about: what any op may, by the rules about the group of ops
    /// (`scripting-spec.md` 6.3: it runs as `server block`, with the power of the `op` group and no identity).
    pub(crate) fn ownerless_block_may(&self, asked: &Asked, now: u64) -> bool {
        let who = Who {
            key: None,
            groups: self.ownerless_block_groups(),
        };
        self.judge(&who, asked, now).allowed
    }

    /// The same for one who is not root: `who` may be a player, or stand for any member of a group (no key).
    pub fn judge(&self, who: &Who, asked: &Asked, now: u64) -> Decision {
        let special = special(asked);
        match special {
            Some(Special::Anyone) => return Decision::of(true, Rule::Everyone),
            Some(Special::RootOnly) => return Decision::of(false, Rule::NeedsRoot),
            _ => {}
        }
        let manages = || {
            self.rules
                .book
                .groups()
                .any(|group| self.rules.book.manages(who, group))
        };
        match self.rules.book.judge(who, &asked.id, asked.class, now) {
            Judgement::Banned(bans) => Decision {
                deciding: bans,
                ..Decision::of(false, Rule::Banned)
            },
            Judgement::Ruled {
                allowed,
                deciding,
                conflicting,
                outweighed,
            } if !(allowed && special == Some(Special::Managers)) => Decision {
                allowed,
                rule: if allowed { Rule::Granted } else { Rule::Denied },
                deciding,
                conflicting,
                outweighed,
            },
            // an allow alone does not let one say who is in a group: that is what managing it is
            _ if special == Some(Special::Managers) => {
                if manages() {
                    Decision::of(true, Rule::Manages)
                } else {
                    Decision::of(false, Rule::NeedsRoot)
                }
            }
            _ if special == Some(Special::RulesOrManagers) && manages() => {
                Decision::of(true, Rule::Manages)
            }
            _ => match asked.access {
                DefaultAccess::Everyone => Decision::of(true, Rule::Everyone),
                DefaultAccess::Ops if who.groups.contains(OPS) => Decision::of(true, Rule::Op),
                DefaultAccess::Ops => Decision::of(false, Rule::NeedsOp),
                DefaultAccess::Nobody => Decision::of(false, Rule::NeedsRoot),
            },
        }
    }

    /// Whether `actor` may say who is in the group.
    pub fn manages(&self, actor: &Actor, group: &str) -> bool {
        match actor {
            Actor::Console => true,
            Actor::Player { key, .. } => {
                self.is_root_key(key) || self.rules.book.manages(&self.who(key), group)
            }
        }
    }

    /// Puts a key into the ops, or takes it out, and has the list kept. Returns whether that changed anything. The error is
    /// why the changed list could not be kept: the change stands until the server stops.
    pub fn set_op(&mut self, key: PlayerKey, op: bool) -> Result<bool, String> {
        let changed = if op {
            self.ops.keys.insert(key)
        } else {
            self.ops.keys.remove(&key)
        };
        if changed
            && let Some(keeper) = &mut self.ops.keeper
            && let Err(error) = keeper.keep(&self.ops.keys)
        {
            keeper.note(&format!("the list of ops could not be written: {error}"));
            return Err(error);
        }
        Ok(changed)
    }

    /// Makes a change to the rules, drops what has ended, and has the rules kept and the change recorded. The change stands
    /// whatever fails. The error is how to end the sentence that says what was done: what could not be written, and, for the
    /// rules, that the change is therefore only until the server stops.
    pub fn change_rules(
        &mut self,
        now: u64,
        actor: &Actor,
        change: &str,
        edit: impl FnOnce(&mut RuleBook),
    ) -> Result<(), String> {
        edit(&mut self.rules.book);
        self.rules.book.forget_what_ended(now);
        let kept = match &mut self.rules.keeper {
            Some(keeper) => {
                let kept = keeper.keep(&self.rules.book.to_text());
                if let Err(error) = &kept {
                    keeper.note(&format!("the rules could not be written: {error}"));
                }
                kept.map_err(|error| {
                    format!(" until the server stops, but the rules could not be written: {error}")
                })
            }
            None => Ok(()),
        };
        let recorded = self.record(now, actor, change);
        kept.and(recorded)
    }

    /// Adds a change to the log. The error is how to end the sentence that says what was done.
    pub fn record(&mut self, now: u64, actor: &Actor, change: &str) -> Result<(), String> {
        let entry = LogEntry {
            when: now,
            actor: actor.to_string(),
            change: change.to_owned(),
        };
        let line = entry.written();
        self.rules.log.push_back(entry);
        if self.rules.log.len() > LOG_KEPT {
            self.rules.log.pop_front();
        }
        let Some(keeper) = &mut self.rules.keeper else {
            return Ok(());
        };
        keeper.record(&line).map_err(|error| {
            keeper.note(&format!("the log of changes could not be written: {error}"));
            format!(", but the log of changes could not be written: {error}")
        })
    }

    /// Why a ban refuses `actor` what is asked about, if one does. Nothing is banned to root or the console.
    pub(crate) fn banned(&self, actor: &Actor, asked: &Asked, now: u64) -> Option<String> {
        let decision = self.decide(actor, asked, now);
        (decision.rule == Rule::Banned).then(|| decision.reason_for_the_refused())
    }

    pub(crate) fn function_powers(&self) -> &FunctionPowers {
        &self.rules.function_powers
    }

    fn write_function_powers(&mut self) -> Result<(), String> {
        let Some(keeper) = &mut self.rules.keeper else {
            return Ok(());
        };
        keeper
            .keep_function_powers(&self.rules.function_powers.to_text())
            .map_err(|error| {
                keeper.note(&format!(
                    "the marks and loans of functions could not be written: {error}"
                ));
                format!(
                    " until the server stops, but the marks and loans of functions could not be written: {error}"
                )
            })
    }

    /// A change somebody makes to what functions were given: kept, and recorded in the log of who may do what. The error
    /// is how to end the sentence that says what was done.
    pub(crate) fn change_function_powers(
        &mut self,
        now: u64,
        actor: &Actor,
        change: &str,
        edit: impl FnOnce(&mut FunctionPowers),
    ) -> Result<(), String> {
        edit(&mut self.rules.function_powers);
        let kept = self.write_function_powers();
        let recorded = self.record(now, actor, change);
        kept.and(recorded)
    }

    /// The function of this name is not the one anything was given to any more (`why`): what it has goes, if it has any.
    pub(crate) fn lose_function_powers(
        &mut self,
        now: u64,
        actor: &Actor,
        function: &str,
        why: &str,
    ) -> Result<(), String> {
        if !self.rules.function_powers.has_any(function) {
            return Ok(());
        }
        let change = format!("shared function {function} lost its mark and loans: {why}");
        self.change_function_powers(now, actor, &change, |powers| powers.lose(function))
    }

    /// A shared variable is deleted: the loans of it go with it.
    pub(crate) fn lose_loans_of(
        &mut self,
        now: u64,
        actor: &Actor,
        variable: &str,
    ) -> Result<(), String> {
        let lent = self
            .rules
            .function_powers
            .all()
            .any(|(_, powers)| powers.loans.iter().any(|loan| loan.variable == variable));
        if !lent {
            return Ok(());
        }
        let change = format!("the loans of shared variable {variable} are gone: it was deleted");
        self.change_function_powers(now, actor, &change, |powers| {
            powers.forget_variable(variable);
        })
    }

    /// The calls remembered under this name are of a function that is not there any more.
    pub(crate) fn forget_calls(&mut self, function: &str) {
        self.rules.function_powers.forget_calls(function);
    }

    /// Drops what was given to functions that `stands` does not, and loans of variables that are not there, which a server
    /// does when it starts, and says so on its console.
    pub(crate) fn drop_function_powers(
        &mut self,
        stands: impl Fn(&str, &Powers) -> bool,
        variable_is_there: impl Fn(&str, u64) -> bool,
    ) {
        let (gone, loans) = self
            .rules
            .function_powers
            .keep_only(stands, variable_is_there);
        if gone.is_empty() && loans.is_empty() {
            return;
        }
        for name in &gone {
            self.note_rules(&format!(
                "what shared function {name} was given by its owner is gone: the world has no function of that name with \
                 the source and the owner it was given to"
            ));
        }
        for (function, variable) in &loans {
            self.note_rules(&format!(
                "the loan of {variable} to shared function {function} is gone: the world has no such variable"
            ));
        }
        // (a failure was noted by the writing)
        let _ = self.write_function_powers();
    }

    /// A marked function is called: said on the server's console, and remembered for its owner to see.
    pub(crate) fn marked_call(&mut self, function: &str, owner: Owner, actor: &Actor, now: u64) {
        let owner = match owner {
            Owner::Console => "the console".to_owned(),
            Owner::Player(key) => short(&key),
        };
        self.note_rules(&format!(
            "function {function} of {owner} on behalf of {actor}"
        ));
        self.rules.function_powers.remember(MarkedCall {
            function: function.to_owned(),
            when: now,
            caller: actor.to_string(),
        });
    }

    fn note_rules(&mut self, line: &str) {
        if let Some(keeper) = &mut self.rules.keeper {
            keeper.note(line);
        }
    }

    /// The changes at hand, the oldest first.
    pub fn log(&self) -> impl DoubleEndedIterator<Item = &LogEntry> + ExactSizeIterator {
        self.rules.log.iter()
    }

    pub fn refused(&mut self, refusal: Refusal) {
        self.refusals.push_back(refusal);
        if self.refusals.len() > REFUSALS_KEPT {
            self.refusals.pop_front();
        }
    }

    /// What this player was refused lately, the oldest first.
    pub fn refusals_of<'a>(&'a self, key: &'a PlayerKey) -> impl Iterator<Item = &'a Refusal> {
        self.refusals
            .iter()
            .filter(move |refusal| refusal.key == *key)
    }

    /// Whether there is a setup code that a player could give.
    pub fn offers_setup(&self) -> bool {
        !self.roots.everyone && self.roots.keys.is_empty() && self.roots.setup_code.is_some()
    }

    /// `actor` gives `code` to become root. The error is what to tell them.
    pub fn become_root(&mut self, actor: &Actor, code: &str, now: Tick) -> Result<(), String> {
        if !self.offers_setup() {
            return Err("this server has no setup code to give".to_owned());
        }
        let Actor::Player { key, .. } = actor else {
            return Err("the console is root already".to_owned());
        };
        if now < self.next_attempt {
            return Err("a wrong code was given a moment ago: wait and try again".to_owned());
        }
        if self.roots.setup_code.as_deref() != Some(normalized(code).as_str()) {
            self.wrong_codes = self.wrong_codes.saturating_add(1);
            self.next_attempt = Tick::new(now.get().saturating_add(SETUP_CODE_WAIT_TICKS));
            let wrong = self.wrong_codes;
            self.note(&format!(
                "a wrong setup code from {actor} ({wrong} wrong so far)"
            ));
            return Err("that is not the code".to_owned());
        }
        self.roots.setup_code = None;
        self.roots.keys.insert(*key);
        self.note(&format!("{actor} is root now"));
        if let Some(keeper) = &mut self.roots.keeper
            && let Err(error) = keeper.keep(&self.roots.keys)
        {
            keeper.note(&format!(
                "the list of root keys could not be written: {error}"
            ));
            return Err(format!(
                "you are root until the server stops, but the list of root keys could not be written: {error}"
            ));
        }
        Ok(())
    }

    fn note(&mut self, line: &str) {
        if let Some(keeper) = &mut self.roots.keeper {
            keeper.note(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{CommandClass, CommandId};

    fn player(byte: u8) -> Actor {
        Actor::Player {
            key: PlayerKey::new([byte; 32]),
            nickname: Nickname::parse("Alex").unwrap(),
        }
    }

    /// A command of the pack `cave` that is for `access`.
    fn asked(access: DefaultAccess) -> Asked {
        Asked {
            id: CommandId::new("cave", &["tp"]),
            class: CommandClass::Change,
            access,
        }
    }

    /// One of the host's own, which proposes nobody.
    fn host(path: &[&str]) -> Asked {
        Asked {
            id: CommandId::new("engine", path),
            class: CommandClass::Permission,
            access: DefaultAccess::Nobody,
        }
    }

    fn permissions(rules: &str) -> Permissions {
        let mut permissions = Permissions::default();
        permissions.set_roots(Roots::of([PlayerKey::new([1; 32])]));
        assert_eq!(permissions.set_op(PlayerKey::new([2; 32]), true), Ok(true));
        assert_eq!(permissions.set_op(PlayerKey::new([2; 32]), true), Ok(false));
        permissions.set_rules(Rules::read(rules, "").unwrap());
        permissions
    }

    fn check(permissions: &Permissions, actor: &Actor, asked: &Asked) -> (bool, Rule) {
        let decision = permissions.decide(actor, asked, 0);
        (decision.allowed, decision.rule)
    }

    #[test]
    fn each_actor_gets_the_rule_that_decided_for_each_kind_of_command() {
        let permissions = permissions("");
        use DefaultAccess::{Everyone, Nobody, Ops};
        for (actor, access, allowed, rule) in [
            (Actor::Console, Nobody, true, Rule::Console),
            (player(1), Nobody, true, Rule::Root),
            (player(1), Ops, true, Rule::Root),
            (player(2), Nobody, false, Rule::NeedsRoot),
            (player(2), Ops, true, Rule::Op),
            (player(2), Everyone, true, Rule::Everyone),
            (player(3), Ops, false, Rule::NeedsOp),
            (player(3), Nobody, false, Rule::NeedsRoot),
            (player(3), Everyone, true, Rule::Everyone),
        ] {
            assert_eq!(
                check(&permissions, &actor, &asked(access)),
                (allowed, rule),
                "{actor} {access:?}"
            );
        }
    }

    #[test]
    fn a_rule_stands_above_what_a_command_proposes_and_above_being_an_op_and_binds_no_root() {
        // for ops by proposal, and an op: an explicit deny still stops them
        let denied = permissions("deny group op cave:tp\n");
        assert_eq!(
            check(&denied, &player(2), &asked(DefaultAccess::Ops)),
            (false, Rule::Denied)
        );
        assert_eq!(
            check(&denied, &player(1), &asked(DefaultAccess::Ops)),
            (true, Rule::Root)
        );
        let granted = permissions("allow everyone cave:tp\n");
        assert_eq!(
            check(&granted, &player(3), &asked(DefaultAccess::Nobody)),
            (true, Rule::Granted)
        );
        let banned = permissions("ban everyone *\nallow everyone cave:tp\n");
        assert_eq!(
            check(&banned, &player(2), &asked(DefaultAccess::Everyone)),
            (false, Rule::Banned)
        );
        assert_eq!(
            check(&banned, &Actor::Console, &asked(DefaultAccess::Everyone)),
            (true, Rule::Console)
        );
    }

    #[test]
    fn the_hosts_own_commands_answer_to_more_than_the_rules() {
        let key = PlayerKey::new([3; 32]);
        let everything = permissions(&format!(
            "allow everyone engine:*\nban player {key} engine:help\nban player {key} engine:perm\n"
        ));
        // help and what one is: anyone's, banned or not
        for path in [&["help"][..], &["perm"], &["perm", "become_root"]] {
            // (a ban of `perm` covers what is below it, which are not these)
            assert_eq!(
                check(&everything, &player(3), &host(path)),
                (true, Rule::Everyone),
                "{path:?}"
            );
        }
        // never by rules
        for path in [
            &["perm", "ban"][..],
            &["perm", "unban"],
            &["perm", "group", "create"],
            &["perm", "group", "manage"],
        ] {
            assert_eq!(
                check(&everything, &player(4), &host(path)),
                (false, Rule::NeedsRoot),
                "{path:?}"
            );
        }
        let add = host(&["perm", "group", "add"]);
        let members = host(&["perm", "group", "members"]);
        // an allow does not make a manager
        assert_eq!(
            check(&everything, &player(4), &add),
            (false, Rule::NeedsRoot)
        );
        assert_eq!(
            check(&everything, &player(4), &members),
            (true, Rule::Granted)
        );
        let managed = format!("group red\nmanager red player {key}\n");
        let manager = permissions(&managed);
        assert_eq!(check(&manager, &player(3), &add), (true, Rule::Manages));
        assert_eq!(check(&manager, &player(3), &members), (true, Rule::Manages));
        assert!(manager.manages(&player(3), "red"));
        assert!(!manager.manages(&player(3), "blue"));
        assert!(!manager.manages(&player(4), "red"));
        // and a deny or a ban stops a manager
        for stop in ["deny", "ban"] {
            let stopped = permissions(&format!("{managed}{stop} player {key} engine:perm.group\n"));
            assert!(!stopped.decide(&player(3), &add, 0).allowed, "{stop}");
        }
    }

    #[test]
    fn an_actor_is_written_with_the_start_of_the_key() {
        assert_eq!(player(0xab).to_string(), "Alex (abababab)");
        assert_eq!(Actor::Console.to_string(), "console");
    }

    #[test]
    fn a_log_is_read_back_and_a_damaged_line_of_it_is_passed_over() {
        let rules =
            Rules::read("", "7\tconsole\tmade group red\nnonsense\n9\ta (b)\tx\ty\n").unwrap();
        let entries: Vec<_> = rules
            .log
            .iter()
            .map(|entry| (entry.when, entry.actor.as_str(), entry.change.as_str()))
            .collect();
        assert_eq!(
            entries,
            [(7, "console", "made group red"), (9, "a (b)", "x\ty")]
        );
    }
}
