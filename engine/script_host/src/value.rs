//! The values that cross between a script and the game: plain data, and handles to things in the game.

use std::collections::BTreeSet;

use monty_types::{
    CallArgs, MontyObject, MontyUuid,
    unstable::{self, MontyNode},
};

use crate::kept::{KeptReference, KeptValue, VALUE_ROOM};

/// How many levels of list and tuple a value may nest, going either way. Deeper than this is refused rather than walked,
/// so a script cannot make the game recurse.
pub const MAXIMUM_VALUE_DEPTH: usize = 16;

/// How deep plain data given to a function that takes data may nest ([`ScriptValue::Data`]): as deep as a session's
/// record gives a value.
pub const MAXIMUM_DATA_DEPTH: usize = 32;

/// How many values one crossing may copy out of the interpreter: a value and everything in it, or the arguments of a call
/// together. A script can make a list that holds one list over and over for a handful of steps, and copying it out builds
/// every repetition, so without a bound a few lines take all of the server's memory.
pub const MAXIMUM_VALUE_ITEMS: usize = 10_000;

/// How many bytes of text one crossing may copy out of the interpreter, for the same reason.
pub const MAXIMUM_VALUE_TEXT_BYTES: usize = 1024 * 1024;

/// What is left of what one crossing may copy.
pub(crate) struct Allowance {
    items: usize,
    text_bytes: usize,
}

impl Default for Allowance {
    fn default() -> Self {
        Self {
            items: MAXIMUM_VALUE_ITEMS,
            text_bytes: MAXIMUM_VALUE_TEXT_BYTES,
        }
    }
}

impl Allowance {
    fn item(&mut self) -> Result<(), Refusal> {
        self.items = self.items.checked_sub(1).ok_or(Refusal::TooLarge)?;
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<String, Refusal> {
        self.bytes(text.len())?;
        Ok(text.to_owned())
    }

    fn bytes(&mut self, length: usize) -> Result<(), Refusal> {
        self.text_bytes = self
            .text_bytes
            .checked_sub(length)
            .ok_or(Refusal::TooLarge)?;
        Ok(())
    }
}

/// Which thing in the game an object stands for. The game makes it from the thing's identity (a player's key, a ship's
/// number), never from a counter, so an object a script kept still names the same thing later, even after a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub u128);

/// A kind of game object, such as `Player`. The name is what a script sees as its type; the id tells two classes apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptClass {
    pub name: String,
    pub id: u128,
}

impl ScriptClass {
    pub fn new(name: &str, id: u128) -> Self {
        Self {
            name: name.to_owned(),
            id,
        }
    }
}

/// A handle to a thing in the game. A script asks it for attributes and the game answers at that moment, so nothing a handle
/// shows is ever out of date, and a script cannot change the game through one (assignment is refused).
///
/// `fixed` is what the handle shows without asking, and it is what a script compares: two handles are equal when their class
/// and every fixed attribute are equal. **So a handle must carry its identity (a player's `key`) and nothing that can
/// change**, or two different players compare equal (measured on the interpreter, `scripting-data-review.md` section 1).
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptObject {
    pub class: ScriptClass,
    pub id: ObjectId,
    pub fixed: Vec<(String, ScriptValue)>,
}

/// A value a script and the game hand to each other. Only plain data and handles: no function, no class, and mappings
/// and sets only as [`ScriptValue::Data`].
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptValue {
    None,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    List(Vec<ScriptValue>),
    Tuple(Vec<ScriptValue>),
    Object(ScriptObject),
    /// Plain data of every kind a session's record keeps. A function the session gives data to
    /// ([`crate::ScriptSession::giving_data_to`]) gets all its arguments so, and the game may answer anything with it.
    Data(KeptValue),
    /// The object the session's prelude made and offers under this name ([`crate::ScriptSession::offering`]). Only the
    /// game answers with it, and only as the whole answer.
    Offered(String),
}

impl ScriptValue {
    pub fn text(text: &str) -> Self {
        Self::Text(text.to_owned())
    }

    /// What handing the value to a script counts for in [`crate::ScriptLimits::copied_bytes_per_run`].
    pub(crate) fn room(&self) -> usize {
        let own = match self {
            Self::None | Self::Boolean(_) | Self::Integer(_) | Self::Float(_) => 0,
            // (the object offered is in the session already)
            Self::Offered(_) => 0,
            Self::Text(text) => text.len(),
            Self::List(items) | Self::Tuple(items) => items.iter().map(Self::room).sum(),
            Self::Object(object) => {
                let fixed = object.fixed.iter();
                object.class.name.len()
                    + fixed
                        .map(|(name, value)| name.len() + value.room())
                        .sum::<usize>()
            }
            Self::Data(data) => return data.room(),
        };
        VALUE_ROOM + own
    }

    pub(crate) fn to_monty(&self) -> MontyObject {
        match self {
            Self::None => MontyObject::none(),
            Self::Boolean(value) => MontyObject::bool(*value),
            Self::Integer(value) => MontyObject::int(*value),
            Self::Float(value) => MontyObject::float(*value),
            Self::Text(value) => MontyObject::string(value.as_str()),
            Self::List(items) => MontyObject::list(items.iter().map(Self::to_monty)),
            Self::Tuple(items) => MontyObject::tuple(items.iter().map(Self::to_monty)),
            Self::Object(object) => {
                let class_type = MontyObject::class_type(
                    object.class.name.as_str(),
                    uuid_of(object.class.id),
                    true,
                    false,
                    [],
                );
                MontyObject::class_instance(
                    class_type,
                    uuid_of(object.id.0),
                    object.fixed.iter().map(|(name, value)| {
                        (MontyObject::string(name.as_str()), value.to_monty())
                    }),
                )
            }
            Self::Data(data) => data.to_monty(),
            // (inside another value there is no session to take it from)
            Self::Offered(_) => MontyObject::none(),
        }
    }
}

/// The interpreter's name for an id the game made. The bytes are the number, big end first, so the two directions agree.
pub(crate) fn uuid_of(id: u128) -> MontyUuid {
    MontyUuid::from_bytes(id.to_be_bytes())
}

/// The number the game made, from the interpreter's name for it.
pub(crate) fn number_of(uuid: MontyUuid) -> u128 {
    u128::from_be_bytes(*uuid.as_bytes())
}

/// The id the game made, from the interpreter's name for it.
pub(crate) fn id_of(uuid: MontyUuid) -> ObjectId {
    ObjectId(number_of(uuid))
}

/// What the arguments of a call count for in [`crate::ScriptLimits::copied_bytes_per_run`], by what the interpreter
/// wrote out to hand them over: 16 for each argument and for each place in a collection among them, and the bytes of each
/// text. For values that hold nothing twice this is [`KeptValue::room`]. A collection held in several places is written,
/// and so counted, once.
pub(crate) fn arguments_room(arguments: &CallArgs) -> usize {
    let (graph, positional, keywords) = unstable::call_args_parts(arguments);
    let mut places = positional.len() + 2 * keywords.len();
    let mut bytes = 0;
    for node in graph.nodes() {
        node.for_each_child(|_| places += 1);
        bytes += match node {
            MontyNode::String(text) | MontyNode::Repr(text) | MontyNode::Cycle(text) => text.len(),
            MontyNode::Bytes(held) => held.len(),
            MontyNode::BigInt(number) => {
                usize::try_from(number.bits() / 8 + 1).unwrap_or(usize::MAX)
            }
            MontyNode::ClassType(class) => class.name.len(),
            _ => 0,
        };
    }
    places.saturating_mul(VALUE_ROOM).saturating_add(bytes)
}

/// Why a value from a script could not be taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The value has a type the game does not accept (a function, a dictionary, ...).
    Type(String),
    /// Values nest deeper than this.
    TooDeep(usize),
    /// More than [`MAXIMUM_VALUE_ITEMS`] values or [`MAXIMUM_VALUE_TEXT_BYTES`] of text.
    TooLarge,
}

impl Refusal {
    pub(crate) fn message(&self) -> String {
        match self {
            // (all the interpreter says of a function, a module or a value that holds itself)
            Self::Type(name) if name == "repr" || name == "cycle" => {
                "a function, a module or a value that holds itself cannot be given to the game"
                    .to_owned()
            }
            Self::Type(name) => format!("a value of type '{name}' cannot be given to the game"),
            Self::TooDeep(deepest) => format!("a value nests more than {deepest} levels deep"),
            Self::TooLarge => format!(
                "a value is too large to give to the game (more than {MAXIMUM_VALUE_ITEMS} items or \
                 {MAXIMUM_VALUE_TEXT_BYTES} bytes of text)"
            ),
        }
    }
}

/// A value out of the interpreter. `allowance` is what the whole crossing may still copy.
pub(crate) fn from_monty(
    value: monty_types::ObjectRef<'_>,
    depth: usize,
    allowance: &mut Allowance,
) -> Result<ScriptValue, Refusal> {
    if depth > MAXIMUM_VALUE_DEPTH {
        return Err(Refusal::TooDeep(MAXIMUM_VALUE_DEPTH));
    }
    allowance.item()?;
    match value.type_name() {
        "NoneType" => Ok(ScriptValue::None),
        "bool" => Ok(ScriptValue::Boolean(value.as_bool().unwrap_or(false))),
        "int" => value
            .as_int()
            .map(ScriptValue::Integer)
            .ok_or_else(|| Refusal::Type("int too large".to_owned())),
        "float" => Ok(ScriptValue::Float(value.as_float().unwrap_or(f64::NAN))),
        "str" => Ok(ScriptValue::Text(
            allowance.text(value.as_str().unwrap_or_default())?,
        )),
        "list" | "tuple" => {
            let items = value.items().unwrap_or_default();
            let mut converted = Vec::new();
            for item in items {
                converted.push(from_monty(item, depth + 1, allowance)?);
            }
            Ok(if value.type_name() == "list" {
                ScriptValue::List(converted)
            } else {
                ScriptValue::Tuple(converted)
            })
        }
        other => handle_from_monty(value, depth, allowance)?
            .ok_or_else(|| Refusal::Type(other.to_owned())),
    }
}

/// Plain data out of the interpreter for a function that takes data, copied within `allowance`.
pub(crate) fn data_from_monty(
    value: monty_types::ObjectRef<'_>,
    depth: usize,
    allowance: &mut Allowance,
    references: &BTreeSet<u128>,
) -> Result<KeptValue, Refusal> {
    if depth > MAXIMUM_DATA_DEPTH {
        return Err(Refusal::TooDeep(MAXIMUM_DATA_DEPTH));
    }
    allowance.item()?;
    let within = |ids: &[_], allowance: &mut Allowance| {
        ids.iter()
            .map(|&id| {
                data_from_monty(unstable::child(value, id), depth + 1, allowance, references)
            })
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match unstable::node(value) {
        MontyNode::None => KeptValue::None,
        MontyNode::Bool(value) => KeptValue::Boolean(*value),
        MontyNode::Int(number) => KeptValue::Integer(*number),
        MontyNode::BigInt(number) => {
            let digits = number.to_signed_bytes_le();
            allowance.bytes(digits.len())?;
            KeptValue::WideInteger(digits)
        }
        MontyNode::Float(number) => KeptValue::Float(number.to_bits()),
        MontyNode::String(text) => KeptValue::Text(allowance.text(text)?),
        MontyNode::Bytes(bytes) => {
            allowance.bytes(bytes.len())?;
            KeptValue::Bytes(bytes.clone())
        }
        MontyNode::List(ids) => KeptValue::List(within(ids, allowance)?),
        MontyNode::Tuple(ids) => KeptValue::Tuple(within(ids, allowance)?),
        MontyNode::Set(ids) => KeptValue::Set(within(ids, allowance)?),
        MontyNode::FrozenSet(ids) => KeptValue::FrozenSet(within(ids, allowance)?),
        MontyNode::Dict(pairs) => KeptValue::Dictionary(
            pairs
                .iter()
                .map(|&(key, held)| {
                    Ok((
                        data_from_monty(
                            unstable::child(value, key),
                            depth + 1,
                            allowance,
                            references,
                        )?,
                        data_from_monty(
                            unstable::child(value, held),
                            depth + 1,
                            allowance,
                            references,
                        )?,
                    ))
                })
                .collect::<Result<Vec<_>, Refusal>>()?,
        ),
        MontyNode::ClassInstance { .. } => match handle_from_monty(value, depth, allowance)? {
            Some(ScriptValue::Object(object)) if references.contains(&object.class.id) => {
                KeptValue::Reference(Box::new(KeptReference {
                    class_name: object.class.name,
                    class_id: object.class.id,
                    id: object.id.0,
                    carries: object
                        .fixed
                        .iter()
                        .map(|(name, value)| {
                            kept_from_script_value(value).map(|kept| (name.clone(), kept))
                        })
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(|| Refusal::Type(value.type_name().to_owned()))?,
                }))
            }
            _ => return Err(Refusal::Type(value.type_name().to_owned())),
        },
        _ => return Err(Refusal::Type(value.type_name().to_owned())),
    })
}

/// What a handle carries, as a record keeps it: plain data only.
fn kept_from_script_value(value: &ScriptValue) -> Option<KeptValue> {
    Some(match value {
        ScriptValue::None => KeptValue::None,
        ScriptValue::Boolean(value) => KeptValue::Boolean(*value),
        ScriptValue::Integer(value) => KeptValue::Integer(*value),
        ScriptValue::Float(value) => KeptValue::Float(value.to_bits()),
        ScriptValue::Text(value) => KeptValue::Text(value.clone()),
        ScriptValue::List(items) => KeptValue::List(
            items
                .iter()
                .map(kept_from_script_value)
                .collect::<Option<Vec<_>>>()?,
        ),
        ScriptValue::Tuple(items) => KeptValue::Tuple(
            items
                .iter()
                .map(kept_from_script_value)
                .collect::<Option<Vec<_>>>()?,
        ),
        ScriptValue::Data(data) => data.clone(),
        ScriptValue::Object(_) | ScriptValue::Offered(_) => return None,
    })
}

/// A handle the game made, given back by the script: it arrives as it was made. `None` for anything else, an object of a
/// class of the script's own among them, whatever that class is called: the interpreter says which classes are the host's.
fn handle_from_monty(
    value: monty_types::ObjectRef<'_>,
    depth: usize,
    allowance: &mut Allowance,
) -> Result<Option<ScriptValue>, Refusal> {
    let MontyNode::ClassInstance {
        class_type,
        instance_id,
        attrs,
    } = unstable::node(value)
    else {
        return Ok(None);
    };
    let MontyNode::ClassType(class) = unstable::node(unstable::child(value, *class_type)) else {
        return Ok(None);
    };
    if !class.host_defined {
        return Ok(None);
    }
    let mut fixed = Vec::with_capacity(attrs.len());
    for &(name, attribute) in attrs {
        let name = allowance.text(unstable::child(value, name).as_str().unwrap_or_default())?;
        fixed.push((
            name,
            from_monty(unstable::child(value, attribute), depth + 1, allowance)?,
        ));
    }
    Ok(Some(ScriptValue::Object(ScriptObject {
        class: ScriptClass {
            name: class.name.clone(),
            id: id_of(class.id).0,
        },
        id: id_of(*instance_id),
        fixed,
    })))
}
