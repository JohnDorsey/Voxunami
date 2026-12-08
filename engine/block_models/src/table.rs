use std::collections::HashMap;
use std::marker::PhantomData;

use voxel_space::{FaceDirection, LatticeRotation};

use crate::definition::{BlockDefinition, TileRef};
use crate::property::engine::{self, face_from_code};
use crate::property::{
    Column, PropertyError, PropertyHandle, PropertyKey, PropertySchema, PropertyType, check_value,
    key_id,
};
use crate::shape::{FaceConnections, Shape, ShapeBox};
use crate::transparency::Transparency;

/// The colour of a block this program has no definition for (content from a plugin that is not
/// loaded): magenta, so that unknown content is seen rather than vanishing.
pub const MISSING_BLOCK_COLOR: [f32; 3] = [1.0, 0.0, 1.0];

/// How many orientations a voxel can have: the 24 turns of the lattice, for every block, whether it looks different in all of them or in none (a
/// whole cube does not). An orientation is the number of a turn in [`LatticeRotation::all`], and 0 is none.
pub const ORIENTATION_COUNT: usize = LatticeRotation::COUNT;

/// The palette begins with the colour of each block, at the block's own number. What else there is to draw (the colours of states and of faces, and the colours with
/// pictures on them) begins at the next multiple of this, block after block. So a block that is appended takes a place in the room after the other blocks and adds entries
/// at the end, and **no material number there was changes**: meshes made before are as good as new ones (see [`BlockTable::keeps_the_meshes_of`]). Only when the blocks
/// outgrow the room do the other entries move. 4,096 entries are 64 KiB of the renderer's palette.
pub const BLOCK_COLOR_ROOM: usize = 4096;

/// One shape of one block as it stands, as the table holds it: what a voxel with a given block, state and orientation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelId(u32);

impl ModelId {
    pub fn get(self) -> u32 {
        self.0
    }

    /// The number of the block-and-state this model is a standing of: the same for all the orientations of it, and what the columns of properties
    /// are indexed by.
    fn base(self) -> usize {
        self.0 as usize / ORIENTATION_COUNT
    }
}

/// How a block is turned when a player places it, from its definition (see [`BlockTable::placement`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// As it is made: in no turn.
    Fixed,
    /// A block with one front face, like a piston (`engine:front_face`): the front faces the player.
    FrontToPlayer(FaceDirection),
    /// A block with a line of radial symmetry, like a log (`engine:axis_face`): the line runs along the face it is placed against.
    AlongPlacedFace(FaceDirection),
    /// A block with both, like the docking port: its `axis` (its top) goes along the face it is placed against, away from it, and its `front` is turned to the side
    /// the player is on, as far as the axis allows (the front is one of the four sides of the axis).
    AlongPlacedFaceFacingPlayer {
        axis: FaceDirection,
        front: FaceDirection,
    },
}

/// A picture on one face of a voxel: which tile, and how the image runs across the face. `across` is the direction along the face in which the picture's
/// left-to-right goes, and `up` the direction its bottom-to-top goes; they are directions of the grid the voxel is in, and `across x up` is the outward normal of
/// the face, so a picture is never mirrored. The picture of a face is turned with the voxel (a log on its side has the bark running along it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FacePicture {
    pub tile: TileRef,
    pub across: FaceDirection,
    pub up: FaceDirection,
    /// Whether the clear pixels of the picture are holes (the block's [`Transparency`] is not the opaque one); an opaque block draws its picture whole.
    pub cut_out: bool,
}

impl FacePicture {
    /// The picture as one number of 18 bits that a palette entry holds for the GPU: bit 0 is set (a palette entry with none has 0), bits 1 and 2 the number of the
    /// tile's size, 3 to 10 its place among those of that size, 11 to 13 the index of `across`, 14 to 16 the index of `up` (see [`FaceDirection::index`]), and bit 17
    /// is set if the clear pixels are holes.
    pub fn word(self) -> u32 {
        1 | (self.tile.class() as u32) << 1
            | (self.tile.layer() as u32) << 3
            | u32::from(self.across.index()) << 11
            | u32::from(self.up.index()) << 14
            | u32::from(self.cut_out) << 17
    }

    /// The picture a word names; `None` for 0 (no picture) and for a number that is not a word of this kind.
    pub fn from_word(word: u32) -> Option<Self> {
        if word & 1 == 0 || word >> 18 != 0 {
            return None;
        }
        Some(Self {
            tile: TileRef::new((word >> 1 & 3) as usize, (word >> 3 & 255) as usize)?,
            across: FaceDirection::from_index((word >> 11 & 7) as u8)?,
            up: FaceDirection::from_index((word >> 14 & 7) as u8)?,
            cut_out: word >> 17 & 1 == 1,
        })
    }
}

/// How the picture of a face of a block as it is made runs across it: `(across, up)`. The sides have the picture upright (up is +y) and the left-to-right of someone
/// looking at the face from outside; the top has north (-z) at the top of the picture, and the bottom the same, seen from below.
fn made_image_axes(face: FaceDirection) -> (FaceDirection, FaceDirection) {
    use FaceDirection::{NegativeX, NegativeY, NegativeZ, PositiveX, PositiveY, PositiveZ};
    match face {
        PositiveX => (NegativeZ, PositiveY),
        NegativeX => (PositiveZ, PositiveY),
        PositiveZ => (PositiveX, PositiveY),
        NegativeZ => (NegativeX, PositiveY),
        PositiveY => (PositiveX, NegativeZ),
        NegativeY => (NegativeX, NegativeZ),
    }
}

#[derive(Clone, Debug)]
struct Entry {
    color: [f32; 3],
    /// The number of the first state's base; a block's states are one after another.
    first_base: u32,
    state_count: u32,
    /// Where this block's state colours start in the palette, and how many there are (0 if the
    /// block is one colour).
    first_state_material: u32,
    state_color_count: u32,
}

impl Entry {
    /// What a voxel of this block in `state` is drawn as (see [`BlockTable::material_of`]).
    fn material_of(&self, block: u32, state: u32) -> u32 {
        if self.state_color_count > 0 {
            self.first_state_material + state % self.state_color_count
        } else {
            block
        }
    }
}

#[derive(Clone, Debug)]
struct Model {
    /// The shape, in the pool of the table.
    shape: u32,
    block: u32,
    sight_through: bool,
    light_through: bool,
    transparency: Transparency,
    /// The sub-faces on the voxel's boundary that hide what is behind them: the shape's, unless the
    /// block is sight-through.
    hides: [u64; 6],
    opaque_cube: bool,
    /// What each face of the voxel is drawn as (indexed by [`FaceDirection::index`]), for a block that colours faces; `None` if every face is the voxel's.
    face_materials: Option<[u32; 6]>,
}

/// Every block's definition, turned into what the mesher, the renderer, lighting and physics ask
/// for most: by block id, state and orientation, quickly. Ids are the runtime ids of a game's block registry; an
/// id the table has no definition for is an unknown block, drawn as an opaque magenta cube in every orientation.
#[derive(Clone, Debug)]
pub struct BlockTable {
    entries: Vec<Entry>,
    /// The distinct shapes of all the models.
    shapes: Vec<Shape>,
    /// A model for each block and state and each orientation of it: base `b` standing in orientation `o` is `b * ORIENTATION_COUNT + o`.
    models: Vec<Model>,
    unknown: ModelId,
    /// The palette's entries that are not a block's own colour, at [`BlockTable::first_extra`] and on, in the order of the blocks that were first to need them: each a
    /// colour and the [`FacePicture`] word of the picture on it, or 0 for a flat colour.
    extras: Vec<([f32; 3], u32)>,
    /// The material number of the first of the [`BlockTable::extras`]: the number of blocks rounded up to [`BLOCK_COLOR_ROOM`].
    first_extra: u32,
    /// The properties, a column for each, with a value for every block-and-state (not for every orientation).
    columns: Vec<Column>,
    /// The columns of the face properties of the engine, if the schema declares them.
    docking_face_column: Option<usize>,
    joint_face_column: Option<usize>,
    joint_line_face_column: Option<usize>,
    front_face_column: Option<usize>,
    axis_face_column: Option<usize>,
    rotations: [LatticeRotation; ORIENTATION_COUNT],
}

impl BlockTable {
    /// A table of these blocks, in id order, with only the engine's properties declared. `None` is a block
    /// whose definition is not available. Panics if a definition sets a property that is not declared
    /// (see [`BlockTable::try_from_definitions`]).
    pub fn from_definitions(definitions: &[Option<&BlockDefinition>]) -> Self {
        Self::try_from_definitions(&PropertySchema::new(), definitions)
            .unwrap_or_else(|error| panic!("the block definitions cannot be used: {error}"))
    }

    /// A table of these blocks, in id order, with the properties `schema` declares. `None` is a block whose
    /// definition is not available. An error if a definition sets a property the schema does not declare, a
    /// value it does not take, or a state its block does not have.
    pub fn try_from_definitions(
        schema: &PropertySchema,
        definitions: &[Option<&BlockDefinition>],
    ) -> Result<Self, PropertyError> {
        // The block-and-states ("bases"): their shapes, and whether their blocks are see-through.
        struct Base<'a> {
            shape: &'a Shape,
            block: u32,
            state: u32,
            sight_through: bool,
            light_through: bool,
            transparency: Transparency,
        }
        let unknown_shape = Shape::full();
        let mut bases: Vec<Base<'_>> = Vec::new();
        let mut entries = Vec::with_capacity(definitions.len());
        for (block, definition) in definitions.iter().enumerate() {
            let Some(definition) = definition else {
                entries.push(Entry {
                    color: MISSING_BLOCK_COLOR,
                    first_base: u32::MAX,
                    state_count: 1,
                    first_state_material: 0,
                    state_color_count: 0,
                });
                continue;
            };
            let first_base = bases.len() as u32;
            for (state, shape) in definition.shapes().iter().enumerate() {
                bases.push(Base {
                    shape,
                    block: block as u32,
                    state: state as u32,
                    sight_through: definition.sight_through,
                    light_through: definition.light_through,
                    transparency: definition.transparency(),
                });
            }
            entries.push(Entry {
                color: definition.color,
                first_base,
                state_count: definition.state_count() as u32,
                // (Given with the rest of the block's entries of the palette, below.)
                first_state_material: 0,
                state_color_count: definition.state_colors().len() as u32,
            });
        }
        // The base of every unknown block is added last, once.
        let unknown_base = bases.len();
        bases.push(Base {
            shape: &unknown_shape,
            block: u32::MAX,
            state: 0,
            sight_through: false,
            light_through: false,
            transparency: Transparency::Opaque,
        });
        for entry in &mut entries {
            if entry.first_base == u32::MAX {
                entry.first_base = unknown_base as u32;
            }
        }
        // The properties: a column for each declared key, the default everywhere (so for unknown blocks),
        // then what each definition sets, for each of its states.
        let mut columns: Vec<Column> = schema
            .iter()
            .map(|declaration| Column {
                id: declaration.id.clone(),
                kind: declaration.kind,
                values: vec![declaration.default; bases.len()],
            })
            .collect();
        for (block, definition) in definitions.iter().enumerate() {
            let Some(definition) = definition else {
                continue;
            };
            let entry = &entries[block];
            for (key, set) in definition.properties() {
                let declaration = schema
                    .get(key)
                    .ok_or_else(|| PropertyError::Undeclared(key.clone()))?;
                let column = columns
                    .iter_mut()
                    .find(|column| column.id == *key)
                    .expect("every declared key has a column");
                for value in set.every_state.iter().chain(set.by_state.values()) {
                    check_value(declaration, *value)?;
                }
                if let Some(&state) = set
                    .by_state
                    .keys()
                    .find(|&&state| state >= entry.state_count)
                {
                    return Err(PropertyError::NoSuchState {
                        key: key.clone(),
                        block: block as u32,
                        state,
                        states: entry.state_count,
                    });
                }
                for state in 0..entry.state_count {
                    if let Some(&value) = set.by_state.get(&state).or(set.every_state.as_ref()) {
                        column.values[(entry.first_base + state) as usize] = value;
                    }
                }
            }
        }
        // The palette after the blocks' own colours, and the models (each base in each orientation), block by block: a block's entries are its state colours, then the
        // colours of its faces, then its pictures, so that appending a block only adds entries at the end. A colour of a face, or a colour with a picture, that an
        // earlier block has is the same entry.
        let mut palette = Extras::after(definitions.len());
        let mut shapes = ShapePool::default();
        let rotations = LatticeRotation::all();
        let mut models = Vec::with_capacity(bases.len() * ORIENTATION_COUNT);
        for (block, definition) in definitions.iter().enumerate() {
            let Some(definition) = definition else {
                continue;
            };
            if !definition.state_colors().is_empty() {
                entries[block].first_state_material =
                    palette.push_states(definition.state_colors());
            }
            let coloured = definition
                .face_colors()
                .iter()
                .any(Option::is_some)
                .then(|| {
                    definition
                        .face_colors()
                        .map(|color| color.map(|color| palette.face_color(color)))
                });
            let pictures = definition.pictures().copied();
            let entry = &entries[block];
            let first = entry.first_base as usize;
            for details in &bases[first..first + entry.state_count as usize] {
                let own = shapes.number_of(details.shape);
                for (orientation, rotation) in rotations.iter().enumerate() {
                    let shape = shapes.turned(own, details.shape, orientation, *rotation);
                    // The faces as the block is made: its own coloured ones, and for the rest the material of the voxel, and with its picture if it has one; each
                    // goes where the turn takes it, and so does the way its picture runs.
                    let face_materials = (coloured.is_some() || pictures.is_some()).then(|| {
                        let voxel = entry.material_of(details.block, details.state);
                        let mut turned = [voxel; 6];
                        for face in FaceDirection::ALL {
                            let flat = coloured
                                .and_then(|made| made[usize::from(face.index())])
                                .unwrap_or(voxel);
                            let material = match pictures {
                                None => flat,
                                Some(pictures) => {
                                    let tile = match face {
                                        FaceDirection::PositiveY => pictures.top,
                                        FaceDirection::NegativeY => pictures.bottom,
                                        _ => pictures.side,
                                    };
                                    let (across, up) = made_image_axes(face);
                                    let word = FacePicture {
                                        tile,
                                        across: rotation.apply_face(across),
                                        up: rotation.apply_face(up),
                                        cut_out: details.transparency.cuts_holes(),
                                    }
                                    .word();
                                    let color = palette.color_of(flat, &entries);
                                    palette.picture(color, word)
                                }
                            };
                            turned[usize::from(rotation.apply_face(face).index())] = material;
                        }
                        turned
                    });
                    models.push(make_model(
                        &shapes.shapes[shape as usize],
                        shape,
                        (details.sight_through, details.light_through),
                        details.block,
                        details.transparency,
                        face_materials,
                    ));
                }
            }
        }
        // The models of the unknown block come last, as its base does.
        let unknown = &bases[unknown_base];
        let own = shapes.number_of(unknown.shape);
        for (orientation, rotation) in rotations.iter().enumerate() {
            let shape = shapes.turned(own, unknown.shape, orientation, *rotation);
            models.push(make_model(
                &shapes.shapes[shape as usize],
                shape,
                (unknown.sight_through, unknown.light_through),
                unknown.block,
                unknown.transparency,
                None,
            ));
        }
        let find = |key: &'static str| position_of(&columns, key);
        let (
            docking_face_column,
            joint_face_column,
            joint_line_face_column,
            front_face_column,
            axis_face_column,
        ) = (
            find(engine::DOCKING_FACE.id()),
            find(engine::JOINT_FACE.id()),
            find(engine::JOINT_LINE_FACE.id()),
            find(engine::FRONT_FACE.id()),
            find(engine::AXIS_FACE.id()),
        );
        Ok(Self {
            entries,
            shapes: shapes.shapes,
            models,
            unknown: ModelId((unknown_base * ORIENTATION_COUNT) as u32),
            first_extra: palette.first,
            extras: palette.entries,
            columns,
            docking_face_column,
            joint_face_column,
            joint_line_face_column,
            front_face_column,
            axis_face_column,
            rotations,
        })
    }

    /// Whether `other` declares the same properties as this table, of the same kinds, in the same order: a [`PropertyHandle`] of one is then a handle of the other (a
    /// handle is the place of a column). A table made of a changed package has the same properties as the table it replaces unless the game's declarations changed.
    pub fn has_the_properties_of(&self, other: &BlockTable) -> bool {
        self.columns.len() == other.columns.len()
            && self
                .columns
                .iter()
                .zip(&other.columns)
                .all(|(ours, theirs)| ours.id == theirs.id && ours.kind == theirs.kind)
    }

    /// Whether `block` is the same block in this table and in `other` to everything that reads how a block behaves: how many states it has, and in each state and each of
    /// the 24 orientations its shape, whether light and sight pass it and what it hides, and every property it has (density, what it lights, which of its faces dock,
    /// and so on). What it is drawn as is not behaviour: its colour, the colour of a state or a face, its pictures and how it is drawn where it is seen through. A block that
    /// a table has no definition for is the unknown block, a whole cube with the default of every property, and is the same as a block that is that in the other. Tables that
    /// declare other properties are not alike in anything.
    ///
    /// For a rule that keeps what it worked out of a block (the colliders and the mass of a ship) and wants to know which of its blocks it must work out again when the table
    /// is replaced.
    pub fn behaves_as(&self, other: &BlockTable, block: u32) -> bool {
        if !self.has_the_properties_of(other) {
            return false;
        }
        // (A block the table has no entry for, or has none definition for, is the unknown block: one state, a whole cube, the default of every property. It is the
        // same as any block that is that, and `state_count` and `model_of` say so.)
        if self.state_count(block) != other.state_count(block) {
            return false;
        }
        (0..self.state_count(block)).all(|state| {
            // (Properties do not depend on the orientation: one look at the state's first model has them all.)
            let (ours_base, theirs_base) = (
                self.model_of(block, state, 0).base(),
                other.model_of(block, state, 0).base(),
            );
            self.columns
                .iter()
                .zip(&other.columns)
                .all(|(mine, yours)| mine.values[ours_base] == yours.values[theirs_base])
                && (0..ORIENTATION_COUNT as u32).all(|orientation| {
                    let (mine, yours) = (
                        &self.models[self.model_of(block, state, orientation).0 as usize],
                        &other.models[other.model_of(block, state, orientation).0 as usize],
                    );
                    self.shapes[mine.shape as usize] == other.shapes[yours.shape as usize]
                        && mine.sight_through == yours.sight_through
                        && mine.light_through == yours.light_through
                        && mine.opaque_cube == yours.opaque_cube
                        && mine.hides == yours.hides
                })
        })
    }

    /// The blocks that do not behave alike (see [`BlockTable::behaves_as`]) in this table and in `other`, in order of their numbers: what a rule that keeps what it worked
    /// out of its blocks must work out again when `other` replaces this table. None for a table made of the same blocks painted otherwise.
    pub fn blocks_that_behave_otherwise_in(&self, other: &BlockTable) -> Vec<u32> {
        (0..self.block_count().max(other.block_count()) as u32)
            .filter(|&block| !self.behaves_as(other, block))
            .collect()
    }

    /// Finds a property's column, to read through [`BlockTable::get`]. An error if the table's schema does
    /// not declare the key, or declares it as another kind than `T`.
    pub fn handle<T: PropertyType>(
        &self,
        key: &PropertyKey<T>,
    ) -> Result<PropertyHandle<T>, PropertyError> {
        let id = key_id(key.id());
        let (position, column) = self
            .columns
            .iter()
            .enumerate()
            .find(|(_, column)| column.id == id)
            .ok_or_else(|| PropertyError::Undeclared(id.clone()))?;
        if column.kind != key.kind() {
            return Err(PropertyError::WrongKind {
                key: id,
                declared: column.kind,
                asked: key.kind(),
            });
        }
        Ok(PropertyHandle {
            column: position as u32,
            marker: PhantomData,
        })
    }

    /// A property of a block in a state, by its model (see [`BlockTable::model_of`]): an array index. The
    /// handle must be from this table. (A property does not depend on the orientation; the faces that the engine's face properties name do, and are
    /// read with [`BlockTable::docking_face`] and the like.)
    pub fn get<T: PropertyType>(&self, handle: PropertyHandle<T>, model: ModelId) -> T {
        T::from_value(self.columns[handle.column as usize].values[model.base()])
    }

    /// A property of a block in a state, for a caller that has the block and state and not the model: the key's
    /// default for an unknown block, and the state 0 value for a state the block does not have.
    pub fn get_of<T: PropertyType>(&self, handle: PropertyHandle<T>, block: u32, state: u32) -> T {
        self.get(handle, self.model_of(block, state, 0))
    }

    /// Whether any block in any state, the unknown block included, has a value of a property other than `value`: a rule that need only look at blocks that differ asks this
    /// once. The handle must be from this table.
    pub fn is_ever_other_than<T: PropertyType>(&self, handle: PropertyHandle<T>, value: T) -> bool {
        let value = value.to_value();
        self.columns[handle.column as usize]
            .values
            .iter()
            .any(|&held| held != value)
    }

    /// A table of whole cubes, one per flag: opaque where the flag is set, and air where it is not.
    /// For tests and tools that care about nothing else.
    pub fn of_cubes(opaque: &[bool]) -> Self {
        let cube = BlockDefinition::cube([0.5; 3]);
        let air = BlockDefinition::air();
        let definitions: Vec<Option<&BlockDefinition>> = opaque
            .iter()
            .map(|&opaque| Some(if opaque { &cube } else { &air }))
            .collect();
        Self::from_definitions(&definitions)
    }

    /// How many block ids the table has definitions for (or placeholders).
    pub fn block_count(&self) -> usize {
        self.entries.len()
    }

    /// How many states a block has. An unknown block has one.
    pub fn state_count(&self, block: u32) -> u32 {
        self.entries
            .get(block as usize)
            .map_or(1, |entry| entry.state_count)
    }

    /// The model of a block in a state, standing in an orientation (the number of a turn in [`LatticeRotation::all`]; one that is not a turn is
    /// none). A state the block does not have is its state 0, and an unknown block is an opaque cube.
    pub fn model_of(&self, block: u32, state: u32, orientation: u32) -> ModelId {
        let Some(entry) = self.entries.get(block as usize) else {
            return self.unknown;
        };
        let state = if state < entry.state_count { state } else { 0 };
        let orientation = if (orientation as usize) < ORIENTATION_COUNT {
            orientation
        } else {
            0
        };
        ModelId((entry.first_base + state) * ORIENTATION_COUNT as u32 + orientation)
    }

    /// What a voxel is drawn as: a value to give the renderer's palette. It is the block id, unless the
    /// block has colours for its states, and then one of the palette entries after the blocks'.
    /// Voxels are drawn in the same colour exactly when their materials are equal.
    pub fn material_of(&self, block: u32, state: u32) -> u32 {
        self.entries
            .get(block as usize)
            .map_or(block, |entry| entry.material_of(block, state))
    }

    /// What a face of a voxel is drawn as: the material of the voxel (see [`BlockTable::material_of`]), unless the block gives the face a colour of its own.
    pub fn material_of_face(
        &self,
        block: u32,
        state: u32,
        orientation: u32,
        face: FaceDirection,
    ) -> u32 {
        match self.face_materials(block, state, orientation) {
            Some(materials) => materials[usize::from(face.index())],
            None => self.material_of(block, state),
        }
    }

    /// What each face of a voxel is drawn as, indexed by [`FaceDirection::index`], for a block that gives faces colours of their own (turned with the
    /// voxel's orientation); `None` for a block whose faces are all the voxel's material.
    pub fn face_materials(&self, block: u32, state: u32, orientation: u32) -> Option<[u32; 6]> {
        self.models[self.model_of(block, state, orientation).0 as usize].face_materials
    }

    /// A face that a property of the engine names (it is in the orientation of the block as it is made, and is turned with the voxel).
    fn turned_face(
        &self,
        column: Option<usize>,
        block: u32,
        state: u32,
        orientation: u32,
    ) -> Option<FaceDirection> {
        let model = self.model_of(block, state, orientation);
        let value = self.columns[column?].values[model.base()];
        let face = u8::try_from(value).ok().and_then(face_from_code)?;
        Some(self.rotations[model.0 as usize % ORIENTATION_COUNT].apply_face(face))
    }

    /// The face of a block that docks, in a state and an orientation (`engine:docking_face`): `None` for a block that is no docking port.
    pub fn docking_face(&self, block: u32, state: u32, orientation: u32) -> Option<FaceDirection> {
        self.turned_face(self.docking_face_column, block, state, orientation)
    }

    /// The face of a block that is the end of a joint, in a state and an orientation (`engine:joint_face`): `None` for a block that is no joint. Not the docking face: a joint is not a
    /// docking port.
    pub fn joint_face(&self, block: u32, state: u32, orientation: u32) -> Option<FaceDirection> {
        self.turned_face(self.joint_face_column, block, state, orientation)
    }

    /// One end of the line a joint turns about (`engine:joint_line_face`), in a state and an orientation: `None` for a block that has none, which if it is a joint end is a ball.
    pub fn joint_line_face(
        &self,
        block: u32,
        state: u32,
        orientation: u32,
    ) -> Option<FaceDirection> {
        self.turned_face(self.joint_line_face_column, block, state, orientation)
    }

    /// The front of a block that has one (`engine:front_face`), in a state and an orientation.
    pub fn front_face(&self, block: u32, state: u32, orientation: u32) -> Option<FaceDirection> {
        self.turned_face(self.front_face_column, block, state, orientation)
    }

    /// One end of the line of symmetry of a block that has one (`engine:axis_face`), in a state and an orientation.
    pub fn axis_face(&self, block: u32, state: u32, orientation: u32) -> Option<FaceDirection> {
        self.turned_face(self.axis_face_column, block, state, orientation)
    }

    /// How a block is turned when a player places it: by its front, by its axis, by both, or not at all.
    pub fn placement(&self, block: u32, state: u32) -> Placement {
        match (
            self.front_face(block, state, 0),
            self.axis_face(block, state, 0),
        ) {
            (Some(front), Some(axis)) => Placement::AlongPlacedFaceFacingPlayer { axis, front },
            (Some(front), None) => Placement::FrontToPlayer(front),
            (None, Some(axis)) => Placement::AlongPlacedFace(axis),
            (None, None) => Placement::Fixed,
        }
    }

    pub fn shape(&self, model: ModelId) -> &Shape {
        &self.shapes[self.models[model.0 as usize].shape as usize]
    }

    /// Whether the model has any shape at all (it is not air).
    pub fn is_solid(&self, model: ModelId) -> bool {
        !self.shape(model).is_empty()
    }

    /// The cells of every distinct shape of the table, in the order of its pool (the numbers [`BlockTable::partial_sun_shape`] gives): for each, one word for each layer of
    /// z, and bit `y * 8 + x` of it is whether the sub-cell `(x, y, z)` of the voxel is filled (see [`Shape::cell_key`]).
    pub fn shape_cells(&self) -> Vec<[u64; 8]> {
        self.shapes.iter().map(Shape::cell_key).collect()
    }

    /// The number, in the pool of [`BlockTable::shape_cells`], of the shape of a model that stops the sun in part: one of a block that hides what is behind it (not
    /// sight-through: glass and leaves are cut-outs, a matter of their pictures) whose shape is neither empty nor whole (a whole cube is [`BlockTable::is_opaque_cube`]).
    /// `None` for any other model, and for one whose shape is beyond the 65,535th of the pool.
    pub fn partial_sun_shape(&self, model: ModelId) -> Option<u32> {
        let details = &self.models[model.0 as usize];
        let shape = &self.shapes[details.shape as usize];
        (!details.sight_through
            && !shape.is_empty()
            && !shape.is_full()
            && details.shape < u32::from(u16::MAX))
        .then_some(details.shape)
    }

    /// Whether the model is a whole cube that hides what is behind it.
    pub fn is_opaque_cube(&self, model: ModelId) -> bool {
        self.models[model.0 as usize].opaque_cube
    }

    /// Whether the block hides nothing behind it (glass, leaves, air).
    pub fn is_sight_through(&self, model: ModelId) -> bool {
        self.models[model.0 as usize].sight_through
    }

    /// Whether light passes through the block and the voxel holds light itself.
    pub fn is_light_through(&self, model: ModelId) -> bool {
        self.models[model.0 as usize].light_through
    }

    /// The sub-faces of `face` that the model hides what is behind (the shape's covered sub-faces,
    /// none if the block is see-through); see [`Shape::face_cover`].
    pub fn hides(&self, model: ModelId, face: FaceDirection) -> u64 {
        self.models[model.0 as usize].hides[usize::from(face.index())]
    }

    /// Whether the model hides everything behind its `face`.
    pub fn hides_fully(&self, model: ModelId, face: FaceDirection) -> bool {
        self.hides(model, face) == u64::MAX
    }

    /// How the model's block shows its faces and the clear pixels of its pictures.
    pub fn transparency(&self, model: ModelId) -> Transparency {
        self.models[model.0 as usize].transparency
    }

    /// Whether the faces between two voxels of the model's block are drawn, though the block is sight-through ([`Transparency::shows_inner_faces`]).
    pub fn shows_inner_faces(&self, model: ModelId) -> bool {
        self.transparency(model).shows_inner_faces()
    }

    /// Whether the model's faces are drawn also to someone behind them, inside the voxel ([`Transparency::shows_back_faces`]).
    pub fn shows_back_faces(&self, model: ModelId) -> bool {
        self.transparency(model).shows_back_faces()
    }

    /// Which sub-faces of `model`'s boundary `face` are hidden by `neighbour`, the model of the voxel
    /// in front of it (bit `v * 8 + u`, as for [`Shape::face_cover`]). An opaque neighbour hides what
    /// its shape covers; a see-through neighbour hides only faces of the same block, so that a body
    /// of glass shows its outside and not every face of every voxel inside it.
    pub fn hidden_by_neighbour(
        &self,
        model: ModelId,
        face: FaceDirection,
        neighbour: ModelId,
    ) -> u64 {
        let own = &self.models[model.0 as usize];
        let other = &self.models[neighbour.0 as usize];
        if !other.sight_through {
            other.hides[usize::from(face.opposite().index())]
        } else if own.sight_through && own.block == other.block {
            if own.transparency.shows_inner_faces() {
                0
            } else {
                self.shape(neighbour).face_cover(face.opposite())
            }
        } else {
            0
        }
    }

    /// The faces light and other fills can pass between through the model: all of them for a
    /// light-through block, else the ones its empty part joins.
    pub fn connections(&self, model: ModelId) -> FaceConnections {
        if self.models[model.0 as usize].light_through {
            FaceConnections::all()
        } else {
            self.shape(model).connections()
        }
    }

    pub fn color(&self, block: u32) -> [f32; 3] {
        self.entries
            .get(block as usize)
            .map_or(MISSING_BLOCK_COLOR, |entry| entry.color)
    }

    /// The renderer's palette: the colour of every block in id order, then, if any block draws more than its own colour, the room that appended blocks take
    /// ([`BLOCK_COLOR_ROOM`], magenta as long as no block has it) and the other entries. [`BlockTable::material_of`] gives positions in it.
    pub fn palette(&self) -> Vec<[f32; 3]> {
        let blocks = self.entries.iter().map(|entry| entry.color);
        blocks
            .chain(std::iter::repeat_n(MISSING_BLOCK_COLOR, self.room_left()))
            .chain(self.extras.iter().map(|(color, _)| *color))
            .collect()
    }

    /// For each entry of [`BlockTable::palette`], the [`FacePicture`] word of the picture on it, or 0 for a flat colour: the entries of blocks have none.
    pub fn palette_pictures(&self) -> Vec<u32> {
        std::iter::repeat_n(0, self.entries.len() + self.room_left())
            .chain(self.extras.iter().map(|(_, word)| *word))
            .collect()
    }

    /// The places between the last block's and the first of the other entries; none if there are no other entries, and the palette ends with the blocks.
    fn room_left(&self) -> usize {
        if self.extras.is_empty() {
            0
        } else {
            self.first_extra as usize - self.entries.len()
        }
    }

    /// The picture word of a material.
    fn word_of(&self, material: u32) -> u32 {
        material
            .checked_sub(self.first_extra)
            .and_then(|extra| self.extras.get(extra as usize))
            .map_or(0, |(_, word)| *word)
    }

    /// The picture on a face of a voxel (`face` is of the grid the voxel is in; the picture is turned with the voxel's `orientation`): the one the renderer draws there, or
    /// `None` for a face that is a flat colour. It is what [`BlockTable::palette_pictures`] has at [`BlockTable::material_of_face`], without making the list.
    pub fn face_picture(
        &self,
        block: u32,
        state: u32,
        orientation: u32,
        face: FaceDirection,
    ) -> Option<FacePicture> {
        FacePicture::from_word(self.word_of(self.material_of_face(block, state, orientation, face)))
    }

    /// Whether a mesh made with `old` is the mesh this table would make, of any voxels of the blocks `old` has: every one of them has the states it had, fills its cell
    /// as it did in every state and orientation, hides and shows what it did, and is drawn with the material numbers it had, on which there are the same pictures. Colours
    /// are not asked about (they are in the palette, which the renderer is given again), nor is what no mesher reads (properties, what lets light through). So a table
    /// that has the blocks of `old` and more keeps its meshes, unless the blocks outgrew their room ([`BLOCK_COLOR_ROOM`]).
    ///
    /// The occupancy of a brick (which voxels stop the sun, and with what shape) holds for the same tables. Of a block `old` had none of, `old` made the mesh of the
    /// unknown block, which this does not ask about: the blocks a server appends are in no brick a client has before it has their table.
    pub fn keeps_the_meshes_of(&self, old: &BlockTable) -> bool {
        self.block_count() >= old.block_count()
            && (0..old.entries.len() as u32).all(|block| self.draws_block_as(old, block))
    }

    /// [`BlockTable::keeps_the_meshes_of`] for one block that `old` has an entry for.
    fn draws_block_as(&self, old: &BlockTable, block: u32) -> bool {
        let (ours, theirs) = (&self.entries[block as usize], &old.entries[block as usize]);
        // (A state past the block's colours takes one of them again, so where they are and how many say what every state is drawn as.)
        if ours.state_count != theirs.state_count
            || ours.state_color_count != theirs.state_color_count
            || (ours.state_color_count > 0
                && ours.first_state_material != theirs.first_state_material)
        {
            return false;
        }
        (0..ours.state_count).all(|state| {
            (0..ORIENTATION_COUNT as u32).all(|orientation| {
                let (mine, yours) = (
                    self.model_of(block, state, orientation),
                    old.model_of(block, state, orientation),
                );
                let (mine_details, yours_details) =
                    (&self.models[mine.0 as usize], &old.models[yours.0 as usize]);
                self.shape(mine) == old.shape(yours)
                    && mine_details.sight_through == yours_details.sight_through
                    && mine_details.transparency == yours_details.transparency
                    && self.partial_sun_shape(mine) == old.partial_sun_shape(yours)
                    && FaceDirection::ALL.into_iter().all(|face| {
                        let material = self.material_of_face(block, state, orientation, face);
                        material == old.material_of_face(block, state, orientation, face)
                            && self.word_of(material) == old.word_of(material)
                    })
            })
        })
    }
}

/// The entries of a palette after the blocks' own colours, as a table is built.
struct Extras {
    first: u32,
    entries: Vec<([f32; 3], u32)>,
    /// The entry of each colour a face has been given.
    face_colors: HashMap<[u32; 3], u32>,
    /// The entry of each colour with a picture.
    pictures: HashMap<([u32; 3], u32), u32>,
}

impl Extras {
    /// None yet, for a palette of `blocks` blocks.
    fn after(blocks: usize) -> Self {
        Self {
            first: blocks.next_multiple_of(BLOCK_COLOR_ROOM) as u32,
            entries: Vec::new(),
            face_colors: HashMap::new(),
            pictures: HashMap::new(),
        }
    }

    fn push(&mut self, color: [f32; 3], word: u32) -> u32 {
        self.entries.push((color, word));
        self.first + self.entries.len() as u32 - 1
    }

    /// An entry for each of a block's state colours, one after another; the number of the first.
    fn push_states(&mut self, colors: &[[f32; 3]]) -> u32 {
        let first = self.first + self.entries.len() as u32;
        self.entries.extend(colors.iter().map(|&color| (color, 0)));
        first
    }

    fn face_color(&mut self, color: [f32; 3]) -> u32 {
        let bits = color.map(f32::to_bits);
        if let Some(&known) = self.face_colors.get(&bits) {
            return known;
        }
        let material = self.push(color, 0);
        self.face_colors.insert(bits, material);
        material
    }

    fn picture(&mut self, color: [f32; 3], word: u32) -> u32 {
        let key = (color.map(f32::to_bits), word);
        if let Some(&known) = self.pictures.get(&key) {
            return known;
        }
        let material = self.push(color, word);
        self.pictures.insert(key, material);
        material
    }

    /// The colour of a material that is a block's number or one of these entries.
    fn color_of(&self, material: u32, blocks: &[Entry]) -> [f32; 3] {
        blocks.get(material as usize).map_or_else(
            || self.entries[(material - self.first) as usize].0,
            |entry| entry.color,
        )
    }
}

/// The distinct shapes of the models of a table, as it is built. Shapes that come out the same are one shape of the pool (a whole cube is one however it is turned).
#[derive(Default)]
struct ShapePool {
    shapes: Vec<Shape>,
    numbers: HashMap<([u64; 8], Vec<ShapeBox>), u32>,
    turned: HashMap<(u32, usize), u32>,
}

impl ShapePool {
    fn number_of(&mut self, shape: &Shape) -> u32 {
        let key = (shape.cell_key(), shape.boxes().to_vec());
        *self.numbers.entry(key).or_insert_with(|| {
            self.shapes.push(shape.clone());
            self.shapes.len() as u32 - 1
        })
    }

    /// The number of `shape`, which is number `own`, turned by the turn numbered `orientation`.
    fn turned(
        &mut self,
        own: u32,
        shape: &Shape,
        orientation: usize,
        rotation: LatticeRotation,
    ) -> u32 {
        if orientation == 0 {
            return own;
        }
        if let Some(&known) = self.turned.get(&(own, orientation)) {
            return known;
        }
        let found = self.number_of(&shape.turned(rotation));
        self.turned.insert((own, orientation), found);
        found
    }
}

/// Where the column of a property is, if the schema declares it.
fn position_of(columns: &[Column], key: &'static str) -> Option<usize> {
    let id = key_id(key);
    columns.iter().position(|column| column.id == id)
}

fn make_model(
    shape: &Shape,
    index: u32,
    (sight_through, light_through): (bool, bool),
    block: u32,
    transparency: Transparency,
    face_materials: Option<[u32; 6]>,
) -> Model {
    let hides = std::array::from_fn(|face| {
        if sight_through {
            0
        } else {
            FaceDirection::from_index(face as u8).map_or(0, |face| shape.face_cover(face))
        }
    });
    Model {
        shape: index,
        block,
        sight_through,
        light_through,
        transparency,
        hides,
        opaque_cube: shape.is_full() && !sight_through,
        face_materials,
    }
}

#[cfg(test)]
mod palette_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::definition::{FacePictures, color_from_bytes};
    use crate::property::PropertyKind;

    const DOWN: FaceDirection = FaceDirection::NegativeY;
    const UP: FaceDirection = FaceDirection::PositiveY;

    fn table() -> BlockTable {
        let air = BlockDefinition::air();
        let stone = BlockDefinition::cube([0.5, 0.5, 0.5]).with_shapes(vec![
            Shape::full(),
            Shape::half(DOWN),
            Shape::half(UP),
        ]);
        let glass = BlockDefinition::cube([0.7, 0.9, 1.0])
            .with_sight_through(true)
            .with_light_through(true);
        BlockTable::from_definitions(&[Some(&air), Some(&stone), Some(&glass), None])
    }

    #[test]
    fn every_block_and_state_has_a_model_with_its_shape() {
        let table = table();
        assert_eq!(table.block_count(), 4);
        assert_eq!(
            (
                table.state_count(0),
                table.state_count(1),
                table.state_count(2)
            ),
            (1, 3, 1)
        );
        let air = table.model_of(0, 0, 0);
        assert!(!table.is_solid(air) && table.is_sight_through(air));
        let cube = table.model_of(1, 0, 0);
        assert!(table.is_solid(cube) && table.is_opaque_cube(cube));
        let bottom_slab = table.model_of(1, 1, 0);
        assert!(table.is_solid(bottom_slab) && !table.is_opaque_cube(bottom_slab));
        assert_eq!(table.shape(bottom_slab), &Shape::half(DOWN));
        assert_ne!(table.model_of(1, 1, 0), table.model_of(1, 2, 0));
    }

    #[test]
    fn a_shape_that_stops_the_sun_in_part_is_one_of_a_block_that_hides_what_is_behind_it_and_is_neither_empty_nor_whole()
     {
        // A block with no shape that is not sight-through (a barrier that can be walked through, say) has none either: there is nothing of it to stop the sun.
        let ghost = BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::empty()]);
        let with_ghost = BlockTable::from_definitions(&[Some(&ghost)]);
        assert_eq!(
            with_ghost.partial_sun_shape(with_ghost.model_of(0, 0, 0)),
            None
        );
        let table = table();
        // Air, a whole cube and glass (sight-through: a cut-out, not a partial blocker) have none.
        for model in [
            table.model_of(0, 0, 0),
            table.model_of(1, 0, 0),
            table.model_of(2, 0, 0),
            table.model_of(3, 0, 0),
        ] {
            assert_eq!(table.partial_sun_shape(model), None, "{model:?}");
        }
        // The two slabs have shapes of their own, and each is the cells of its shape in the table's list.
        let (bottom, top) = (table.model_of(1, 1, 0), table.model_of(1, 2, 0));
        let (bottom_shape, top_shape) = (
            table.partial_sun_shape(bottom).expect("a slab"),
            table.partial_sun_shape(top).expect("a slab"),
        );
        assert_ne!(bottom_shape, top_shape);
        let cells = table.shape_cells();
        assert_eq!(cells[bottom_shape as usize], Shape::half(DOWN).cell_key());
        assert_eq!(cells[top_shape as usize], Shape::half(UP).cell_key());
        // A slab turned upside down (the orientation that is a half turn about x) is the other slab's shape, and the same number.
        let turned: Vec<u32> = (0..ORIENTATION_COUNT as u32)
            .filter_map(|orientation| table.partial_sun_shape(table.model_of(1, 1, orientation)))
            .collect();
        assert!(turned.contains(&top_shape), "{turned:?}");
        assert!(turned.iter().all(|&shape| (shape as usize) < cells.len()));
    }

    #[test]
    fn what_hides_what_is_behind_it_follows_the_shape_and_sight_through_blocks_hide_nothing() {
        let table = table();
        let cube = table.model_of(1, 0, 0);
        assert!(
            FaceDirection::ALL
                .iter()
                .all(|&face| table.hides_fully(cube, face))
        );
        let slab = table.model_of(1, 1, 0);
        assert!(table.hides_fully(slab, DOWN));
        assert!(!table.hides_fully(slab, UP));
        assert_eq!(
            table.hides(slab, FaceDirection::PositiveX),
            0x0F0F_0F0F_0F0F_0F0F
        );
        let glass = table.model_of(2, 0, 0);
        assert!(table.shape(glass).is_full(), "glass fills its cell");
        assert!(!table.is_opaque_cube(glass));
        assert!(
            FaceDirection::ALL
                .iter()
                .all(|&face| table.hides(glass, face) == 0)
        );
    }

    #[test]
    fn light_passes_through_sight_through_blocks_and_the_empty_parts_of_shapes() {
        let table = table();
        assert_eq!(
            table.connections(table.model_of(0, 0, 0)),
            FaceConnections::all()
        );
        assert_eq!(
            table.connections(table.model_of(2, 0, 0)),
            FaceConnections::all()
        );
        assert_eq!(
            table.connections(table.model_of(1, 0, 0)),
            FaceConnections::NONE
        );
        let slab = table.connections(table.model_of(1, 1, 0));
        assert!(slab.connects(UP, FaceDirection::PositiveZ) && !slab.is_open(DOWN));
    }

    #[test]
    fn a_state_the_block_lacks_is_its_first_and_an_unknown_block_is_an_opaque_magenta_cube() {
        let table = table();
        assert_eq!(table.model_of(1, 3, 0), table.model_of(1, 0, 0));
        assert_eq!(table.model_of(1, u32::MAX, 0), table.model_of(1, 0, 0));
        for block in [3, 4, 9999] {
            let model = table.model_of(block, 0, 0);
            assert!(table.is_opaque_cube(model), "block {block}");
            assert_eq!(table.color(block), MISSING_BLOCK_COLOR);
            assert_eq!(table.state_count(block), 1);
            assert_eq!(table.model_of(block, 7, 0), model);
        }
    }

    #[test]
    fn colours_are_per_block() {
        let table = table();
        assert_eq!(table.color(1), [0.5, 0.5, 0.5]);
        assert_eq!(
            table.palette(),
            [[0.0; 3], [0.5; 3], [0.7, 0.9, 1.0], MISSING_BLOCK_COLOR]
        );
    }

    #[test]
    fn a_block_with_state_colours_is_drawn_by_its_state_and_other_blocks_by_their_id() {
        let air = BlockDefinition::air();
        let numbers =
            BlockDefinition::cube([0.5; 3]).with_state_colors(vec![[0.1; 3], [0.2; 3], [0.3; 3]]);
        let stone = BlockDefinition::cube([0.4; 3]);
        let more = BlockDefinition::cube([0.6; 3]).with_state_colors(vec![[0.9; 3], [0.8; 3]]);
        let table =
            BlockTable::from_definitions(&[Some(&air), Some(&numbers), Some(&stone), Some(&more)]);
        // The palette is the four blocks, then (past the room for blocks) each block's state colours in block order.
        assert_eq!(
            table.palette()[..4],
            [[0.0; 3], [0.5; 3], [0.4; 3], [0.6; 3]]
        );
        assert_eq!(
            table.palette()[BLOCK_COLOR_ROOM..],
            [[0.1; 3], [0.2; 3], [0.3; 3], [0.9; 3], [0.8; 3]]
        );
        let first = BLOCK_COLOR_ROOM as u32;
        let materials: Vec<u32> = (0..5).map(|state| table.material_of(1, state)).collect();
        assert_eq!(
            materials,
            [first, first + 1, first + 2, first, first + 1],
            "the colours repeat, however large the state"
        );
        // 2^32 - 1 is a multiple of 3, and one less than it leaves 2.
        assert_eq!(table.material_of(1, u32::MAX), first);
        assert_eq!(table.material_of(1, u32::MAX - 1), first + 2);
        assert_eq!(table.palette()[table.material_of(1, 1) as usize], [0.2; 3]);
        assert_eq!(table.material_of(3, 1), first + 4);
        assert_eq!(table.palette()[table.material_of(3, 2) as usize], [0.9; 3]);
        // Blocks without state colours are drawn as their own id, in every state.
        assert_eq!(table.material_of(2, 0), 2);
        assert_eq!(table.material_of(2, 77), 2);
        assert_eq!(table.material_of(0, 0), 0);
        // Colours are not shapes: every state is still the whole cube.
        assert_eq!(table.state_count(1), 1);
        assert_eq!(table.model_of(1, 1_000_000, 0), table.model_of(1, 0, 0));
    }

    #[test]
    fn the_faces_a_block_shows_are_what_its_mode_says_and_only_a_sight_through_block_of_the_same_kind_is_changed_by_it()
     {
        let sight_through = || BlockDefinition::cube([0.7; 3]).with_sight_through(true);
        let leaves = sight_through().with_transparency(Transparency::Leaves);
        let glass = sight_through().with_transparency(Transparency::Glass);
        let plain_glass = sight_through();
        let stone = BlockDefinition::cube([0.5; 3]);
        let table = BlockTable::from_definitions(&[
            Some(&leaves),
            Some(&glass),
            Some(&plain_glass),
            Some(&stone),
            None,
        ]);
        let east = FaceDirection::PositiveX;
        let model = |block| table.model_of(block, 0, 0);
        let shown: Vec<(Transparency, bool, bool)> = (0..5)
            .map(|block| {
                (
                    table.transparency(model(block)),
                    table.shows_inner_faces(model(block)),
                    table.shows_back_faces(model(block)),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (Transparency::Leaves, true, true),
                (Transparency::Glass, false, true),
                (Transparency::Opaque, false, false),
                (Transparency::Opaque, false, false),
                (Transparency::Opaque, false, false),
            ]
        );
        // Leaves beside leaves hide nothing of each other; glass beside glass still does (its back faces do not change that), and so does a block with no mode.
        assert_eq!(table.hidden_by_neighbour(model(0), east, model(0)), 0);
        assert_eq!(
            table.hidden_by_neighbour(model(1), east, model(1)),
            u64::MAX
        );
        assert_eq!(
            table.hidden_by_neighbour(model(2), east, model(2)),
            u64::MAX
        );
        // Showing inner faces does not make an opaque neighbour sight-through, and does not let the leaves be seen where stone hides them.
        assert_eq!(
            table.hidden_by_neighbour(model(0), east, model(3)),
            u64::MAX
        );
        assert_eq!(table.hidden_by_neighbour(model(3), east, model(0)), 0);
        // The mode is the same in every orientation.
        for orientation in 0..24 {
            assert_eq!(
                table.transparency(table.model_of(0, 0, orientation)),
                Transparency::Leaves
            );
        }
    }

    #[test]
    fn light_passing_is_its_own_flag_and_does_not_follow_sight() {
        let air = BlockDefinition::air();
        let stone = BlockDefinition::cube([0.5; 3]);
        let tinted_glass = BlockDefinition::cube([0.5; 3]).with_sight_through(true);
        let dark_window = BlockDefinition::cube([0.5; 3]).with_light_through(true);
        let clear = BlockDefinition::cube([0.5; 3])
            .with_sight_through(true)
            .with_light_through(true);
        let table = BlockTable::from_definitions(&[
            Some(&air),
            Some(&stone),
            Some(&tinted_glass),
            Some(&dark_window),
            Some(&clear),
        ]);
        let model = |block| table.model_of(block, 0, 0);
        let flags: Vec<(bool, bool)> = (0..5)
            .map(|block| {
                (
                    table.is_sight_through(model(block)),
                    table.is_light_through(model(block)),
                )
            })
            .collect();
        assert_eq!(
            flags,
            [
                (true, true),
                (false, false),
                (true, false),
                (false, true),
                (true, true)
            ]
        );
        // Light passes between all the faces of a light-through block and none of a whole cube that is not.
        let passes: Vec<bool> = (0..5)
            .map(|block| table.connections(model(block)) == FaceConnections::all())
            .collect();
        assert_eq!(passes, [true, false, false, true, true]);
        // Sight decides what hides what, light does not.
        let east = FaceDirection::PositiveX;
        assert_eq!(
            table.hidden_by_neighbour(model(1), east, model(3)),
            u64::MAX
        );
        assert_eq!(table.hidden_by_neighbour(model(1), east, model(2)), 0);
    }

    #[test]
    fn an_unknown_block_is_drawn_as_its_own_id() {
        let table = table();
        for block in [3, 4, 9999] {
            assert_eq!(table.material_of(block, 5), block);
        }
    }

    #[test]
    fn a_neighbour_hides_what_it_covers_and_sight_through_neighbours_only_hide_their_own_block() {
        let air = BlockDefinition::air();
        let stone =
            BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::full(), Shape::half(DOWN)]);
        let glass = BlockDefinition::cube([0.7; 3])
            .with_sight_through(true)
            .with_shapes(vec![Shape::full(), Shape::half(DOWN)]);
        let other_glass = BlockDefinition::cube([0.9; 3]).with_sight_through(true);
        let table = BlockTable::from_definitions(&[
            Some(&air),
            Some(&stone),
            Some(&glass),
            Some(&other_glass),
        ]);
        let (air, cube, slab) = (
            table.model_of(0, 0, 0),
            table.model_of(1, 0, 0),
            table.model_of(1, 1, 0),
        );
        let (glass_cube, glass_slab) = (table.model_of(2, 0, 0), table.model_of(2, 1, 0));
        let east = FaceDirection::PositiveX;
        // Air hides nothing; a cube hides everything; a slab hides the half it covers.
        assert_eq!(table.hidden_by_neighbour(cube, east, air), 0);
        assert_eq!(table.hidden_by_neighbour(cube, east, cube), u64::MAX);
        assert_eq!(
            table.hidden_by_neighbour(cube, east, slab),
            0x0F0F_0F0F_0F0F_0F0F
        );
        // Glass never hides stone; stone hides glass.
        assert_eq!(table.hidden_by_neighbour(cube, east, glass_cube), 0);
        assert_eq!(table.hidden_by_neighbour(glass_cube, east, cube), u64::MAX);
        // Glass hides glass of the same block by what its shape covers, and other glass not at all.
        assert_eq!(
            table.hidden_by_neighbour(glass_cube, east, glass_cube),
            u64::MAX
        );
        assert_eq!(
            table.hidden_by_neighbour(glass_cube, east, glass_slab),
            0x0F0F_0F0F_0F0F_0F0F
        );
        // It is the neighbour's face towards the viewer that counts: above, a bottom slab shows its
        // whole underside to the glass cube; below, it shows only the half-height top.
        assert_eq!(
            table.hidden_by_neighbour(glass_cube, FaceDirection::PositiveY, glass_slab),
            u64::MAX
        );
        assert_eq!(
            table.hidden_by_neighbour(glass_cube, FaceDirection::NegativeY, glass_slab),
            0
        );
        assert_eq!(
            table.hidden_by_neighbour(glass_cube, east, table.model_of(3, 0, 0)),
            0
        );
    }

    #[test]
    fn of_cubes_makes_whole_opaque_cubes_and_air() {
        let table = BlockTable::of_cubes(&[false, true, true]);
        assert!(!table.is_solid(table.model_of(0, 0, 0)));
        assert!(table.is_opaque_cube(table.model_of(1, 0, 0)));
        assert!(table.is_opaque_cube(table.model_of(2, 0, 0)));
        assert_eq!(table.block_count(), 3);
    }

    fn yellow() -> [f32; 3] {
        color_from_bytes([255, 216, 0])
    }

    /// The number of the turn that carries the face `from` to the face `to` (the first, if there are several).
    fn orientation_carrying(from: FaceDirection, to: FaceDirection) -> u32 {
        LatticeRotation::all()
            .into_iter()
            .find(|rotation| rotation.apply_face(from) == to)
            .unwrap()
            .index()
            .into()
    }

    /// A block of one state: a whole cube whose front, docking face and marked face are the east, as it is made.
    fn port() -> BlockDefinition {
        BlockDefinition::cube([0.3, 0.3, 0.32])
            .with_face_colors(&[(FaceDirection::PositiveX, yellow())])
            .with_docking_faces(&[Some(FaceDirection::PositiveX)])
            .with_front_face(FaceDirection::PositiveX)
    }

    #[test]
    fn a_voxel_has_an_orientation_whatever_its_block_and_the_shape_in_it_is_the_shape_turned() {
        let stone = BlockDefinition::cube([0.5; 3]).with_shapes(vec![
            Shape::full(),
            Shape::half(DOWN),
            Shape::stair(FaceDirection::PositiveX),
        ]);
        let table = BlockTable::from_definitions(&[Some(&stone)]);
        // Orientation 0 is the shape as it is made; another is the shape turned by the turn with that number, for every state and every number.
        for state in 0..3 {
            let made = table.shape(table.model_of(0, state, 0)).clone();
            for (orientation, rotation) in LatticeRotation::all().into_iter().enumerate() {
                let model = table.model_of(0, state, orientation as u32);
                assert!(
                    table.shape(model).same_cells(&made.turned(rotation)),
                    "state {state} orientation {orientation}"
                );
            }
        }
        // A slab turned over is a top slab; a whole cube is a whole cube however it is turned and is as cheap.
        let over = orientation_carrying(DOWN, UP);
        assert!(
            table
                .shape(table.model_of(0, 1, over))
                .same_cells(&Shape::half(UP))
        );
        for orientation in 0..24 {
            assert!(table.is_opaque_cube(table.model_of(0, 0, orientation)));
        }
        // A number that is not an orientation is none (a world is read as it is found).
        assert_eq!(table.model_of(0, 1, 24), table.model_of(0, 1, 0));
        assert_eq!(table.model_of(0, 1, u32::MAX), table.model_of(0, 1, 0));
        // Unknown blocks are an opaque cube in every orientation, and so is a block with no definition.
        assert_eq!(table.model_of(9, 0, 5), table.model_of(9, 0, 0));
        assert!(table.is_opaque_cube(table.model_of(9, 3, 17)));
    }

    #[test]
    fn what_a_property_says_does_not_depend_on_the_orientation_and_the_faces_it_names_turn_with_it()
    {
        let table = BlockTable::from_definitions(&[Some(&port())]);
        let key = engine::DENSITY;
        let handle = table.handle(&key).unwrap();
        for orientation in 0..24 {
            assert_eq!(
                table.get(handle, table.model_of(0, 0, orientation)),
                table.get(handle, table.model_of(0, 0, 0))
            );
        }
        for (orientation, rotation) in LatticeRotation::all().into_iter().enumerate() {
            let turned_face = rotation.apply_face(FaceDirection::PositiveX);
            let turned = Some(turned_face);
            let o = orientation as u32;
            assert_eq!(table.docking_face(0, 0, o), turned, "{orientation}");
            assert_eq!(table.front_face(0, 0, o), turned);
            let materials = table
                .face_materials(0, 0, o)
                .expect("the port colours a face");
            let yellow_faces: Vec<FaceDirection> = FaceDirection::ALL
                .into_iter()
                .filter(|face| materials[usize::from(face.index())] != 0)
                .collect();
            assert_eq!(yellow_faces, [turned_face], "{orientation}");
        }
        // Every face a port can face is an orientation, and only the roll about it differs between the four that share it.
        for face in FaceDirection::ALL {
            let o = orientation_carrying(FaceDirection::PositiveX, face);
            assert_eq!(table.docking_face(0, 0, o), Some(face));
        }
        // A block that has none says none, and a block that is unknown too.
        let stone = BlockDefinition::cube([0.5; 3]);
        let table = BlockTable::from_definitions(&[Some(&stone)]);
        assert_eq!(table.docking_face(0, 0, 3), None);
        assert_eq!(table.docking_face(5, 0, 3), None);
    }

    #[test]
    fn the_joint_face_turns_with_the_voxel_and_is_not_the_docking_face_nor_the_axis() {
        // A block with a joint face and nothing else: a block that is a joint is not a docking port, and the other way about.
        let joint = BlockDefinition::cube([0.3; 3]).with_joint_face(FaceDirection::PositiveY);
        let table = BlockTable::from_definitions(&[Some(&joint), Some(&port())]);
        for (orientation, rotation) in LatticeRotation::all().into_iter().enumerate() {
            let o = orientation as u32;
            assert_eq!(
                table.joint_face(0, 0, o),
                Some(rotation.apply_face(FaceDirection::PositiveY)),
                "{orientation}"
            );
            assert_eq!(table.docking_face(0, 0, o), None);
            assert_eq!(table.axis_face(0, 0, o), None);
            assert_eq!(table.joint_face(1, 0, o), None);
        }
        // A joint end is placed like a log when it also has an axis, which is how the dev ball joint is made: both are set, and they do not disturb each other.
        let ball = BlockDefinition::cube([0.3; 3])
            .with_joint_face(FaceDirection::PositiveY)
            .with_axis_face(FaceDirection::PositiveY);
        let table = BlockTable::from_definitions(&[Some(&ball)]);
        assert_eq!(table.joint_face(0, 0, 0), Some(FaceDirection::PositiveY));
        assert_eq!(table.axis_face(0, 0, 0), Some(FaceDirection::PositiveY));
        assert_eq!(table.docking_face(0, 0, 0), None);
        assert_eq!(
            table.placement(0, 0),
            Placement::AlongPlacedFace(FaceDirection::PositiveY)
        );
        // A block with no joint face, and an unknown block, say none.
        let stone = BlockDefinition::cube([0.5; 3]);
        let table = BlockTable::from_definitions(&[Some(&stone)]);
        assert_eq!(table.joint_face(0, 0, 3), None);
        assert_eq!(table.joint_face(5, 0, 3), None);
    }

    #[test]
    fn the_joint_line_face_turns_with_the_voxel_and_is_a_property_of_its_own() {
        // A joint end whose hinge turns about the line along east and west, and one that has no hinge (a ball).
        let hinge = BlockDefinition::cube([0.3; 3])
            .with_joint_face(FaceDirection::PositiveY)
            .with_joint_line_face(FaceDirection::PositiveX);
        let ball = BlockDefinition::cube([0.3; 3]).with_joint_face(FaceDirection::PositiveY);
        let table = BlockTable::from_definitions(&[Some(&hinge), Some(&ball)]);
        for (orientation, rotation) in LatticeRotation::all().into_iter().enumerate() {
            let o = orientation as u32;
            assert_eq!(
                table.joint_line_face(0, 0, o),
                Some(rotation.apply_face(FaceDirection::PositiveX)),
                "{orientation}"
            );
            // (The end of the joint turns with the voxel too, and the hinge face does not stand in for the front, the axis or the docking face.)
            assert_eq!(
                table.joint_face(0, 0, o),
                Some(rotation.apply_face(FaceDirection::PositiveY))
            );
            assert_eq!(table.front_face(0, 0, o), None);
            assert_eq!(table.axis_face(0, 0, o), None);
            assert_eq!(table.docking_face(0, 0, o), None);
            assert_eq!(table.joint_line_face(1, 0, o), None);
        }
        // A block that is not a joint has none, and an unknown block has none.
        let stone = BlockDefinition::cube([0.5; 3]);
        let table = BlockTable::from_definitions(&[Some(&stone)]);
        assert_eq!(table.joint_line_face(0, 0, 3), None);
        assert_eq!(table.joint_line_face(5, 0, 3), None);
    }

    #[test]
    fn a_coloured_face_is_drawn_in_its_own_colour_and_the_other_faces_in_the_blocks_wherever_the_voxel_faces()
     {
        let stone = BlockDefinition::cube([0.5; 3]);
        let tinted = BlockDefinition::cube([0.6; 3]).with_state_colors(vec![[0.9; 3], [0.8; 3]]);
        let port = port();
        let table = BlockTable::from_definitions(&[Some(&stone), Some(&tinted), Some(&port)]);
        // The palette is the three blocks, then (past the room for blocks) the two state colours of the tinted one, and the yellow once.
        let palette = table.palette();
        let yellow_entry = BLOCK_COLOR_ROOM as u32 + 2;
        assert_eq!(palette.len(), BLOCK_COLOR_ROOM + 3);
        assert_eq!(palette[yellow_entry as usize], yellow());
        for face in FaceDirection::ALL {
            let o = orientation_carrying(FaceDirection::PositiveX, face);
            for other in FaceDirection::ALL {
                let wanted = if other == face { yellow_entry } else { 2 };
                assert_eq!(
                    table.material_of_face(2, 0, o, other),
                    wanted,
                    "marked {face:?}, looking at {other:?}"
                );
            }
        }
        // A block that marks nothing is drawn as it always was, whatever the face, and so is an unknown block.
        for face in FaceDirection::ALL {
            assert_eq!(table.material_of_face(0, 0, 7, face), 0);
            assert_eq!(
                table.material_of_face(1, 1, 7, face),
                table.material_of(1, 1)
            );
            assert_eq!(table.material_of_face(9999, 0, 7, face), 9999);
        }
        assert_eq!(table.face_materials(0, 0, 0), None);
        assert_eq!(table.color(2), [0.3, 0.3, 0.32]);
    }

    #[test]
    fn a_log_colours_both_its_ends_and_a_piston_only_its_front() {
        let ends = color_from_bytes([200, 180, 120]);
        let log = BlockDefinition::cube([0.4; 3])
            .with_face_colors(&[
                (FaceDirection::PositiveY, ends),
                (FaceDirection::NegativeY, ends),
            ])
            .with_axis_face(FaceDirection::PositiveY);
        let table = BlockTable::from_definitions(&[Some(&log), Some(&port())]);
        let sideways = orientation_carrying(FaceDirection::PositiveY, FaceDirection::PositiveX);
        let marked: Vec<FaceDirection> = FaceDirection::ALL
            .into_iter()
            .filter(|face| table.material_of_face(0, 0, sideways, *face) != 0)
            .collect();
        assert_eq!(marked, [FaceDirection::NegativeX, FaceDirection::PositiveX]);
        let piston: Vec<FaceDirection> = FaceDirection::ALL
            .into_iter()
            .filter(|face| table.material_of_face(1, 0, 0, *face) != 1)
            .collect();
        assert_eq!(piston, [FaceDirection::PositiveX]);
    }

    #[test]
    fn faces_of_a_block_with_state_colours_that_are_not_coloured_are_the_colour_of_the_state() {
        // A block that has both: its own coloured face is a palette entry after its state colours, and its other faces follow the state.
        let block = BlockDefinition::cube([0.5; 3])
            .with_state_colors(vec![[0.1; 3], [0.2; 3]])
            .with_shapes(vec![Shape::full(), Shape::full(), Shape::full()])
            .with_face_colors(&[(FaceDirection::PositiveY, yellow())]);
        let table = BlockTable::from_definitions(&[Some(&block)]);
        // The palette is the block, then (past the room for blocks) the two state colours and the yellow.
        assert_eq!(table.palette()[0], [0.5; 3]);
        assert_eq!(
            table.palette()[BLOCK_COLOR_ROOM..],
            [[0.1; 3], [0.2; 3], yellow()]
        );
        let first = BLOCK_COLOR_ROOM as u32;
        for (state, voxel) in [(0, first), (1, first + 1), (2, first)] {
            for face in FaceDirection::ALL {
                let wanted = if face == FaceDirection::PositiveY {
                    first + 2
                } else {
                    voxel
                };
                assert_eq!(table.material_of_face(0, state, 0, face), wanted);
            }
        }
    }

    #[test]
    fn a_colour_given_to_several_faces_or_blocks_is_one_palette_entry_in_the_order_of_blocks_then_faces()
     {
        let red = [1.0, 0.0, 0.0];
        let blue = [0.0, 0.0, 1.0];
        let first = BlockDefinition::cube([0.5; 3]).with_face_colors(&[
            (FaceDirection::PositiveZ, blue),
            (FaceDirection::NegativeX, red),
            (FaceDirection::PositiveX, blue),
        ]);
        let second =
            BlockDefinition::cube([0.6; 3]).with_face_colors(&[(FaceDirection::NegativeY, red)]);
        let table = BlockTable::from_definitions(&[Some(&first), Some(&second)]);
        // Two blocks, then (past the room for blocks) red (the first block's lowest face), then blue.
        assert_eq!(table.palette()[..2], [[0.5; 3], [0.6; 3]]);
        assert_eq!(table.palette()[BLOCK_COLOR_ROOM..], [red, blue]);
        let (red, blue) = (BLOCK_COLOR_ROOM as u32, BLOCK_COLOR_ROOM as u32 + 1);
        assert_eq!(
            table.face_materials(0, 0, 0),
            Some([red, blue, 0, 0, 0, blue])
        );
        assert_eq!(table.face_materials(1, 0, 0), Some([1, 1, red, 1, 1, 1]));
    }

    #[test]
    fn coloured_faces_turn_with_the_voxel_for_every_orientation() {
        let colours = [
            [0.1, 0.0, 0.0],
            [0.2, 0.0, 0.0],
            [0.3, 0.0, 0.0],
            [0.4, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            [0.6, 0.0, 0.0],
        ];
        let all: Vec<(FaceDirection, [f32; 3])> =
            FaceDirection::ALL.into_iter().zip(colours).collect();
        let block = BlockDefinition::cube([0.9; 3]).with_face_colors(&all);
        let table = BlockTable::from_definitions(&[Some(&block)]);
        for (orientation, rotation) in LatticeRotation::all().into_iter().enumerate() {
            for (made, colour) in all.iter().copied() {
                let turned = rotation.apply_face(made);
                let material = table.material_of_face(0, 0, orientation as u32, turned);
                assert_eq!(
                    table.palette()[material as usize],
                    colour,
                    "orientation {orientation}, made {made:?}"
                );
            }
        }
    }

    #[test]
    fn a_face_property_is_read_through_a_handle_as_a_number_and_asking_for_it_as_another_kind_is_refused()
     {
        let table = BlockTable::from_definitions(&[Some(&port())]);
        let handle = table.handle(&engine::FRONT_FACE).unwrap();
        assert_eq!(
            table.get_of(handle, 0, 0),
            2,
            "the east, as the code of a face"
        );
        let as_a_plain_number: PropertyKey<u8> =
            PropertyKey::new("engine:front_face", 0, "asked for as a plain number");
        assert!(matches!(
            table.handle(&as_a_plain_number),
            Err(PropertyError::WrongKind {
                declared: PropertyKind::Face,
                ..
            })
        ));
    }

    // ----- Pictures -----

    fn place(class: usize, layer: usize) -> TileRef {
        TileRef::new(class, layer).expect("a place for a picture")
    }

    /// A block with pictures: the top is tile (0, 1), the sides (1, 0) and the bottom (0, 0).
    fn pictured() -> BlockDefinition {
        BlockDefinition::cube([0.5; 3])
            .with_texture("test:stone".parse().unwrap())
            .with_pictures(FacePictures {
                top: place(0, 1),
                side: place(1, 0),
                bottom: place(0, 0),
            })
    }

    fn picture_on(
        table: &BlockTable,
        block: u32,
        orientation: u32,
        face: FaceDirection,
    ) -> FacePicture {
        let material = table.material_of_face(block, 0, orientation, face);
        FacePicture::from_word(table.palette_pictures()[material as usize])
            .unwrap_or_else(|| panic!("no picture on {face:?}"))
    }

    #[test]
    fn a_face_word_has_its_documented_bits_and_only_a_word_of_that_kind_is_a_picture() {
        let picture = FacePicture {
            tile: place(2, 200),
            across: FaceDirection::NegativeZ,
            up: FaceDirection::PositiveY,
            cut_out: false,
        };
        // 1 | class 2 << 1 | layer 200 << 3 | across 4 << 11 | up 3 << 14.
        assert_eq!(picture.word(), 1 + 4 + 1_600 + 8_192 + 49_152);
        assert_eq!(FacePicture::from_word(picture.word()), Some(picture));
        // Holes are bit 17, and nothing else moves.
        let with_holes = FacePicture {
            cut_out: true,
            ..picture
        };
        assert_eq!(with_holes.word(), picture.word() + (1 << 17));
        assert_eq!(FacePicture::from_word(with_holes.word()), Some(with_holes));
        for word in [0, 2, 1 << 18 | 1, 7 << 11 | 1, 6 << 14 | 1] {
            assert_eq!(FacePicture::from_word(word), None, "{word:#x}");
        }
        // Every place and every pair of directions comes back.
        for class in 0..4 {
            for layer in [0, 1, 128, 255] {
                for across in FaceDirection::ALL {
                    let picture = FacePicture {
                        tile: place(class, layer),
                        across,
                        up: FaceDirection::PositiveY,
                        cut_out: layer == 128,
                    };
                    assert_eq!(FacePicture::from_word(picture.word()), Some(picture));
                    assert!(picture.word() < 1 << 18);
                }
            }
        }
    }

    #[test]
    fn a_block_with_pictures_shows_its_top_its_sides_and_its_bottom_the_way_up_as_made() {
        use FaceDirection::{NegativeX, NegativeY, NegativeZ, PositiveX, PositiveY, PositiveZ};
        let table = BlockTable::from_definitions(&[Some(&pictured())]);
        // (face, tile, across, up): the table of the spec, written out.
        let wanted = [
            (PositiveX, place(1, 0), NegativeZ, PositiveY),
            (NegativeX, place(1, 0), PositiveZ, PositiveY),
            (PositiveY, place(0, 1), PositiveX, NegativeZ),
            (NegativeY, place(0, 0), NegativeX, NegativeZ),
            (PositiveZ, place(1, 0), PositiveX, PositiveY),
            (NegativeZ, place(1, 0), NegativeX, PositiveY),
        ];
        for (face, tile, across, up) in wanted {
            assert_eq!(
                picture_on(&table, 0, 0, face),
                FacePicture {
                    tile,
                    across,
                    up,
                    cut_out: false
                },
                "{face:?}"
            );
        }
    }

    #[test]
    fn the_picture_of_a_face_is_the_one_the_palette_has_for_it_in_every_orientation_and_none_where_there_is_a_colour()
     {
        // (A block with colours for its states puts entries between the blocks' and the pictures': the pictures are found after them.)
        let flat =
            BlockDefinition::cube([0.25; 3]).with_state_colors(vec![[0.1; 3], [0.2; 3], [0.3; 3]]);
        let table = BlockTable::from_definitions(&[Some(&pictured()), Some(&flat)]);
        for orientation in 0..ORIENTATION_COUNT as u32 {
            for face in FaceDirection::ALL {
                assert_eq!(
                    table.face_picture(0, 0, orientation, face),
                    Some(picture_on(&table, 0, orientation, face)),
                    "orientation {orientation}, {face:?}"
                );
                assert_eq!(table.face_picture(1, 0, orientation, face), None);
                // A block the table does not know is drawn as a flat colour too.
                assert_eq!(table.face_picture(77, 0, orientation, face), None);
            }
        }
    }

    /// The direction that is `first` crossed with `second`, for two axes that are not the same.
    fn cross(first: FaceDirection, second: FaceDirection) -> FaceDirection {
        let vector = |face: FaceDirection| {
            let mut vector = [0i32; 3];
            vector[face.axis()] = if face.is_positive() { 1 } else { -1 };
            vector
        };
        let (a, b) = (vector(first), vector(second));
        let crossed = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        FaceDirection::ALL
            .into_iter()
            .find(|face| vector(*face) == crossed)
            .expect("two axes cross to an axis")
    }

    #[test]
    fn however_a_block_is_turned_its_pictures_are_not_mirrored_the_top_is_where_up_went_and_the_sides_stand_on_it()
     {
        let table = BlockTable::from_definitions(&[Some(&pictured())]);
        for (orientation, rotation) in LatticeRotation::all().into_iter().enumerate() {
            let orientation = orientation as u32;
            let top_went_to = rotation.apply_face(FaceDirection::PositiveY);
            for face in FaceDirection::ALL {
                let picture = picture_on(&table, 0, orientation, face);
                // Right-handed: across, then up, then out: the picture is seen as it is drawn, never mirrored.
                assert_eq!(
                    cross(picture.across, picture.up),
                    face,
                    "orientation {orientation}, {face:?}"
                );
                // The picture of the top is on the face the top went to, the bottom's on the opposite, the sides' on the other four.
                let wanted = if face == top_went_to {
                    place(0, 1)
                } else if face == top_went_to.opposite() {
                    place(0, 0)
                } else {
                    place(1, 0)
                };
                assert_eq!(picture.tile, wanted, "orientation {orientation}, {face:?}");
                // A side's picture stands on the block's own bottom: its up is where the block's up went (so a log on its side has its grain along it).
                if face != top_went_to && face != top_went_to.opposite() {
                    assert_eq!(
                        picture.up, top_went_to,
                        "orientation {orientation}, {face:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_cube_of_one_picture_has_one_palette_entry_for_each_of_the_24_ways_a_picture_sits_on_a_face()
     {
        let one = BlockDefinition::cube([0.5; 3])
            .with_texture("test:stone".parse().unwrap())
            .with_pictures(FacePictures {
                top: place(0, 0),
                side: place(0, 0),
                bottom: place(0, 0),
            });
        let table = BlockTable::from_definitions(&[Some(&one)]);
        let pictures = table.palette_pictures();
        let with_picture = pictures.iter().filter(|word| **word != 0).count();
        assert_eq!(with_picture, 24, "6 directions across, 4 up from each");
        // A palette entry is a colour and a picture, and the two lists are the same length; the first entries (the block) have no picture.
        assert_eq!(table.palette().len(), pictures.len());
        assert_eq!(pictures[0], 0);
        // Every orientation of every face is one of the 24, and the same colour all through.
        for orientation in 0..24 {
            for face in FaceDirection::ALL {
                let material = table.material_of_face(0, 0, orientation, face);
                assert!(pictures[material as usize] != 0);
                assert_eq!(table.palette()[material as usize], [0.5; 3]);
            }
        }
    }

    #[test]
    fn a_face_with_a_picture_has_the_colour_it_would_have_flat_and_the_same_colour_and_picture_are_one_entry()
     {
        let top_gold = [1.0, 0.8, 0.0];
        let gilded = pictured().with_face_colors(&[(FaceDirection::PositiveY, top_gold)]);
        let tinted = pictured()
            .with_state_colors(vec![[0.1; 3], [0.2; 3]])
            .with_shapes(vec![Shape::full(), Shape::full()]);
        let table =
            BlockTable::from_definitions(&[Some(&gilded), Some(&tinted), Some(&pictured())]);
        let palette = table.palette();
        let colour =
            |block, state, face| palette[table.material_of_face(block, state, 0, face) as usize];
        // The top is gold and the sides the block's own colour; each has its picture.
        assert_eq!(colour(0, 0, FaceDirection::PositiveY), top_gold);
        assert_eq!(colour(0, 0, FaceDirection::PositiveX), [0.5; 3]);
        // A block with state colours shows the colour of the state under its pictures.
        assert_eq!(colour(1, 0, FaceDirection::PositiveX), [0.1; 3]);
        assert_eq!(colour(1, 1, FaceDirection::PositiveX), [0.2; 3]);
        // The same colour with the same picture is one entry, from block to block.
        assert_eq!(
            table.material_of_face(0, 0, 0, FaceDirection::PositiveX),
            table.material_of_face(2, 0, 0, FaceDirection::PositiveX)
        );
        assert_ne!(
            table.material_of_face(0, 0, 0, FaceDirection::PositiveY),
            table.material_of_face(2, 0, 0, FaceDirection::PositiveY),
            "gold is not the block's colour"
        );
    }

    #[test]
    fn blocks_without_pictures_have_no_picture_entries_and_are_drawn_as_before() {
        let plain = BlockDefinition::cube([0.5; 3]);
        let table = BlockTable::from_definitions(&[Some(&plain)]);
        assert!(table.palette_pictures().iter().all(|word| *word == 0));
        assert_eq!(table.palette().len(), table.palette_pictures().len());
        assert_eq!(table.face_materials(0, 0, 3), None);
        for face in FaceDirection::ALL {
            assert_eq!(table.material_of_face(0, 0, 5, face), 0);
        }
    }

    #[test]
    fn how_a_block_is_placed_is_read_from_its_definition() {
        let plain = BlockDefinition::cube([0.5; 3]);
        let log = BlockDefinition::cube([0.4; 3]).with_axis_face(FaceDirection::PositiveY);
        let table = BlockTable::from_definitions(&[Some(&plain), Some(&log), Some(&port())]);
        assert_eq!(table.placement(0, 0), Placement::Fixed);
        assert_eq!(
            table.placement(1, 0),
            Placement::AlongPlacedFace(FaceDirection::PositiveY)
        );
        assert_eq!(
            table.placement(2, 0),
            Placement::FrontToPlayer(FaceDirection::PositiveX)
        );
        assert_eq!(table.placement(9, 0), Placement::Fixed, "an unknown block");
        // A block with both has its line along the face it is put against and its front to the player's side.
        let both = BlockDefinition::cube([0.5; 3])
            .with_front_face(FaceDirection::PositiveX)
            .with_axis_face(FaceDirection::PositiveY);
        let table = BlockTable::from_definitions(&[Some(&both)]);
        assert_eq!(
            table.placement(0, 0),
            Placement::AlongPlacedFaceFacingPlayer {
                axis: FaceDirection::PositiveY,
                front: FaceDirection::PositiveX
            }
        );
    }

    #[test]
    fn shapes_turned_to_the_same_are_one_shape_and_the_table_does_not_grow_with_them() {
        // A whole cube in 24 orientations is one shape: the pool holds the shape once.
        let cubes = BlockTable::of_cubes(&[true, true, true, true]);
        assert_eq!(cubes.shapes.len(), 1);
        // A slab has six distinct standings, and a stair twelve (counted by the cells they fill).
        let distinct = |table: &BlockTable| {
            table
                .shapes
                .iter()
                .map(Shape::cell_key)
                .collect::<std::collections::HashSet<_>>()
                .len()
        };
        let slab = BlockTable::from_definitions(&[Some(
            &BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::half(DOWN)]),
        )]);
        assert_eq!(distinct(&slab), 6 + 1, "the six slabs and the unknown cube");
        let stair = BlockTable::from_definitions(&[Some(
            &BlockDefinition::cube([0.5; 3])
                .with_shapes(vec![Shape::stair(FaceDirection::PositiveX)]),
        )]);
        assert_eq!(
            distinct(&stair),
            12 + 1,
            "the twelve stairs and the unknown cube"
        );
    }

    // ---- behaves_as: what a changed table changes for what reads how blocks behave ----

    /// A table of air, stone (three states), glass and a block with no definition, with `change` made to the definition of stone.
    fn table_with_stone(change: impl Fn(BlockDefinition) -> BlockDefinition) -> BlockTable {
        let air = BlockDefinition::air();
        let stone = change(BlockDefinition::cube([0.5; 3]).with_shapes(vec![
            Shape::full(),
            Shape::half(DOWN),
            Shape::half(UP),
        ]));
        let glass = BlockDefinition::cube([0.7, 0.9, 1.0])
            .with_sight_through(true)
            .with_light_through(true);
        BlockTable::from_definitions(&[Some(&air), Some(&stone), Some(&glass), None])
    }

    /// The blocks of a table that are not what they are in another, to a rule that reads how they behave. (Asked block by block, and by the one call that asks them
    /// all, which must say the same.)
    fn blocks_that_differ(first: &BlockTable, second: &BlockTable) -> Vec<u32> {
        let one_by_one: Vec<u32> = (0..4)
            .filter(|&block| !first.behaves_as(second, block))
            .collect();
        assert_eq!(first.blocks_that_behave_otherwise_in(second), one_by_one);
        one_by_one
    }

    #[test]
    fn a_table_behaves_as_itself_and_as_one_made_from_the_same_definitions() {
        let table = table_with_stone(|stone| stone);
        assert_eq!(blocks_that_differ(&table, &table), Vec::<u32>::new());
        assert_eq!(
            blocks_that_differ(&table, &table_with_stone(|stone| stone)),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn what_a_block_is_drawn_as_is_not_how_it_behaves() {
        let table = table_with_stone(|stone| stone);
        // Its colour, the colour of a state, a colour of a face, the way it is drawn where it is seen through: every one of them is the renderer's alone.
        for painted in [
            table_with_stone(|stone| stone.with_face_colors(&[(UP, [1.0, 0.0, 0.0])])),
            table_with_stone(|stone| stone.with_transparency(Transparency::Glass)),
            table_with_stone(|stone| {
                stone.with_state_colors(vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
            }),
            table_with_stone(|_| {
                BlockDefinition::cube([0.1, 0.2, 0.3]).with_shapes(vec![
                    Shape::full(),
                    Shape::half(DOWN),
                    Shape::half(UP),
                ])
            }),
        ] {
            assert_eq!(blocks_that_differ(&table, &painted), Vec::<u32>::new());
        }
    }

    #[test]
    fn a_changed_shape_or_state_or_property_or_light_is_a_change_of_that_block_alone() {
        let density = || key_id("engine:density");
        let table = table_with_stone(|stone| stone);
        let changed: Vec<(&str, BlockTable)> = vec![
            (
                "a shape of a state",
                table_with_stone(|stone| {
                    stone.with_shapes(vec![Shape::full(), Shape::half(UP), Shape::half(UP)])
                }),
            ),
            (
                "another number of states",
                table_with_stone(|stone| stone.with_shapes(vec![Shape::full(), Shape::half(DOWN)])),
            ),
            (
                "a property",
                table_with_stone(|stone| stone.with_property_value(density(), 2000)),
            ),
            (
                "a property of one state",
                table_with_stone(|stone| stone.with_state_property_value(2, density(), 2000)),
            ),
            (
                "a face of the docking",
                table_with_stone(|stone| stone.with_docking_faces(&[Some(UP)])),
            ),
            (
                "what light does",
                table_with_stone(|stone| stone.with_light_through(true)),
            ),
            (
                "what sight does",
                table_with_stone(|stone| stone.with_sight_through(true)),
            ),
        ];
        for (what, other) in &changed {
            assert_eq!(blocks_that_differ(&table, other), [1], "{what}");
            // (And the same the other way round.)
            assert_eq!(blocks_that_differ(other, &table), [1], "{what}, reversed");
        }
    }

    #[test]
    fn a_shape_that_moved_inside_the_voxel_is_a_change_though_it_hides_and_lights_and_passes_what_it_did()
     {
        // Two posts that touch no face of the voxel: neither hides anything, and light and sight pass both alike, so only the shape tells them apart (it is what a body
        // collides with).
        let post = |first: u8| {
            Shape::from_boxes(&[crate::ShapeBox {
                min: [first, 1, first],
                max: [first + 2, 6, first + 2],
            }])
        };
        let with_post = |first: u8| table_with_stone(|stone| stone.with_shapes(vec![post(first)]));
        assert_eq!(
            blocks_that_differ(&with_post(2), &with_post(2)),
            Vec::<u32>::new()
        );
        assert_eq!(blocks_that_differ(&with_post(2), &with_post(3)), [1]);
    }

    #[test]
    fn a_block_one_table_has_no_definition_for_is_the_unknown_cube_and_is_the_same_only_as_what_behaves_as_that()
     {
        let air = BlockDefinition::air();
        let cube = BlockDefinition::cube([0.5; 3]);
        let slab = BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::half(DOWN)]);
        let short = BlockTable::from_definitions(&[Some(&air), Some(&cube)]);
        let long_with_cube = BlockTable::from_definitions(&[Some(&air), Some(&cube), Some(&cube)]);
        let long_with_slab = BlockTable::from_definitions(&[Some(&air), Some(&cube), Some(&slab)]);
        assert!(short.behaves_as(&long_with_cube, 0) && short.behaves_as(&long_with_cube, 1));
        // Block 2 is the unknown cube to the short table. A plain cube is that, to everything that reads how a block behaves, and a slab is not.
        assert!(short.behaves_as(&long_with_cube, 2));
        assert!(long_with_cube.behaves_as(&short, 2));
        assert!(!short.behaves_as(&long_with_slab, 2));
        assert!(!long_with_slab.behaves_as(&short, 2));
        // Blocks neither has are the unknown block in both.
        assert!(short.behaves_as(&long_with_slab, 3));
        // A block with no definition is the unknown cube, in a table that has an entry for it and in one that has none.
        let with_none = BlockTable::from_definitions(&[Some(&air), Some(&cube), None]);
        assert!(with_none.behaves_as(&short, 2) && short.behaves_as(&with_none, 2));
        assert!(!with_none.behaves_as(&long_with_slab, 2));
    }

    #[test]
    fn tables_that_declare_other_properties_do_not_behave_alike_at_all() {
        let mut schema = PropertySchema::new();
        schema
            .declare(
                PropertyKey::new("tests:extra", 0u8, "a property the other table lacks")
                    .declaration(),
            )
            .unwrap();
        let air = BlockDefinition::air();
        let with = BlockTable::try_from_definitions(&schema, &[Some(&air)]).unwrap();
        let without = BlockTable::from_definitions(&[Some(&air)]);
        assert!(!with.behaves_as(&without, 0));
        assert!(!without.behaves_as(&with, 0));
    }
}
