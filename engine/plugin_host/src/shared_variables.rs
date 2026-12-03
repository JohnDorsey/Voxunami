//! The variables the server keeps for scripts to share (`docs/specs/scripting-sharing-review.md`): their values, whose
//! they are, and who else may read, write or share them. Nothing here knows of a script or of a command: both ask it, as
//! somebody ([`Asker`]) at a time of the world.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use script_host::{ErrorKind, KeptValue};

use crate::permission::short;
use crate::rules::Subject;
use crate::scripts::Owner;

mod saved;

/// What is said when the world's variables cannot be read.
const CANNOT_BE_READ: &str = "the shared variables of this world are in a form this server cannot read: they are left as they are";

/// The longest name a shared variable may have.
const NAME_LIMIT: usize = 32;
/// How many shared variables one owner may have.
pub(crate) const VARIABLES_PER_OWNER: usize = 100;
/// What all of one owner's variables may hold, and one of them, by [`KeptValue::room`].
pub(crate) const OWNER_ROOM: usize = 256 * 1024;
pub(crate) const VARIABLE_ROOM: usize = 64 * 1024;
/// How many grants, and notes of what was taken away, one variable keeps.
pub(crate) const ENTRIES_PER_VARIABLE: usize = 200;

/// What may be granted of a variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verb {
    Read,
    Write,
    /// To grant, and take back, what one holds of the variable oneself.
    Share,
}

impl Verb {
    pub(crate) const ALL: [Self; 3] = [Self::Read, Self::Write, Self::Share];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Share => "share",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|verb| verb.name() == name)
    }
}

/// Somebody who asks something of the store.
#[derive(Clone, Debug)]
pub(crate) struct Asker {
    pub owner: Owner,
    /// The groups they are in as they ask.
    pub groups: BTreeSet<String>,
    /// Root and the console may do anything with any variable.
    pub unrestricted: bool,
}

impl Asker {
    fn is_meant_by(&self, subject: &Subject) -> bool {
        match subject {
            Subject::Everyone => true,
            Subject::Group(group) => self.groups.contains(group),
            Subject::Player(key) => self.owner == Owner::Player(*key),
        }
    }
}

/// That somebody took a grant away, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TakenAway {
    pub by: String,
    pub at: u64,
}

/// What is written of one verb for one subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// Held, up to the time of the world given, if it ends.
    Granted {
        until: Option<u64>,
    },
    TakenAway(TakenAway),
}

impl Entry {
    pub(crate) fn holds(&self, now: u64) -> bool {
        matches!(self, Self::Granted { until } if until.is_none_or(|until| now < until))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Variable {
    /// What tells it from any other that has had its name.
    pub serial: u64,
    pub owner: Owner,
    pub value: KeptValue,
    pub entries: BTreeMap<(Subject, Verb), Entry>,
}

/// Until when something is held: for good, or up to a time of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lasting {
    ForGood,
    Until(u64),
}

impl Lasting {
    fn of(until: Option<u64>) -> Self {
        until.map_or(Self::ForGood, Self::Until)
    }

    fn covers(self, other: Self) -> bool {
        match (self, other) {
            (Self::ForGood, _) => true,
            (Self::Until(_), Self::ForGood) => false,
            (Self::Until(mine), Self::Until(theirs)) => theirs <= mine,
        }
    }
}

impl Variable {
    /// Until when `asker` holds `verb` of it, if they do at `now`.
    fn held(&self, asker: &Asker, verb: Verb, now: u64) -> Option<Lasting> {
        if asker.unrestricted || asker.owner == self.owner {
            return Some(Lasting::ForGood);
        }
        self.entries
            .iter()
            .filter(|((subject, of), entry)| {
                *of == verb && asker.is_meant_by(subject) && entry.holds(now)
            })
            .filter_map(|(_, entry)| match entry {
                Entry::Granted { until } => Some(Lasting::of(*until)),
                Entry::TakenAway(_) => None,
            })
            .reduce(|first, second| if first.covers(second) { first } else { second })
    }

    /// Whether `asker` owns it, may do anything, or holds something of it at `now`.
    pub(crate) fn is_known_to(&self, asker: &Asker, now: u64) -> bool {
        Verb::ALL
            .into_iter()
            .any(|verb| self.held(asker, verb, now).is_some())
    }

    /// The last taking away of `verb` that was about `asker`.
    fn taken_from(&self, asker: &Asker, verb: Verb) -> Option<&TakenAway> {
        self.entries
            .iter()
            .filter(|((subject, of), _)| *of == verb && asker.is_meant_by(subject))
            .filter_map(|(_, entry)| match entry {
                Entry::TakenAway(note) => Some(note),
                Entry::Granted { .. } => None,
            })
            .max_by_key(|note| note.at)
    }

    fn require(&self, name: &str, asker: &Asker, verb: Verb, now: u64) -> Result<(), Refused> {
        if self.held(asker, verb, now).is_some() {
            return Ok(());
        }
        Err(Refused::MayNot {
            name: name.to_owned(),
            doing: verb.name(),
            owner: self.owner,
            taken: self.taken_from(asker, verb).cloned(),
        })
    }

    /// Whether `asker` may write or strike a grant of `verb` that lasts so long: the owner and who may do anything always;
    /// another only with `share` and the verb itself, both for at least as long.
    fn may_hand_on(&self, asker: &Asker, verb: Verb, lasting: Lasting, now: u64) -> bool {
        [Verb::Share, verb].into_iter().all(|needed| {
            self.held(asker, needed, now)
                .is_some_and(|held| held.covers(lasting))
        })
    }

    /// Room for one more entry, made if need be by dropping a note or a grant that is over.
    fn make_way(&mut self, now: u64) -> Result<(), Refused> {
        if self.entries.len() < ENTRIES_PER_VARIABLE {
            return Ok(());
        }
        let over = self
            .entries
            .iter()
            .filter(|(_, entry)| !entry.holds(now))
            .min_by_key(|(_, entry)| match entry {
                Entry::TakenAway(note) => note.at,
                Entry::Granted { until } => until.unwrap_or(u64::MAX),
            })
            .map(|(key, _)| key.clone());
        match over {
            Some(key) => {
                self.entries.remove(&key);
                Ok(())
            }
            None => Err(Refused::TooManyGrants),
        }
    }
}

/// Why the store would not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    BadName(String),
    NameTaken(String),
    NotThere(String),
    /// There was one of the name, and it is deleted.
    Gone(String),
    MayNot {
        name: String,
        doing: &'static str,
        owner: Owner,
        taken: Option<TakenAway>,
    },
    NotYoursToGive {
        name: String,
        verb: Verb,
    },
    /// The owner holds everything already, and cannot lose it.
    TheOwners,
    LongerAlready,
    TooManyGrants,
    TooLarge {
        name: String,
    },
    OwnerFull {
        name: String,
    },
    TooMany,
    /// The world's variables are in a form this build cannot read.
    CannotBeRead,
}

impl Refused {
    /// The kind of exception a script gets of it.
    pub(crate) fn kind(&self) -> ErrorKind {
        match self {
            Self::MayNot { .. } | Self::NotYoursToGive { .. } => ErrorKind::Permission,
            Self::NotThere(_) | Self::Gone(_) => ErrorKind::Missing,
            Self::CannotBeRead => ErrorKind::Runtime,
            _ => ErrorKind::Value,
        }
    }
}

/// Whose something is, in words.
pub(crate) fn whose(owner: Owner) -> String {
    match owner {
        Owner::Console => "the console's".to_owned(),
        Owner::Player(key) => format!("{}'s", short(&key)),
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadName(name) => write!(
                formatter,
                "'{name}' cannot name a shared variable: lower case letters, digits and _, a letter first, at most \
                 {NAME_LIMIT}"
            ),
            Self::NameTaken(name) => write!(formatter, "there is already a shared variable {name}"),
            Self::NotThere(name) => write!(formatter, "there is no shared variable {name}"),
            Self::Gone(name) => {
                write!(formatter, "that shared variable {name} is not there any more")
            }
            Self::MayNot {
                name,
                doing,
                owner,
                taken,
            } => {
                write!(formatter, "you may not {doing} {name}: it is {}", whose(*owner))?;
                if let Some(note) = taken {
                    write!(formatter, "; {} took that away (tick {})", note.by, note.at)?;
                }
                Ok(())
            }
            Self::NotYoursToGive { name, verb } => write!(
                formatter,
                "you may not grant or take back {} of {name}: that takes share and {} of it, for at least as long",
                verb.name(),
                verb.name()
            ),
            Self::TheOwners => formatter.write_str("the owner holds everything of it already"),
            Self::LongerAlready => formatter.write_str(
                "a grant that lasts longer stands: take it back first, or it would be gone for good when this one ends",
            ),
            Self::TooManyGrants => write!(
                formatter,
                "a shared variable keeps at most {ENTRIES_PER_VARIABLE} grants: take some back first"
            ),
            Self::TooLarge { name } => write!(
                formatter,
                "that is too large for {name}: a shared variable holds at most {} KiB",
                VARIABLE_ROOM / 1024
            ),
            Self::OwnerFull { name } => write!(
                formatter,
                "there is no room for that in {name}: its owner's shared variables hold at most {} KiB together",
                OWNER_ROOM / 1024
            ),
            Self::TooMany => write!(
                formatter,
                "one owner has at most {VARIABLES_PER_OWNER} shared variables"
            ),
            Self::CannotBeRead => formatter.write_str(CANNOT_BE_READ),
        }
    }
}

fn is_a_name(name: &str) -> bool {
    name.len() <= NAME_LIMIT
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Every shared variable of a server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SharedVariables {
    variables: BTreeMap<String, Variable>,
    /// The serial of the last variable made.
    last_serial: u64,
    /// Whether the world holds the section, so that it has to be written even with nothing in it.
    in_the_world: bool,
    /// Whether the world's section is one this build cannot read. It is then left as it is, and nothing is shared.
    unreadable: bool,
}

impl SharedVariables {
    /// Refuses everything when the world's variables cannot be read.
    pub(crate) fn usable(&self) -> Result<(), Refused> {
        if self.unreadable {
            Err(Refused::CannotBeRead)
        } else {
            Ok(())
        }
    }

    /// What the variables of `owner` hold together, `but_for` one of them, and how many there are.
    fn held_by(&self, owner: Owner, but_for: &str) -> (usize, usize) {
        self.variables
            .iter()
            .filter(|(name, variable)| variable.owner == owner && name.as_str() != but_for)
            .fold((0, 0), |(room, count), (_, variable)| {
                (room + variable.value.room(), count + 1)
            })
    }

    fn fits(&self, name: &str, owner: Owner, value: &KeptValue) -> Result<(), Refused> {
        let room = value.room();
        if room > VARIABLE_ROOM {
            return Err(Refused::TooLarge {
                name: name.to_owned(),
            });
        }
        if self.held_by(owner, name).0 + room > OWNER_ROOM {
            return Err(Refused::OwnerFull {
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    /// Makes a variable of the asker's, and gives its serial.
    pub(crate) fn create(
        &mut self,
        asker: &Asker,
        name: &str,
        value: KeptValue,
    ) -> Result<u64, Refused> {
        if !is_a_name(name) {
            return Err(Refused::BadName(name.to_owned()));
        }
        if self.variables.contains_key(name) {
            return Err(Refused::NameTaken(name.to_owned()));
        }
        if self.held_by(asker.owner, name).1 >= VARIABLES_PER_OWNER {
            return Err(Refused::TooMany);
        }
        self.fits(name, asker.owner, &value)?;
        self.last_serial += 1;
        let variable = Variable {
            serial: self.last_serial,
            owner: asker.owner,
            value,
            entries: BTreeMap::new(),
        };
        self.variables.insert(name.to_owned(), variable);
        Ok(self.last_serial)
    }

    /// The serial and the owner of the variable of a name, which is no secret: creating one would tell.
    pub(crate) fn find(&self, name: &str) -> Result<(u64, Owner), Refused> {
        self.get(name)
            .map(|variable| (variable.serial, variable.owner))
    }

    pub(crate) fn get(&self, name: &str) -> Result<&Variable, Refused> {
        self.variables
            .get(name)
            .ok_or_else(|| Refused::NotThere(name.to_owned()))
    }

    /// The variable that had this serial under this name.
    fn the_one(&self, name: &str, serial: u64) -> Result<&Variable, Refused> {
        self.variables
            .get(name)
            .filter(|variable| variable.serial == serial)
            .ok_or_else(|| Refused::Gone(name.to_owned()))
    }

    fn existing(&mut self, name: &str) -> Result<&mut Variable, Refused> {
        self.variables
            .get_mut(name)
            .ok_or_else(|| Refused::NotThere(name.to_owned()))
    }

    /// The names, serials and owners of what the asker owns or holds something of, in order of name.
    pub(crate) fn listed<'store>(
        &'store self,
        asker: &'store Asker,
        now: u64,
    ) -> impl Iterator<Item = (&'store str, u64, Owner)> {
        self.variables
            .iter()
            .filter(move |(_, variable)| variable.is_known_to(asker, now))
            .map(|(name, variable)| (name.as_str(), variable.serial, variable.owner))
    }

    /// Whether `asker` holds `verb` of the variable at `now`.
    pub(crate) fn may(&self, asker: &Asker, name: &str, serial: u64, verb: Verb, now: u64) -> bool {
        self.the_one(name, serial)
            .is_ok_and(|variable| variable.held(asker, verb, now).is_some())
    }

    pub(crate) fn read(
        &self,
        asker: &Asker,
        name: &str,
        serial: u64,
        now: u64,
    ) -> Result<&KeptValue, Refused> {
        let variable = self.the_one(name, serial)?;
        variable.require(name, asker, Verb::Read, now)?;
        Ok(&variable.value)
    }

    pub(crate) fn write(
        &mut self,
        asker: &Asker,
        name: &str,
        serial: u64,
        value: KeptValue,
        now: u64,
    ) -> Result<(), Refused> {
        let variable = self.the_one(name, serial)?;
        variable.require(name, asker, Verb::Write, now)?;
        self.fits(name, variable.owner, &value)?;
        self.existing(name)?.value = value;
        Ok(())
    }

    /// Only the owner, root and the console delete.
    pub(crate) fn delete(&mut self, asker: &Asker, name: &str, serial: u64) -> Result<(), Refused> {
        let variable = self.the_one(name, serial)?;
        if !asker.unrestricted && asker.owner != variable.owner {
            return Err(Refused::MayNot {
                name: name.to_owned(),
                doing: "delete",
                owner: variable.owner,
                taken: None,
            });
        }
        self.variables.remove(name);
        Ok(())
    }

    /// Grants `verb` of a variable to `subject`, up to the time `until` of the world if it is to end.
    pub(crate) fn grant(
        &mut self,
        asker: &Asker,
        name: &str,
        subject: Subject,
        verb: Verb,
        until: Option<u64>,
        now: u64,
    ) -> Result<(), Refused> {
        let variable = self.existing(name)?;
        if is_the_owner(&subject, variable.owner) {
            return Err(Refused::TheOwners);
        }
        let lasting = Lasting::of(until);
        if !variable.may_hand_on(asker, verb, lasting, now) {
            return Err(Refused::NotYoursToGive {
                name: name.to_owned(),
                verb,
            });
        }
        let key = (subject, verb);
        match variable.entries.get(&key) {
            Some(entry @ Entry::Granted { until }) if entry.holds(now) => {
                if !lasting.covers(Lasting::of(*until)) {
                    return Err(Refused::LongerAlready);
                }
            }
            Some(_) => {}
            None => variable.make_way(now)?,
        }
        variable.entries.insert(key, Entry::Granted { until });
        Ok(())
    }

    /// Takes the verbs given from `subject`, leaving a note that `by` did, and gives those that were held. All or nothing:
    /// one that the asker may not take back refuses the whole, and who holds no `share` takes back nothing.
    pub(crate) fn revoke(
        &mut self,
        asker: &Asker,
        name: &str,
        subject: &Subject,
        verbs: &[Verb],
        by: &str,
        now: u64,
    ) -> Result<Vec<Verb>, Refused> {
        let variable = self.existing(name)?;
        if is_the_owner(subject, variable.owner) {
            return Err(Refused::TheOwners);
        }
        let not_yours = |verb| Refused::NotYoursToGive {
            name: name.to_owned(),
            verb,
        };
        if variable.held(asker, Verb::Share, now).is_none() {
            return Err(not_yours(verbs.first().copied().unwrap_or(Verb::Share)));
        }
        let mut held = Vec::new();
        for &verb in verbs {
            if let Some(entry @ Entry::Granted { until }) =
                variable.entries.get(&(subject.clone(), verb))
                && entry.holds(now)
            {
                if !variable.may_hand_on(asker, verb, Lasting::of(*until), now) {
                    return Err(not_yours(verb));
                }
                held.push(verb);
            }
        }
        for &verb in &held {
            let note = TakenAway {
                by: by.to_owned(),
                at: now,
            };
            variable
                .entries
                .insert((subject.clone(), verb), Entry::TakenAway(note));
        }
        Ok(held)
    }
}

fn is_the_owner(subject: &Subject, owner: Owner) -> bool {
    matches!((subject, owner), (Subject::Player(key), Owner::Player(owner)) if *key == owner)
}

#[cfg(test)]
mod tests;
