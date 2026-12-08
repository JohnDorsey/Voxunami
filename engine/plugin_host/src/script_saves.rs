//! The scripts a world file holds: for the console and for each player who ran code, the record of their session
//! (`script_host::KeptSession`; `docs/reference/world-file-format.md`, the section `engine:scripts`).
//!
//! Nothing that cannot be read is written over: a section of another version, or a record of one, goes back into the
//! file byte for byte.

use std::collections::{BTreeMap, BTreeSet};

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use protocol::PlayerKey;
use script_host::{KeptSession, NotRestored, Unkept, Unrestored};
use world_storage::Section;

use crate::scripts::Owner;

const SECTION_VERSION: u32 = 1;

/// The most names of what was not saved that one line lists, and the most definitions that failed to come back that are
/// said one by one.
const NAMES_SAID: usize = 20;
const FAILURES_SAID: usize = 5;

fn section_identifier() -> NamespacedId {
    "engine:scripts"
        .parse()
        .expect("the identifier is well formed")
}

/// The records of the sessions that are not in memory, and what of the world's section is to be left alone.
#[derive(Debug, Default)]
pub(crate) struct SavedScripts {
    records: BTreeMap<Owner, Vec<u8>>,
    /// Whether the world holds the section, so that it has to be written even with nothing in it.
    in_the_world: bool,
    /// Whether the world's section is one this build cannot read. It is then left as it is.
    unreadable_section: bool,
    /// Whose record cannot be read. It is left as it is.
    unreadable: BTreeSet<Owner>,
}

impl SavedScripts {
    /// What a world's sections hold.
    pub(crate) fn read(sections: &[Section]) -> Self {
        let identifier = section_identifier();
        let Some(section) = sections
            .iter()
            .find(|section| section.identifier == identifier)
        else {
            return Self::default();
        };
        let records = (section.version == SECTION_VERSION)
            .then(|| read_records(&section.payload).ok())
            .flatten();
        Self {
            unreadable_section: records.is_none(),
            records: records.unwrap_or_default(),
            in_the_world: true,
            unreadable: BTreeSet::new(),
        }
    }

    /// The record `owner`'s session is to begin with. The error: there is one, or may be, that cannot be read.
    pub(crate) fn record(&mut self, owner: Owner) -> Result<Option<KeptSession>, Unreadable> {
        if self.unreadable_section {
            return Err(Unreadable);
        }
        let Some(bytes) = self.records.get(&owner) else {
            return Ok(None);
        };
        match KeptSession::decode(bytes) {
            Ok(record) => Ok(Some(record)),
            Err(_) => {
                self.unreadable.insert(owner);
                Err(Unreadable)
            }
        }
    }

    /// Notes what `owner`'s session holds as it ends.
    pub(crate) fn put(&mut self, owner: Owner, record: &KeptSession) {
        if !self.unreadable.contains(&owner) {
            put(&mut self.records, owner, record);
        }
    }

    /// The section to save, with the sessions in memory as they are now. `None` when the world's own is to stay as it is,
    /// or there is nothing to say and it has none.
    pub(crate) fn section<'session>(
        &self,
        live: impl Iterator<Item = (Owner, &'session KeptSession)>,
    ) -> Option<Section> {
        if self.unreadable_section {
            return None;
        }
        let mut records = self.records.clone();
        for (owner, record) in live {
            if !self.unreadable.contains(&owner) {
                put(&mut records, owner, record);
            }
        }
        if records.is_empty() && !self.in_the_world {
            return None;
        }
        Some(Section {
            identifier: section_identifier(),
            version: SECTION_VERSION,
            payload: write_records(&records),
        })
    }
}

/// There is a record, or may be, that this build cannot read.
#[derive(Debug)]
pub(crate) struct Unreadable;

fn put(records: &mut BTreeMap<Owner, Vec<u8>>, owner: Owner, record: &KeptSession) {
    if record.is_empty() {
        records.remove(&owner);
    } else {
        records.insert(owner, record.encode());
    }
}

fn write_records(records: &BTreeMap<Owner, Vec<u8>>) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(records.len() as u64);
    for (owner, record) in records {
        match owner {
            Owner::Console => writer.write_u8(0),
            Owner::Player(key) => {
                writer.write_u8(1);
                writer.write_raw(key.bytes());
            }
        }
        writer.write_bytes(record);
    }
    writer.into_bytes()
}

fn read_records(payload: &[u8]) -> Result<BTreeMap<Owner, Vec<u8>>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let count = reader.read_count(2)?;
    let mut records = BTreeMap::new();
    for _ in 0..count {
        let owner = match reader.read_u8()? {
            0 => Owner::Console,
            1 => {
                let mut key = [0; 32];
                key.copy_from_slice(reader.read_raw(32)?);
                Owner::Player(PlayerKey::new(key))
            }
            _ => return Err(DecodeError::Invalid("an unknown owner of a script")),
        };
        if records
            .insert(owner, reader.read_bytes()?.to_vec())
            .is_some()
        {
            return Err(DecodeError::Invalid("two records of one owner of scripts"));
        }
    }
    reader.finish()?;
    Ok(records)
}

/// What is said to someone whose record cannot be read.
pub(crate) const CANNOT_BE_READ: &str = "your saved script is in a form this server cannot read: it is left as it is, \
     and nothing you define now will be saved";

/// What a session lasts until, for its owner.
fn end_of(owner: Owner) -> &'static str {
    match owner {
        Owner::Console => "the server stops",
        Owner::Player(_) => "you sign off",
    }
}

/// `` `a`, `b` and 3 more``: the first of a list of things, and how many are not said.
fn listed(things: &[String]) -> String {
    let mut said = things[..things.len().min(NAMES_SAID)].join(", ");
    if things.len() > NAMES_SAID {
        said.push_str(&format!(" and {} more", things.len() - NAMES_SAID));
    }
    said
}

/// A type as its owner knows it: the classes `commands` is made of have names of the prelude's own.
fn kind_words(kind: &str) -> &str {
    match kind {
        "_Command" | "_Group" => "command",
        other => other,
    }
}

/// The lines that tell an owner what of their record did not come back.
pub(crate) fn not_restored_lines(not_restored: &[NotRestored]) -> Vec<String> {
    let mut not_saved = Vec::new();
    let mut failed = Vec::new();
    for entry in not_restored {
        let name = &entry.name;
        match &entry.why {
            Unrestored::NotKept(Unkept::Kind(kind)) => {
                not_saved.push(format!("`{name}` ({})", kind_words(kind)));
            }
            Unrestored::NotKept(Unkept::TooLarge) => {
                not_saved.push(format!("`{name}` (too large)"));
            }
            Unrestored::Failed(message) => failed.push(format!(
                "`{name}` could not be brought back, and stays saved: {message}"
            )),
        }
    }
    let mut lines = Vec::new();
    if !not_saved.is_empty() {
        lines.push(format!("not saved from last time: {}", listed(&not_saved)));
    }
    if failed.len() > FAILURES_SAID {
        let more = failed.len() - FAILURES_SAID;
        failed.truncate(FAILURES_SAID);
        failed.push(format!("and {more} more could not be brought back"));
    }
    lines.extend(failed);
    lines
}

/// The lines that tell an owner what a run made that will not be saved.
pub(crate) fn not_saved_lines(
    owner: Owner,
    newly_too_large: &[String],
    names_newly_left_out: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    if !newly_too_large.is_empty() {
        let names: Vec<String> = newly_too_large
            .iter()
            .map(|name| format!("`{name}`"))
            .collect();
        let last = if names.len() == 1 { "lasts" } else { "last" };
        lines.push(format!(
            "too large to be saved: {} {last} only until {}",
            listed(&names),
            end_of(owner)
        ));
    }
    if names_newly_left_out {
        lines.push(format!(
            "only {} names can be saved: the others last only until {}",
            script_host::MAXIMUM_KEPT_NAMES,
            end_of(owner)
        ));
    }
    lines
}
