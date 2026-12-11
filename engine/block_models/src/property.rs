//! Properties of blocks: values, by namespaced key, that plugins declare and block definitions set.
//!
//! A key is declared once ([`PropertyDeclaration`], usually made from a typed [`PropertyKey`]) with a
//! kind, a default and a doc line. A [`crate::BlockDefinition`] sets the keys it cares about, for every
//! state of the block and, if it wants, differently for some states. [`crate::BlockTable`] turns them into
//! one column per key, so that a rule that has resolved a [`PropertyHandle`] reads a block and state's value
//! as an array index.
//!
//! Kinds are bool and integers with a range: nothing a rule reads is a float, which keeps the simulation
//! bit-identical, and every definition has one canonical form.

use std::collections::BTreeMap;
use std::marker::PhantomData;

use namespaced_id::NamespacedId;

mod sealed {
    pub trait Sealed {}
}

/// What values a property can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    Bool,
    /// Whole numbers from `minimum` to `maximum`.
    Integer {
        minimum: i64,
        maximum: i64,
    },
    /// A face of the block, or none: 0 for none, else 1 plus the face's index (see [`engine::face_code`]). Data may write the word for it
    /// (`"up"`, see [`engine::FACE_WORDS`]) as well as the number.
    Face,
}

impl PropertyKind {
    fn contains(self, value: i64) -> bool {
        match self {
            Self::Bool => value == 0 || value == 1,
            Self::Integer { minimum, maximum } => (minimum..=maximum).contains(&value),
            Self::Face => (0..=6).contains(&value),
        }
    }
}

/// A Rust type a property can be read as.
pub trait PropertyType: Copy + sealed::Sealed + 'static {
    const KIND: PropertyKind;
    fn to_value(self) -> i64;
    fn from_value(value: i64) -> Self;
}

impl sealed::Sealed for bool {}
impl PropertyType for bool {
    const KIND: PropertyKind = PropertyKind::Bool;
    fn to_value(self) -> i64 {
        i64::from(self)
    }
    fn from_value(value: i64) -> Self {
        value != 0
    }
}

macro_rules! integer_property_type {
    ($($type:ty),*) => {$(
        impl sealed::Sealed for $type {}
        impl PropertyType for $type {
            const KIND: PropertyKind = PropertyKind::Integer {
                minimum: <$type>::MIN as i64,
                maximum: <$type>::MAX as i64,
            };
            fn to_value(self) -> i64 {
                i64::from(self)
            }
            fn from_value(value: i64) -> Self {
                value as $type
            }
        }
    )*};
}

integer_property_type!(u8, u16, u32, i32);

/// A property's name, type and default, as a constant a plugin can export and rules can read by.
#[derive(Clone, Copy, Debug)]
pub struct PropertyKey<T: PropertyType> {
    id: &'static str,
    default: T,
    doc: &'static str,
    kind: PropertyKind,
}

impl PropertyKey<u8> {
    /// A key called `id` whose value is a face of the block or none (see [`PropertyKind::Face`]); it is read as the face's code.
    pub const fn face(id: &'static str, doc: &'static str) -> Self {
        Self {
            id,
            default: 0,
            doc,
            kind: PropertyKind::Face,
        }
    }
}

impl<T: PropertyType> PropertyKey<T> {
    /// A key called `id` (such as `base_blocks:emission`) whose value is `default` where a block does
    /// not say.
    pub const fn new(id: &'static str, default: T, doc: &'static str) -> Self {
        Self {
            id,
            default,
            doc,
            kind: T::KIND,
        }
    }

    /// What values the key takes.
    pub fn kind(&self) -> PropertyKind {
        self.kind
    }

    pub fn id(&self) -> &'static str {
        self.id
    }

    pub fn default_value(&self) -> T {
        self.default
    }

    /// The declaration that makes this key exist in a schema. Panics if the key's name is not a valid
    /// identifier (a mistake in the plugin's constant).
    pub fn declaration(&self) -> PropertyDeclaration {
        PropertyDeclaration {
            id: self
                .id
                .parse()
                .unwrap_or_else(|error| panic!("{:?} is not a property name: {error}", self.id)),
            kind: self.kind,
            default: self.default.to_value(),
            doc: self.doc.to_owned(),
        }
    }
}

/// A declared property: what a key means and what values it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyDeclaration {
    pub id: NamespacedId,
    pub kind: PropertyKind,
    pub default: i64,
    pub doc: String,
}

/// The engine's own properties: the ones the engine itself reads, so that every game has them.
pub mod engine {
    use voxel_space::FaceDirection;

    use super::PropertyKey;

    /// What a property that names a face holds: 0 for no face, else 1 plus the face's index (west 1, east 2, down 3, up 4, north 5, south 6),
    /// with east along +x, up along +y and north along -z.
    pub fn face_code(face: Option<FaceDirection>) -> u8 {
        face.map_or(0, |face| face.index() + 1)
    }

    /// The face a code names: `None` for 0, and for a number that is no face.
    pub fn face_from_code(code: u8) -> Option<FaceDirection> {
        code.checked_sub(1).and_then(FaceDirection::from_index)
    }

    /// The word for a face.
    pub fn face_name(face: FaceDirection) -> &'static str {
        ["west", "east", "down", "up", "north", "south"][usize::from(face.index())]
    }

    /// The words data may write for a face property, in the order of the codes: `"none"` is 0 and each face's word is its code.
    pub const FACE_WORDS: [&str; 7] = ["none", "west", "east", "down", "up", "north", "south"];

    /// The code a word stands for, if it is one of [`FACE_WORDS`].
    pub fn face_code_from_word(word: &str) -> Option<u8> {
        FACE_WORDS
            .iter()
            .position(|candidate| *candidate == word)
            .map(|position| position as u8)
    }

    /// The front of a block that has one, in each state, as it is made (a face code, 0 for none): a block with a front is turned, when a player places
    /// it, to face the player, as a piston does.
    pub const FRONT_FACE: PropertyKey<u8> = PropertyKey::face(
        "engine:front_face",
        "the front of the block as it is made, 0 for a block with none, else 1 plus the face's index (west 1, east 2, down 3, up 4, north 5, south 6)",
    );

    /// One end of the line a block is symmetrical about, in each state, as it is made (a face code, 0 for none): a block with such a line is turned, when a
    /// player places it, so that the line runs along the face it is placed against, as a log is.
    pub const AXIS_FACE: PropertyKey<u8> = PropertyKey::face(
        "engine:axis_face",
        "one end of the line the block is symmetrical about as it is made, 0 for none, else 1 plus the face's index (west 1, east 2, down 3, up 4, north 5, south 6)",
    );

    /// Which face of a block, in each state, is its docking face: the face a ship docks by (a face code, 0 for a block that is not a docking
    /// port). A face that looks one way in a state looks the way the grid is turned to when the block's grid is, so a docking port is turned
    /// with its ship (see `BlockTable`, which turns a state with its ship).
    pub const DOCKING_FACE: PropertyKey<u8> = PropertyKey::face(
        "engine:docking_face",
        "the face of the block that docks with another ship's: 0 for a block that is not a docking port, else 1 plus the face's index (west 1, east 2, down 3, up 4, north 5, south 6)",
    );

    /// Which face of a block, in each state, is the end of a joint: the face another ship's joint end couples to (a face code, 0 for a block that is not a joint). It is a
    /// property of its own and not the docking face, so that a joint is never taken for a docking port and a port never for a joint (a block may have both). Turned with its ship, like the
    /// docking face.
    pub const JOINT_FACE: PropertyKey<u8> = PropertyKey::face(
        "engine:joint_face",
        "the face of the block that couples to another ship's joint end: 0 for a block that is not a joint, else 1 plus the face's index (west 1, east 2, down 3, up 4, north 5, south 6)",
    );

    /// Which face of a block that is the end of a joint is one end of the line the joint turns about (a face code, 0 for a joint that is a ball). The line runs through the middle of
    /// the joint's end face. **Across the way the end looks it is a hinge's** (the two cars bend about it), **along it an axle's** (they spin about their own length); either way two such ends
    /// coupled turn about that line and about nothing else. A property of its own, so that a joint end is a ball unless a block says otherwise. Turned with the voxel, like the joint face.
    pub const JOINT_LINE_FACE: PropertyKey<u8> = PropertyKey::face(
        "engine:joint_line_face",
        "one end of the line the joint turns about (across the way its end looks a hinge, along it an axle): 0 for a joint that is a ball, else 1 plus the face's index (west 1, east 2, down 3, up 4, north 5, south 6)",
    );

    /// A block's mass for a body made of it, in kilograms a voxel: ships are as heavy as their blocks.
    pub const DENSITY: PropertyKey<u32> = PropertyKey::new(
        "engine:density",
        1000,
        "mass of the block in kilograms a voxel, for bodies made of blocks",
    );

    /// The coefficient of friction of a block's faces, in thousandths. 600, the default, is no friction of its own: the block rubs as blocks and ground always have (a body's
    /// 0.6, terrain's 0.5). See `Surface` in the `physics` crate for what two faces rub with.
    pub const FRICTION: PropertyKey<u16> = PropertyKey::new(
        "engine:friction",
        600,
        "coefficient of friction of the block's faces in thousandths; 600 is no friction of its own",
    );

    /// The restitution of a block's faces, in thousandths: the part of the speed of a hit that a body leaves with. 0, the default, is none; 1,000 is all, and more is taken as 1,000.
    /// The greater of the two sides' counts, so that a block that bounces bounces on anything. See `Surface` in the `physics` crate.
    pub const RESTITUTION: PropertyKey<u16> = PropertyKey::new(
        "engine:restitution",
        0,
        "restitution of the block's faces in thousandths: the part of the speed of a hit that a body leaves with; 0 is none, 1000 is all",
    );

    /// How far a block can be pushed in before it is solid, in thousandths of a block, and more than 900 is taken as 900. 0, the default, is a block that does not give way.
    /// The three that follow say how it gives way. See `Squish` in the `physics` crate.
    pub const SQUISH_DEPTH: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_depth",
        0,
        "how far the block can be pushed in before it is solid, in thousandths of a block, at most 900; 0 is a block that does not give way",
    );

    /// How far one face of a squishy block sinks under a load of 10,000 newtons (a block of water resting on it where things fall at 10), in thousandths of a block: smaller is
    /// firmer. Twice the load sinks twice as far, until the block's depth.
    pub const SQUISH_SAG: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_sag",
        130,
        "how far one face of a squishy block sinks under 10,000 newtons, in thousandths of a block: smaller is firmer",
    );

    /// How fast a bounce on a squishy block dies, in thousandths of critical damping.
    pub const SQUISH_DAMPING: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_damping",
        500,
        "how fast a bounce on a squishy block dies, in thousandths of critical damping: at 80 things wobble for seconds, at 1500 not at all",
    );

    /// How fast rocking on a squishy block dies, in thousandths of critical damping. 0, the default, is the same as its bouncing.
    pub const SQUISH_TILT_DAMPING: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_tilt_damping",
        0,
        "how fast rocking on a squishy block dies, in thousandths of critical damping; 0 is the same as squish_damping",
    );

    /// How many times slower a squishy block comes back out than it went in, in thousandths (8,000 is eight times): it damps the way out that many times as hard, as memory foam does.
    /// 0, the default, and anything up to 1,000 are no slower.
    pub const SQUISH_SLOW_RETURN: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_slow_return",
        0,
        "how many times slower a squishy block comes back out than it went in, in thousandths: 8000 is eight times; 0 is no slower",
    );

    /// How deep, in thousandths of a block, a squishy block is twice as stiff as at its surface: it firms as the square of the depth over this, so that the deeper a thing sinks the
    /// harder it is stopped. 0, the default, is as stiff at every depth. Its sag is the sag at the surface.
    pub const SQUISH_FIRMING: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_firming",
        0,
        "the depth in thousandths of a block at which a squishy block is twice as stiff as at its surface; 0 is as stiff at every depth",
    );

    /// The most one face of a squishy block pushes back with, in thousandths of the standard load of its sag (10 kilonewtons): the block crumples under more, and a hit that goes
    /// no deeper than the block cannot be pushed back harder than this. 0, the default, is no limit.
    pub const SQUISH_CRUMPLE: PropertyKey<u16> = PropertyKey::new(
        "engine:squish_crumple",
        0,
        "the most one face of a squishy block pushes back with, in thousandths of 10 kilonewtons; 0 is no limit",
    );

    /// How much force one face of a block takes before it breaks, in kilonewtons (thousands of voxel masses times voxels a second a second), a hit counting its momentum over one
    /// tick. 0, the default, is a block that force never breaks. See `physics`, `bodies/breaking.rs`.
    pub const STRENGTH: PropertyKey<u32> = PropertyKey::new(
        "engine:strength",
        0,
        "the force one face of the block takes before it breaks, in kilonewtons, a hit counting its momentum over one tick; 0 is a block that force never breaks",
    );

    /// Whether the block can be placed on a ship or any other moving grid. The one thing a mod author
    /// sets for airships.
    pub const PLACEABLE_ON_MOVING_GRIDS: PropertyKey<bool> = PropertyKey::new(
        "engine:placeable_on_moving_grids",
        true,
        "whether the block can be placed on a grid that moves",
    );
}

/// Why properties cannot be used as asked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PropertyError {
    #[error("the property {0} is declared twice")]
    Redeclared(NamespacedId),
    #[error("the property {0} is not declared")]
    Undeclared(NamespacedId),
    #[error("the property {key} is {value}, outside what it takes ({minimum} to {maximum})")]
    OutOfRange {
        key: NamespacedId,
        value: i64,
        minimum: i64,
        maximum: i64,
    },
    #[error("the property {key} is declared as {declared:?} and was asked for as {asked:?}")]
    WrongKind {
        key: NamespacedId,
        declared: PropertyKind,
        asked: PropertyKind,
    },
    #[error(
        "the property {key} is set for state {state} of block {block}, which has {states} states"
    )]
    NoSuchState {
        key: NamespacedId,
        block: u32,
        state: u32,
        states: u32,
    },
}

/// The properties that exist: the engine's, and what a game's plugins declare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertySchema {
    declared: BTreeMap<NamespacedId, PropertyDeclaration>,
}

impl Default for PropertySchema {
    fn default() -> Self {
        Self::new()
    }
}

impl PropertySchema {
    /// A schema with the engine's properties and no others.
    pub fn new() -> Self {
        let mut schema = Self::empty();
        for declaration in [
            engine::DENSITY.declaration(),
            engine::FRICTION.declaration(),
            engine::PLACEABLE_ON_MOVING_GRIDS.declaration(),
            engine::RESTITUTION.declaration(),
            engine::SQUISH_DEPTH.declaration(),
            engine::SQUISH_SAG.declaration(),
            engine::SQUISH_DAMPING.declaration(),
            engine::SQUISH_TILT_DAMPING.declaration(),
            engine::SQUISH_SLOW_RETURN.declaration(),
            engine::SQUISH_FIRMING.declaration(),
            engine::SQUISH_CRUMPLE.declaration(),
            engine::STRENGTH.declaration(),
            engine::DOCKING_FACE.declaration(),
            engine::JOINT_FACE.declaration(),
            engine::JOINT_LINE_FACE.declaration(),
            engine::FRONT_FACE.declaration(),
            engine::AXIS_FACE.declaration(),
        ] {
            schema
                .declare(declaration)
                .expect("the engine's properties are distinct");
        }
        schema
    }

    /// A schema with no properties at all, not even the engine's: what a decoded one starts as.
    pub(crate) fn empty() -> Self {
        Self {
            declared: BTreeMap::new(),
        }
    }

    /// Adds a property. An error if the name is taken.
    pub fn declare(&mut self, declaration: PropertyDeclaration) -> Result<(), PropertyError> {
        if self.declared.contains_key(&declaration.id) {
            return Err(PropertyError::Redeclared(declaration.id));
        }
        self.declared.insert(declaration.id.clone(), declaration);
        Ok(())
    }

    pub fn get(&self, id: &NamespacedId) -> Option<&PropertyDeclaration> {
        self.declared.get(id)
    }

    /// The declarations, in the order of their names.
    pub fn iter(&self) -> impl Iterator<Item = &PropertyDeclaration> {
        self.declared.values()
    }
}

/// A block's values for one key: for every state, and for the states that differ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SetValues {
    pub every_state: Option<i64>,
    pub by_state: BTreeMap<u32, i64>,
}

/// What a block definition sets, by key. A `BTreeMap` all through, so equal settings are equal bytes
/// however they were made.
pub(crate) type SetProperties = BTreeMap<NamespacedId, SetValues>;

pub(crate) fn key_id(id: &'static str) -> NamespacedId {
    id.parse()
        .unwrap_or_else(|error| panic!("{id:?} is not a property name: {error}"))
}

/// One column of the table: a key's value for every model (every block and state).
#[derive(Clone, Debug)]
pub(crate) struct Column {
    pub id: NamespacedId,
    pub kind: PropertyKind,
    pub values: Vec<i64>,
}

/// Where a key's column is in a table, and what type it is read as. Made once by
/// [`crate::BlockTable::handle`]; reading through it is an array index.
#[derive(Debug)]
pub struct PropertyHandle<T: PropertyType> {
    pub(crate) column: u32,
    pub(crate) marker: PhantomData<fn() -> T>,
}

impl<T: PropertyType> Clone for PropertyHandle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: PropertyType> Copy for PropertyHandle<T> {}

/// Checks that a value fits a declaration's kind.
pub(crate) fn check_value(
    declaration: &PropertyDeclaration,
    value: i64,
) -> Result<(), PropertyError> {
    if declaration.kind.contains(value) {
        return Ok(());
    }
    let (minimum, maximum) = match declaration.kind {
        PropertyKind::Bool => (0, 1),
        PropertyKind::Integer { minimum, maximum } => (minimum, maximum),
        PropertyKind::Face => (0, 6),
    };
    Err(PropertyError::OutOfRange {
        key: declaration.id.clone(),
        value,
        minimum,
        maximum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_takes_0_for_none_and_1_to_6_for_the_faces_and_has_a_word_for_each() {
        let face = engine::AXIS_FACE.declaration();
        assert_eq!(face.kind, PropertyKind::Face);
        for good in 0..=6 {
            assert_eq!(check_value(&face, good), Ok(()));
        }
        for bad in [-1, 7, 255] {
            assert_eq!(
                check_value(&face, bad),
                Err(PropertyError::OutOfRange {
                    key: face.id.clone(),
                    value: bad,
                    minimum: 0,
                    maximum: 6
                })
            );
        }
        // The words are in the order of the codes, and a code is the word's place.
        assert_eq!(
            engine::FACE_WORDS,
            ["none", "west", "east", "down", "up", "north", "south"]
        );
        for (code, word) in engine::FACE_WORDS.into_iter().enumerate() {
            assert_eq!(engine::face_code_from_word(word), Some(code as u8));
        }
        assert_eq!(engine::face_code_from_word("top"), None);
        assert_eq!(engine::face_code_from_word("Up"), None);
        // The words are the ones `face_name` gives the faces.
        for face in voxel_space::FaceDirection::ALL {
            assert_eq!(
                engine::FACE_WORDS[usize::from(engine::face_code(Some(face)))],
                engine::face_name(face)
            );
        }
    }

    #[test]
    fn the_engines_face_properties_are_faces_and_its_other_properties_are_not() {
        let schema = PropertySchema::new();
        for key in [
            engine::FRONT_FACE.id(),
            engine::AXIS_FACE.id(),
            engine::DOCKING_FACE.id(),
            engine::JOINT_FACE.id(),
            engine::JOINT_LINE_FACE.id(),
        ] {
            let declaration = schema.get(&key_id(key)).expect("declared");
            assert_eq!(declaration.kind, PropertyKind::Face, "{key}");
            assert_eq!(declaration.default, 0);
        }
        let density = schema.get(&key_id(engine::DENSITY.id())).unwrap();
        assert!(matches!(density.kind, PropertyKind::Integer { .. }));
    }

    #[test]
    fn a_bool_takes_only_0_and_1_and_an_integer_only_its_range_for_values_that_do_not_come_from_rust_types()
     {
        // Values that are read from data (Phase 29) are numbers, and are checked against the declaration.
        let flag = PropertyDeclaration {
            id: "test:flag".parse().unwrap(),
            kind: PropertyKind::Bool,
            default: 0,
            doc: String::new(),
        };
        assert_eq!(check_value(&flag, 0), Ok(()));
        assert_eq!(check_value(&flag, 1), Ok(()));
        for bad in [2, -1, i64::MAX] {
            assert_eq!(
                check_value(&flag, bad),
                Err(PropertyError::OutOfRange {
                    key: flag.id.clone(),
                    value: bad,
                    minimum: 0,
                    maximum: 1
                })
            );
        }
        let small = PropertyDeclaration {
            id: "test:small".parse().unwrap(),
            kind: PropertyKind::Integer {
                minimum: -3,
                maximum: 3,
            },
            default: 0,
            doc: String::new(),
        };
        assert_eq!(check_value(&small, -3), Ok(()));
        assert_eq!(check_value(&small, 3), Ok(()));
        assert!(check_value(&small, 4).is_err() && check_value(&small, -4).is_err());
    }
}
