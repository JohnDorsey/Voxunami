//! What the server keeps for scripts to share: the shared variables (`docs/specs/scripting-sharing-review.md`) and the
//! shared functions (`docs/specs/scripting-functions-review.md`) are one kind of store. Each thing in it has a name, an
//! owner, a payload (a value, or the source of a function) and who else may do what with it. Nothing here knows of a script
//! or of a command: both ask it, as somebody ([`Asker`]) at a time of the world.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use script_host::ErrorKind;

use crate::permission::short;
use crate::rules::Subject;
use crate::scripts::Owner;

mod saved;

/// The longest name a shared thing may have.
const NAME_LIMIT: usize = 32;
/// How many grants, and notes of what was taken away, one shared thing keeps.
pub(crate) const ENTRIES_PER_ITEM: usize = 200;

/// What may be granted of a shared thing. Which of them a kind of thing has is [`Kind::verbs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verb {
    Read,
    /// To change the thing: a variable's value, a function's source.
    Write,
    /// To grant, and take back, what one holds of the thing oneself.
    Share,
    /// To call a function, with one's own power.
    Call,
    /// To call a function that its owner has marked, with the owner's power cut to what the owner wrote.
    CallAsOwner,
}

impl Verb {
    /// What a shared variable has.
    pub(crate) const OF_A_VARIABLE: [Self; 3] = [Self::Read, Self::Write, Self::Share];
    /// What of a shared variable a function may be lent.
    pub(crate) const LENT: [Self; 2] = [Self::Read, Self::Write];
    /// What a shared function has.
    pub(crate) const OF_A_FUNCTION: [Self; 4] =
        [Self::Call, Self::CallAsOwner, Self::Write, Self::Share];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Share => "share",
            Self::Call => "call",
            Self::CallAsOwner => "call_as_owner",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        [
            Self::Read,
            Self::Write,
            Self::Share,
            Self::Call,
            Self::CallAsOwner,
        ]
        .into_iter()
        .find(|verb| verb.name() == name)
    }
}

/// What one kind of shared thing is, and how much of it there may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    /// `variable` or `function`: what the words say.
    pub noun: &'static str,
    /// The section of the world file that holds them.
    pub section: &'static str,
    /// The verbs it has.
    pub verbs: &'static [Verb],
    /// How many one owner may have, what all of one owner's may hold together, and what one may hold, by [`Payload::room`].
    pub per_owner: usize,
    pub owner_room: usize,
    pub item_room: usize,
}

/// What a shared thing holds, apart from what is the same of every kind.
pub(crate) trait Payload: Clone + fmt::Debug + PartialEq + Eq {
    const KIND: Kind;

    /// How much room it takes, as the limits count it.
    fn room(&self) -> usize;
    fn write(&self, writer: &mut ByteWriter);
    fn read(reader: &mut ByteReader<'_>) -> Result<Self, DecodeError>;
}

/// Somebody who asks something of the store.
#[derive(Clone, Debug)]
pub(crate) struct Asker {
    pub owner: Owner,
    /// The groups they are in as they ask.
    pub groups: BTreeSet<String>,
    /// Root and the console may do anything with any shared thing.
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

/// One shared thing: a variable or a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item<P> {
    /// What tells it from any other that has had its name.
    pub serial: u64,
    pub owner: Owner,
    pub payload: P,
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

impl<P: Payload> Item<P> {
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
        P::KIND
            .verbs
            .iter()
            .any(|&verb| self.held(asker, verb, now).is_some())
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

    pub(crate) fn require(
        &self,
        name: &str,
        asker: &Asker,
        verb: Verb,
        now: u64,
    ) -> Result<(), Refused> {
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
        if self.entries.len() < ENTRIES_PER_ITEM {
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
            None => Err(Refused::TooManyGrants(P::KIND)),
        }
    }
}

/// Why the store would not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    BadName(Kind, String),
    NameTaken(Kind, String),
    NotThere(Kind, String),
    /// There was one of the name, and it is deleted.
    Gone(Kind, String),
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
    /// What nobody but the owner does, not even root.
    OnlyTheOwner {
        name: String,
        doing: &'static str,
        owner: Owner,
    },
    /// The owner holds everything already, and cannot lose it.
    TheOwners,
    LongerAlready,
    TooManyGrants(Kind),
    /// A verb the kind of thing has not (a function cannot be read, as a variable is).
    NoSuchVerb(Kind, Verb),
    TooLarge {
        kind: Kind,
        name: String,
    },
    OwnerFull {
        kind: Kind,
        name: String,
    },
    TooMany(Kind),
    /// The world's things of this kind are in a form this build cannot read.
    CannotBeRead(Kind),
}

impl Refused {
    /// The kind of exception a script gets of it.
    pub(crate) fn kind(&self) -> ErrorKind {
        match self {
            Self::MayNot { .. } | Self::NotYoursToGive { .. } | Self::OnlyTheOwner { .. } => {
                ErrorKind::Permission
            }
            Self::NotThere(..) | Self::Gone(..) => ErrorKind::Missing,
            Self::CannotBeRead(_) => ErrorKind::Runtime,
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
            Self::BadName(kind, name) => write!(
                formatter,
                "'{name}' cannot name a shared {}: lower case letters, digits and _, a letter first, at most \
                 {NAME_LIMIT}",
                kind.noun
            ),
            Self::NameTaken(kind, name) => {
                write!(formatter, "there is already a shared {} {name}", kind.noun)
            }
            Self::NotThere(kind, name) => {
                write!(formatter, "there is no shared {} {name}", kind.noun)
            }
            Self::Gone(kind, name) => write!(
                formatter,
                "that shared {} {name} is not there any more",
                kind.noun
            ),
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
            Self::OnlyTheOwner { name, doing, owner } => write!(
                formatter,
                "only its owner {doing} {name}: it is {}",
                whose(*owner)
            ),
            Self::TheOwners => formatter.write_str("the owner holds everything of it already"),
            Self::LongerAlready => formatter.write_str(
                "a grant that lasts longer stands: take it back first, or it would be gone for good when this one ends",
            ),
            Self::TooManyGrants(kind) => write!(
                formatter,
                "a shared {} keeps at most {ENTRIES_PER_ITEM} grants: take some back first",
                kind.noun
            ),
            Self::NoSuchVerb(kind, verb) => write!(
                formatter,
                "a shared {} has no verb {}: it has {}",
                kind.noun,
                verb.name(),
                kind.verbs
                    .iter()
                    .map(|verb| verb.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::TooLarge { kind, name } => write!(
                formatter,
                "that is too large for {name}: a shared {} holds at most {} KiB",
                kind.noun,
                kind.item_room / 1024
            ),
            Self::OwnerFull { kind, name } => write!(
                formatter,
                "there is no room for that in {name}: its owner's shared {}s hold at most {} KiB together",
                kind.noun,
                kind.owner_room / 1024
            ),
            Self::TooMany(kind) => write!(
                formatter,
                "one owner has at most {} shared {}s",
                kind.per_owner, kind.noun
            ),
            Self::CannotBeRead(kind) => write!(
                formatter,
                "the shared {}s of this world are in a form this server cannot read: they are left as they are",
                kind.noun
            ),
        }
    }
}

pub(crate) fn is_a_name(name: &str) -> bool {
    name.len() <= NAME_LIMIT
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Every shared thing of one kind of a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SharedStore<P: Payload> {
    items: BTreeMap<String, Item<P>>,
    /// The serial of the last one made.
    last_serial: u64,
    /// Whether the world holds the section, so that it has to be written even with nothing in it.
    in_the_world: bool,
    /// Whether the world's section is one this build cannot read. It is then left as it is, and nothing is shared.
    unreadable: bool,
}

impl<P: Payload> Default for SharedStore<P> {
    fn default() -> Self {
        Self {
            items: BTreeMap::new(),
            last_serial: 0,
            in_the_world: false,
            unreadable: false,
        }
    }
}

impl<P: Payload> SharedStore<P> {
    /// Refuses everything when the world's section cannot be read.
    pub(crate) fn usable(&self) -> Result<(), Refused> {
        if self.unreadable {
            Err(Refused::CannotBeRead(P::KIND))
        } else {
            Ok(())
        }
    }

    /// What the things of `owner` hold together, `but_for` one of them, and how many there are.
    fn held_by(&self, owner: Owner, but_for: &str) -> (usize, usize) {
        self.items
            .iter()
            .filter(|(name, item)| item.owner == owner && name.as_str() != but_for)
            .fold((0, 0), |(room, count), (_, item)| {
                (room + item.payload.room(), count + 1)
            })
    }

    fn fits(&self, name: &str, owner: Owner, payload: &P) -> Result<(), Refused> {
        let room = payload.room();
        if room > P::KIND.item_room {
            return Err(Refused::TooLarge {
                kind: P::KIND,
                name: name.to_owned(),
            });
        }
        if self.held_by(owner, name).0 + room > P::KIND.owner_room {
            return Err(Refused::OwnerFull {
                kind: P::KIND,
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    /// Makes a thing of the asker's, and gives its serial.
    pub(crate) fn create(&mut self, asker: &Asker, name: &str, payload: P) -> Result<u64, Refused> {
        if !is_a_name(name) {
            return Err(Refused::BadName(P::KIND, name.to_owned()));
        }
        if self.items.contains_key(name) {
            return Err(Refused::NameTaken(P::KIND, name.to_owned()));
        }
        if self.held_by(asker.owner, name).1 >= P::KIND.per_owner {
            return Err(Refused::TooMany(P::KIND));
        }
        self.fits(name, asker.owner, &payload)?;
        self.last_serial += 1;
        let item = Item {
            serial: self.last_serial,
            owner: asker.owner,
            payload,
            entries: BTreeMap::new(),
        };
        self.items.insert(name.to_owned(), item);
        Ok(self.last_serial)
    }

    /// The serial and the owner of the thing of a name, which is no secret: creating one would tell.
    pub(crate) fn find(&self, name: &str) -> Result<(u64, Owner), Refused> {
        self.get(name).map(|item| (item.serial, item.owner))
    }

    pub(crate) fn get(&self, name: &str) -> Result<&Item<P>, Refused> {
        self.items
            .get(name)
            .ok_or_else(|| Refused::NotThere(P::KIND, name.to_owned()))
    }

    /// The thing that had this serial under this name.
    pub(crate) fn the_one(&self, name: &str, serial: u64) -> Result<&Item<P>, Refused> {
        self.items
            .get(name)
            .filter(|item| item.serial == serial)
            .ok_or_else(|| Refused::Gone(P::KIND, name.to_owned()))
    }

    fn existing(&mut self, name: &str) -> Result<&mut Item<P>, Refused> {
        self.items
            .get_mut(name)
            .ok_or_else(|| Refused::NotThere(P::KIND, name.to_owned()))
    }

    /// The names, serials and owners of what the asker owns or holds something of, in order of name.
    pub(crate) fn listed<'store>(
        &'store self,
        asker: &'store Asker,
        now: u64,
    ) -> impl Iterator<Item = (&'store str, u64, Owner)> {
        self.items
            .iter()
            .filter(move |(_, item)| item.is_known_to(asker, now))
            .map(|(name, item)| (name.as_str(), item.serial, item.owner))
    }

    /// Whether `asker` holds `verb` of the thing at `now`.
    pub(crate) fn may(&self, asker: &Asker, name: &str, serial: u64, verb: Verb, now: u64) -> bool {
        self.the_one(name, serial)
            .is_ok_and(|item| item.held(asker, verb, now).is_some())
    }

    /// Whether `asker` could hand `verb` of the thing on at `now`: they own it, may do anything, or hold `share` and the
    /// verb itself.
    pub(crate) fn may_pass_on(
        &self,
        asker: &Asker,
        name: &str,
        serial: u64,
        verb: Verb,
        now: u64,
    ) -> bool {
        self.the_one(name, serial)
            .is_ok_and(|item| item.may_hand_on(asker, verb, Lasting::Until(now), now))
    }

    /// Whether `verb` of the thing is granted at `now` to everyone or to one of these groups: what one who is nobody in
    /// particular holds by being in them.
    pub(crate) fn granted_to_any_of(
        &self,
        groups: &BTreeSet<String>,
        name: &str,
        serial: u64,
        verb: Verb,
        now: u64,
    ) -> bool {
        self.the_one(name, serial).is_ok_and(|item| {
            item.entries.iter().any(|((subject, of), entry)| {
                let about_them = match subject {
                    Subject::Everyone => true,
                    Subject::Group(group) => groups.contains(group),
                    Subject::Player(_) => false,
                };
                *of == verb && about_them && entry.holds(now)
            })
        })
    }

    /// What a thing holds, for one who holds `verb` of it.
    pub(crate) fn read_with(
        &self,
        asker: &Asker,
        name: &str,
        serial: u64,
        verb: Verb,
        now: u64,
    ) -> Result<&P, Refused> {
        let item = self.the_one(name, serial)?;
        item.require(name, asker, verb, now)?;
        Ok(&item.payload)
    }

    /// Changes what a thing holds, for one who holds `verb` of it.
    pub(crate) fn write_with(
        &mut self,
        asker: &Asker,
        name: &str,
        serial: u64,
        verb: Verb,
        payload: P,
        now: u64,
    ) -> Result<(), Refused> {
        let item = self.the_one(name, serial)?;
        item.require(name, asker, verb, now)?;
        self.fits(name, item.owner, &payload)?;
        self.existing(name)?.payload = payload;
        Ok(())
    }

    /// Only the owner, root and the console delete.
    pub(crate) fn delete(&mut self, asker: &Asker, name: &str, serial: u64) -> Result<(), Refused> {
        let item = self.the_one(name, serial)?;
        if !asker.unrestricted && asker.owner != item.owner {
            return Err(Refused::MayNot {
                name: name.to_owned(),
                doing: "delete",
                owner: item.owner,
                taken: None,
            });
        }
        self.items.remove(name);
        Ok(())
    }

    /// Grants `verb` of a thing to `subject`, up to the time `until` of the world if it is to end.
    pub(crate) fn grant(
        &mut self,
        asker: &Asker,
        name: &str,
        subject: Subject,
        verb: Verb,
        until: Option<u64>,
        now: u64,
    ) -> Result<(), Refused> {
        let item = self.existing(name)?;
        if !P::KIND.verbs.contains(&verb) {
            return Err(Refused::NoSuchVerb(P::KIND, verb));
        }
        if is_the_owner(&subject, item.owner) {
            return Err(Refused::TheOwners);
        }
        // (calling with the owner's power is the owner's own to give)
        if verb == Verb::CallAsOwner && asker.owner != item.owner {
            return Err(Refused::OnlyTheOwner {
                name: name.to_owned(),
                doing: "grants call_as_owner of",
                owner: item.owner,
            });
        }
        let lasting = Lasting::of(until);
        if !item.may_hand_on(asker, verb, lasting, now) {
            return Err(Refused::NotYoursToGive {
                name: name.to_owned(),
                verb,
            });
        }
        let key = (subject, verb);
        match item.entries.get(&key) {
            Some(entry @ Entry::Granted { until }) if entry.holds(now) => {
                if !lasting.covers(Lasting::of(*until)) {
                    return Err(Refused::LongerAlready);
                }
            }
            Some(_) => {}
            None => item.make_way(now)?,
        }
        item.entries.insert(key, Entry::Granted { until });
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
        let item = self.existing(name)?;
        if let Some(&verb) = verbs.iter().find(|verb| !P::KIND.verbs.contains(verb)) {
            return Err(Refused::NoSuchVerb(P::KIND, verb));
        }
        if is_the_owner(subject, item.owner) {
            return Err(Refused::TheOwners);
        }
        let not_yours = |verb| Refused::NotYoursToGive {
            name: name.to_owned(),
            verb,
        };
        if item.held(asker, Verb::Share, now).is_none() {
            return Err(not_yours(verbs.first().copied().unwrap_or(Verb::Share)));
        }
        let mut held = Vec::new();
        for &verb in verbs {
            if let Some(entry @ Entry::Granted { until }) =
                item.entries.get(&(subject.clone(), verb))
                && entry.holds(now)
            {
                if !item.may_hand_on(asker, verb, Lasting::of(*until), now) {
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
            item.entries
                .insert((subject.clone(), verb), Entry::TakenAway(note));
        }
        Ok(held)
    }
}

fn is_the_owner(subject: &Subject, owner: Owner) -> bool {
    matches!((subject, owner), (Subject::Player(key), Owner::Player(owner)) if *key == owner)
}
