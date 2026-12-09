//! What of a session lasts: its plain values, and the statements that make its functions, classes and imports
//! (`docs/specs/scripting-spec.md` section 9.3, "As built (phase 6)").
//!
//! A game saves a session as a [`KeptSession`], never as the interpreter's own snapshot: loading one of those trusts
//! every byte of it, and a saved world can come from anybody. A record is read with every length and depth checked, and
//! what it holds goes back into a session the way a script would put it there: values handed in, statements run.

use std::collections::BTreeSet;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use monty_types::{
    MontyObject, ObjectRef,
    unstable::{self, MontyNode},
};
use num_bigint::BigInt;

use crate::value::{number_of, uuid_of};

/// The most names a record lists. What a session binds beyond them is counted and not kept.
pub const MAXIMUM_KEPT_NAMES: usize = 1_000;

/// How deep a value of a record may nest. The interpreter gives none deeper, so one that is was not written by it.
const MAXIMUM_KEPT_DEPTH: usize = 40;

/// The version of a record's bytes.
const RECORD_VERSION: u8 = 1;

/// A session's variables and definitions in a form that lasts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptSession {
    entries: Vec<KeptGlobal>,
    left_out: u32,
}

/// One name of a session and what is kept of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptGlobal {
    pub name: String,
    pub kept: Kept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Plain data, as it is.
    Value(KeptValue),
    /// The statement that binds the name again: a `def`, a `class` or an `import`.
    Statement(String),
    /// Nothing, so that it can be said when the session comes back.
    NotKept(Unkept),
}

/// Why nothing is kept of a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unkept {
    /// It does not fit in what a record may hold.
    TooLarge,
    /// It is of a kind that cannot be kept, by the name of its type: an object, a lambda, a thing in the game.
    Kind(String),
}

/// A plain value of a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptValue {
    None,
    Boolean(bool),
    Integer(i64),
    /// An integer wider than 64 bits, in two's complement, least byte first.
    WideInteger(Vec<u8>),
    /// The bits of a float, so that every float comes back as it was.
    Float(u64),
    Text(String),
    Bytes(Vec<u8>),
    List(Vec<KeptValue>),
    Tuple(Vec<KeptValue>),
    Set(Vec<KeptValue>),
    FrozenSet(Vec<KeptValue>),
    Dictionary(Vec<(KeptValue, KeptValue)>),
    /// A thing of the game (a player, a ship): what the game made its handle from, which names it for as long as it is
    /// there. It comes back as a handle, and what it shows is the game's to say then.
    Reference(Box<KeptReference>),
}

/// What a handle is made of: its class, which thing it is, and the attributes it carries without asking. The game makes the
/// numbers from the thing's identity (a player's key, a ship's number), never from a counter, so a reference that was saved
/// still names the same thing after a restart. It is **in saved worlds**: the numbers of a class do not change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptReference {
    pub class_name: String,
    pub class_id: u128,
    pub id: u128,
    pub carries: Vec<(String, KeptValue)>,
}

/// A name of a record that a session did not get back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotRestored {
    pub name: String,
    pub why: Unrestored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unrestored {
    /// Nothing was kept of it.
    NotKept(Unkept),
    /// What was kept could not be put back, with the last line of the error. It stays in the record.
    Failed(String),
}

impl KeptSession {
    pub fn new(entries: Vec<KeptGlobal>) -> Self {
        Self {
            entries,
            left_out: 0,
        }
    }

    pub(crate) fn with_left_out(entries: Vec<KeptGlobal>, left_out: u32) -> Self {
        Self { entries, left_out }
    }

    /// The names, in the order the session first named them, then those still waiting to come back.
    pub fn entries(&self) -> &[KeptGlobal] {
        &self.entries
    }

    /// How many names the session had beyond [`MAXIMUM_KEPT_NAMES`].
    pub fn left_out(&self) -> u32 {
        self.left_out
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.left_out == 0
    }

    /// The record as bytes, for [`KeptSession::decode`].
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_u8(RECORD_VERSION);
        writer.write_varint(u64::from(self.left_out));
        writer.write_varint(self.entries.len() as u64);
        for entry in &self.entries {
            writer.write_string(&entry.name);
            match &entry.kept {
                Kept::Value(value) => {
                    writer.write_u8(0);
                    write_value(&mut writer, value);
                }
                Kept::Statement(statement) => {
                    writer.write_u8(1);
                    writer.write_string(statement);
                }
                Kept::NotKept(Unkept::TooLarge) => writer.write_u8(2),
                Kept::NotKept(Unkept::Kind(kind)) => {
                    writer.write_u8(3);
                    writer.write_string(kind);
                }
            }
        }
        writer.into_bytes()
    }

    /// Reads a record. One of a version this build does not know is refused, so a game can keep its bytes as they are.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(bytes);
        if reader.read_u8()? != RECORD_VERSION {
            return Err(DecodeError::Invalid(
                "a script record of an unknown version",
            ));
        }
        let left_out = u32::try_from(reader.read_varint()?)
            .map_err(|_| DecodeError::Invalid("too many names left out of a script record"))?;
        let count = reader.read_count(2)?;
        let mut entries = Vec::new();
        for _ in 0..count {
            let name = reader.read_string()?.to_owned();
            let kept = match reader.read_u8()? {
                0 => Kept::Value(read_value(&mut reader, 0)?),
                1 => Kept::Statement(reader.read_string()?.to_owned()),
                2 => Kept::NotKept(Unkept::TooLarge),
                3 => Kept::NotKept(Unkept::Kind(reader.read_string()?.to_owned())),
                _ => return Err(DecodeError::Invalid("an unknown entry in a script record")),
            };
            entries.push(KeptGlobal { name, kept });
        }
        reader.finish()?;
        Ok(Self { entries, left_out })
    }
}

fn write_value(writer: &mut ByteWriter, value: &KeptValue) {
    let items = |writer: &mut ByteWriter, tag: u8, items: &[KeptValue]| {
        writer.write_u8(tag);
        writer.write_varint(items.len() as u64);
        for item in items {
            write_value(writer, item);
        }
    };
    match value {
        KeptValue::None => writer.write_u8(0),
        KeptValue::Boolean(false) => writer.write_u8(1),
        KeptValue::Boolean(true) => writer.write_u8(2),
        KeptValue::Integer(number) => {
            writer.write_u8(3);
            writer.write_signed_varint(*number);
        }
        KeptValue::WideInteger(digits) => {
            writer.write_u8(4);
            writer.write_bytes(digits);
        }
        KeptValue::Float(bits) => {
            writer.write_u8(5);
            writer.write_u64(*bits);
        }
        KeptValue::Text(text) => {
            writer.write_u8(6);
            writer.write_string(text);
        }
        KeptValue::Bytes(bytes) => {
            writer.write_u8(7);
            writer.write_bytes(bytes);
        }
        KeptValue::List(values) => items(writer, 8, values),
        KeptValue::Tuple(values) => items(writer, 9, values),
        KeptValue::Set(values) => items(writer, 10, values),
        KeptValue::FrozenSet(values) => items(writer, 11, values),
        KeptValue::Dictionary(pairs) => {
            writer.write_u8(12);
            writer.write_varint(pairs.len() as u64);
            for (key, value) in pairs {
                write_value(writer, key);
                write_value(writer, value);
            }
        }
        KeptValue::Reference(reference) => {
            writer.write_u8(13);
            writer.write_string(&reference.class_name);
            for number in [reference.class_id, reference.id] {
                writer.write_u64((number >> 64) as u64);
                writer.write_u64(number as u64);
            }
            writer.write_varint(reference.carries.len() as u64);
            for (name, value) in &reference.carries {
                writer.write_string(name);
                write_value(writer, value);
            }
        }
    }
}

fn read_value(reader: &mut ByteReader<'_>, depth: usize) -> Result<KeptValue, DecodeError> {
    if depth > MAXIMUM_KEPT_DEPTH {
        return Err(DecodeError::Invalid(
            "a value of a script record nests too deep",
        ));
    }
    let tag = reader.read_u8()?;
    Ok(match tag {
        0 => KeptValue::None,
        1 => KeptValue::Boolean(false),
        2 => KeptValue::Boolean(true),
        3 => KeptValue::Integer(reader.read_signed_varint()?),
        4 => KeptValue::WideInteger(reader.read_bytes()?.to_vec()),
        5 => KeptValue::Float(reader.read_u64()?),
        6 => KeptValue::Text(reader.read_string()?.to_owned()),
        7 => KeptValue::Bytes(reader.read_bytes()?.to_vec()),
        8..=11 => {
            let count = reader.read_count(1)?;
            let mut items = Vec::new();
            for _ in 0..count {
                items.push(read_value(reader, depth + 1)?);
            }
            match tag {
                8 => KeptValue::List(items),
                9 => KeptValue::Tuple(items),
                10 => KeptValue::Set(items),
                _ => KeptValue::FrozenSet(items),
            }
        }
        12 => {
            let count = reader.read_count(2)?;
            let mut pairs = Vec::new();
            for _ in 0..count {
                let key = read_value(reader, depth + 1)?;
                pairs.push((key, read_value(reader, depth + 1)?));
            }
            KeptValue::Dictionary(pairs)
        }
        13 => {
            let class_name = reader.read_string()?.to_owned();
            let mut numbers = [0_u128; 2];
            for number in &mut numbers {
                let high = u128::from(reader.read_u64()?);
                *number = (high << 64) | u128::from(reader.read_u64()?);
            }
            let count = reader.read_count(2)?;
            let mut carries = Vec::new();
            for _ in 0..count {
                let name = reader.read_string()?.to_owned();
                carries.push((name, read_value(reader, depth + 1)?));
            }
            KeptValue::Reference(Box::new(KeptReference {
                class_name,
                class_id: numbers[0],
                id: numbers[1],
                carries,
            }))
        }
        _ => return Err(DecodeError::Invalid("an unknown value in a script record")),
    })
}

/// What one value counts for in a limit on how much is kept or copied, besides the bytes of a text.
pub(crate) const VALUE_ROOM: usize = 16;

impl KeptValue {
    /// What the value counts for in a limit: 16 bytes for it and for each value in it, and the bytes of its texts, as the
    /// limit on a session's record counts.
    pub fn room(&self) -> usize {
        let own = match self {
            Self::None | Self::Boolean(_) | Self::Integer(_) | Self::Float(_) => 0,
            Self::WideInteger(bytes) | Self::Bytes(bytes) => bytes.len(),
            Self::Text(text) => text.len(),
            Self::List(items) | Self::Tuple(items) | Self::Set(items) | Self::FrozenSet(items) => {
                items.iter().map(Self::room).sum()
            }
            Self::Dictionary(pairs) => pairs
                .iter()
                .map(|(key, value)| key.room() + value.room())
                .sum(),
            Self::Reference(reference) => {
                reference.class_name.len()
                    + reference
                        .carries
                        .iter()
                        .map(|(name, value)| name.len() + value.room())
                        .sum::<usize>()
            }
        };
        VALUE_ROOM + own
    }

    /// Writes the value as a record holds one, for [`KeptValue::read`].
    pub fn write(&self, writer: &mut ByteWriter) {
        write_value(writer, self);
    }

    /// Reads a value, with every length and depth checked.
    pub fn read(reader: &mut ByteReader<'_>) -> Result<Self, DecodeError> {
        read_value(reader, 0)
    }

    /// Plain data as the interpreter gives it, and handles of the classes in `references`. `None` for anything else.
    pub(crate) fn from_monty(value: ObjectRef<'_>, references: &BTreeSet<u128>) -> Option<Self> {
        let items = |ids: &[_]| {
            ids.iter()
                .map(|&id| Self::from_monty(unstable::child(value, id), references))
                .collect::<Option<Vec<_>>>()
        };
        Some(match unstable::node(value) {
            MontyNode::None => Self::None,
            MontyNode::Bool(value) => Self::Boolean(*value),
            MontyNode::Int(number) => Self::Integer(*number),
            MontyNode::BigInt(number) => Self::WideInteger(number.to_signed_bytes_le()),
            MontyNode::Float(number) => Self::Float(number.to_bits()),
            MontyNode::String(text) => Self::Text(text.clone()),
            MontyNode::Bytes(bytes) => Self::Bytes(bytes.clone()),
            MontyNode::List(ids) => Self::List(items(ids)?),
            MontyNode::Tuple(ids) => Self::Tuple(items(ids)?),
            MontyNode::Set(ids) => Self::Set(items(ids)?),
            MontyNode::FrozenSet(ids) => Self::FrozenSet(items(ids)?),
            MontyNode::Dict(pairs) => Self::Dictionary(
                pairs
                    .iter()
                    .map(|&(key, held)| {
                        Some((
                            Self::from_monty(unstable::child(value, key), references)?,
                            Self::from_monty(unstable::child(value, held), references)?,
                        ))
                    })
                    .collect::<Option<Vec<_>>>()?,
            ),
            MontyNode::ClassInstance {
                class_type,
                instance_id,
                attrs,
            } => {
                let MontyNode::ClassType(class) =
                    unstable::node(unstable::child(value, *class_type))
                else {
                    return None;
                };
                let class_id = number_of(class.id);
                if !class.host_defined || !references.contains(&class_id) {
                    return None;
                }
                let mut carries = Vec::with_capacity(attrs.len());
                for &(name, held) in attrs {
                    carries.push((
                        unstable::child(value, name).as_str()?.to_owned(),
                        Self::from_monty(unstable::child(value, held), references)?,
                    ));
                }
                Self::Reference(Box::new(KeptReference {
                    class_name: class.name.clone(),
                    class_id,
                    id: number_of(*instance_id),
                    carries,
                }))
            }
            _ => return None,
        })
    }

    pub(crate) fn to_monty(&self) -> MontyObject {
        match self {
            Self::None => MontyObject::none(),
            Self::Boolean(value) => MontyObject::bool(*value),
            Self::Integer(number) => MontyObject::int(*number),
            Self::WideInteger(digits) => MontyObject::bigint(BigInt::from_signed_bytes_le(digits)),
            Self::Float(bits) => MontyObject::float(f64::from_bits(*bits)),
            Self::Text(text) => MontyObject::string(text.as_str()),
            Self::Bytes(bytes) => MontyObject::bytes(bytes.as_slice()),
            Self::List(items) => MontyObject::list(items.iter().map(Self::to_monty)),
            Self::Tuple(items) => MontyObject::tuple(items.iter().map(Self::to_monty)),
            Self::Set(items) => MontyObject::set(items.iter().map(Self::to_monty)),
            Self::FrozenSet(items) => MontyObject::frozenset(items.iter().map(Self::to_monty)),
            Self::Dictionary(pairs) => MontyObject::dict(
                pairs
                    .iter()
                    .map(|(key, value)| (key.to_monty(), value.to_monty())),
            ),
            Self::Reference(reference) => MontyObject::class_instance(
                MontyObject::class_type(
                    reference.class_name.as_str(),
                    uuid_of(reference.class_id),
                    true,
                    false,
                    [],
                ),
                uuid_of(reference.id),
                reference
                    .carries
                    .iter()
                    .map(|(name, value)| (MontyObject::string(name.as_str()), value.to_monty())),
            ),
        }
    }
}
