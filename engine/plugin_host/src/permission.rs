//! Who may use which command (scripting-spec.md sections 6 and 7): an actor, the root keys, the group of ops, and the check.
//!
//! A command says whom it is for until an administrator says otherwise ([`crate::CommandSpec::default_access`]): everyone
//! (the default), the ops, or nobody. Root may use everything, as the console may. Which keys are root is for the program that
//! runs the server to say ([`Roots`]); who is an op is part of the world and saved with it.
//!
//! Groups, grants and the two layers of rules are not here yet (phase 4b).

use std::collections::BTreeSet;
use std::fmt;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use protocol::{Nickname, PlayerKey, Tick};
use world_storage::Section;

use crate::command::DefaultAccess;

/// How long after a wrong setup code anyone has to wait before the next attempt counts, in ticks.
pub const SETUP_CODE_WAIT_TICKS: u64 = 100;

/// The one group of phase 4a that can be changed.
pub(crate) const OPS: &str = "op";
/// The group every player is in.
pub(crate) const EVERYONE: &str = "everyone";

const SECTION_VERSION: u32 = 1;

fn section_id() -> NamespacedId {
    "engine:permissions"
        .parse()
        .expect("constant identifier is valid")
}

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub allowed: bool,
    pub rule: Rule,
}

/// Where the list of root keys is kept, and who is told what an administrator should know.
pub trait RootKeeper: Send {
    /// The list changed. The error is why it could not be kept.
    fn keep(&mut self, keys: &BTreeSet<PlayerKey>) -> Result<(), String>;

    /// Something for the server's console, such as a wrong setup code. Never the code itself.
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
    keeper: Option<Box<dyn RootKeeper>>,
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

    pub fn kept_by(mut self, keeper: Box<dyn RootKeeper>) -> Self {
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

/// The roots, the ops and the state of the setup code of one running server.
#[derive(Debug, Default)]
pub(crate) struct Permissions {
    roots: Roots,
    ops: BTreeSet<PlayerKey>,
    /// Whether the world has, or has had, a list of ops. From then on one is saved even when it is empty: a section that is
    /// not written again stays in the world as it was.
    keeps_a_section: bool,
    wrong_codes: u32,
    next_attempt: Tick,
}

impl Permissions {
    /// The ops the world was saved with. The roots are said later ([`Permissions::set_roots`]).
    pub fn read(sections: &[Section]) -> Self {
        let section = sections.iter().find(|section| {
            section.identifier == section_id() && section.version == SECTION_VERSION
        });
        let ops = section
            .and_then(|section| decode(&section.payload).ok())
            .unwrap_or_default();
        Self {
            keeps_a_section: section.is_some(),
            ops,
            ..Self::default()
        }
    }

    pub fn section(&self) -> Option<Section> {
        self.keeps_a_section.then(|| Section {
            identifier: section_id(),
            version: SECTION_VERSION,
            payload: encode(&self.ops),
        })
    }

    pub fn set_roots(&mut self, roots: Roots) {
        self.roots = roots;
    }

    pub fn is_root(&self, actor: &Actor) -> bool {
        match actor {
            Actor::Console => true,
            Actor::Player { key, .. } => self.roots.everyone || self.roots.keys.contains(key),
        }
    }

    pub fn is_op(&self, key: &PlayerKey) -> bool {
        self.ops.contains(key)
    }

    pub fn ops(&self) -> impl Iterator<Item = &PlayerKey> {
        self.ops.iter()
    }

    /// Whether `actor` may use something that is for `access`.
    pub fn decide(&self, actor: &Actor, access: DefaultAccess) -> Decision {
        let allowed = |rule| Decision {
            allowed: true,
            rule,
        };
        let refused = |rule| Decision {
            allowed: false,
            rule,
        };
        let key = match actor {
            Actor::Console => return allowed(Rule::Console),
            Actor::Player { key, .. } => key,
        };
        if self.is_root(actor) {
            return allowed(Rule::Root);
        }
        match access {
            DefaultAccess::Everyone => allowed(Rule::Everyone),
            DefaultAccess::Ops if self.is_op(key) => allowed(Rule::Op),
            DefaultAccess::Ops => refused(Rule::NeedsOp),
            DefaultAccess::Nobody => refused(Rule::NeedsRoot),
        }
    }

    /// Puts a key into the ops, or takes it out. Returns whether that changed anything.
    pub fn set_op(&mut self, key: PlayerKey, op: bool) -> bool {
        let changed = if op {
            self.ops.insert(key)
        } else {
            self.ops.remove(&key)
        };
        self.keeps_a_section |= changed;
        changed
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

/// The lists of the groups: how many, and for each its name and its keys. (Only the ops for now.)
fn encode(ops: &BTreeSet<PlayerKey>) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(1);
    writer.write_string(OPS);
    writer.write_varint(ops.len() as u64);
    for key in ops {
        writer.write_raw(key.bytes());
    }
    writer.into_bytes()
}

fn decode(payload: &[u8]) -> Result<BTreeSet<PlayerKey>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let mut ops = BTreeSet::new();
    for _ in 0..reader.read_count(2)? {
        let group = reader.read_string()?.to_owned();
        for _ in 0..reader.read_count(32)? {
            let key = PlayerKey::new(reader.read_raw(32)?.try_into().expect("32 bytes were read"));
            if group == OPS {
                ops.insert(key);
            }
        }
    }
    reader.finish()?;
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(byte: u8) -> Actor {
        Actor::Player {
            key: PlayerKey::new([byte; 32]),
            nickname: Nickname::parse("Alex").unwrap(),
        }
    }

    #[test]
    fn each_actor_gets_the_rule_that_decided_for_each_kind_of_command() {
        let mut permissions = Permissions::default();
        permissions.set_roots(Roots::of([PlayerKey::new([1; 32])]));
        assert!(permissions.set_op(PlayerKey::new([2; 32]), true));
        assert!(!permissions.set_op(PlayerKey::new([2; 32]), true));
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
                permissions.decide(&actor, access),
                Decision { allowed, rule },
                "{actor} {access:?}"
            );
        }
    }

    #[test]
    fn an_actor_is_written_with_the_start_of_the_key() {
        assert_eq!(player(0xab).to_string(), "Alex (abababab)");
        assert_eq!(Actor::Console.to_string(), "console");
    }

    #[test]
    fn the_ops_are_read_back_as_written_and_a_damaged_section_gives_none() {
        let ops: BTreeSet<PlayerKey> = [3, 9].map(|byte| PlayerKey::new([byte; 32])).into();
        assert_eq!(decode(&encode(&ops)).unwrap(), ops);
        assert_eq!(decode(&encode(&BTreeSet::new())).unwrap(), BTreeSet::new());
        let bytes = encode(&ops);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
    }
}
