//! The sections the engine itself defines. Every other section in a world file belongs to a plugin
//! and is carried as opaque bytes.
//!
//! All of them are at version 2, except `engine:entities` and `engine:grids`, which are at version 3 (the sections that hold poses), and
//! `engine:generators`, which is at version 3. A coordinate in any of them is three wide integers (up to 128 bits each), which is what changed in these
//! versions; a file from before is refused, not read (nothing was released, and nothing older is kept readable). A file has either `engine:levels`, or a
//! `engine:generators` and an `engine:override_bricks`, which describe its one level. They are listed here in the order they are written.
//!
//! - `engine:header`: world seed (`u64`), engine version text.
//! - `engine:registries`: for each registry kind, the identifiers of its entries in file-id order.
//!   Everything else in the file refers to content by file id, an index into one of these tables.
//! - `engine:channels`: the grid layout: for each channel its identifier, default value and what its
//!   values mean (a plain number, or an id from a named registry).
//! - `engine:generators`: the default terrain generator, the assignment cube level and the leaves of
//!   the generator-assignment octree. Each leaf is one number (generator file id plus
//!   one, 0 = none, times 128, plus the cube level), in Morton order: the leaves tile the whole space, so
//!   where each one is follows from the levels before it.
//! - `engine:generator_recipes`: the terrain generators that are data: for each, in the order they were added to the world, its instance name (the name it has in
//!   the table of generators), its family (code that makes generators from parameters) and the parameters as bytes whose form the family decides. Written only
//!   when the world has any (so a world without them is byte for byte what it was before recipes), and also in a world description, since a client makes the same
//!   generators from them. A generator whose family is not here is a placeholder, and its recipe is kept.
//! - `engine:levels`: the world's levels in order, the first being the main level where players start.
//!   Per level: its identifier, its generator setup (as the payload of `engine:generators`) and
//!   its edited bricks (as the payload of `engine:override_bricks`).
//! - `engine:entities`: the entity counter, then every entity in order of id: its id, kind, pose, a byte that says whether
//!   a world-space fallback pose follows (1 for an entity in the frame of a ship: where it is in the world, so that it is not lost if
//!   the ship is, 0 for any other), and its
//!   components by identifier as the bytes their codecs made. An entity aboard a ship is written in the ship's frame. Written only when the world has entities or has
//!   had any (so a world without them is byte for byte what it was before entities), and not in a world
//!   description. Entities of kinds nobody has, and components nobody knows, are kept as they are.
//! - `engine:grids`: the counter that ship ids come from and the one that the numbers of ship files come from, then each ship in order of
//!   id (its level, where it was, the bricks it touched, and its file: the number of the write and the checksum of the bytes), then the
//!   ids that were retired by a split or a merge and
//!   the ships that took their places, then, only if there are any, the pairs of ships that are coupled by their joint ends (a count, and the two ids of each pair, the lower
//!   first, in order), and after them, only if any is rigid (`/joint immobilize`), the same of the pairs that are (a count, then the pairs, each one of those). A coupling is derived from the blocks and places, and only which pairs there were is saved: the joint is made again when both ships are in memory and their ends
//!   are together. The voxels of the ships are in files of their own. Written only when the world has had ships (so a
//!   world without them is byte for byte what it was before ships).
//! - `engine:clock`: the ticks since the world was made (a varint), a twentieth of a second each. Written only when it is not zero (so a world that has not
//!   ticked is byte for byte what it was before the clock), and not in a world description. Planets on rails are a function of it.
//! - `engine:override_bricks`: the bricks that replace generated terrain, sorted by coordinate. (Files
//!   written before levels existed; newer files keep them inside `engine:levels`.)

use namespaced_id::NamespacedId;
use region_octree::BrickCube;
use voxel_grid::{Brick, ChannelValueKind};
use voxel_space::BrickCoordinate;

use std::collections::BTreeMap;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use entities::{ComponentBag, Entity, EntityError, EntityStore};
use protocol::{
    EntityId, read_brick_box, read_brick_coordinate, read_entity_pose, read_grid_pose,
    write_brick_box, write_brick_coordinate, write_entity_pose, write_grid_pose,
};
use voxel_space::{BrickBox, EntityPose, GridId, GridPose, LatticeRotation, LatticeTransform};

/// The version of the sections that hold no pose and no assignment of generators (the header, the registries, the channels, the levels, the clock, the
/// override bricks and the recipes) that this program writes and reads: 2, in which a coordinate in them is three wide integers.
pub const SUPPORTED_VERSION: u32 = 2;

/// The version of the sections that hold poses (`engine:entities`, `engine:grids` and a ship file's flight) that this program writes and reads: 4, in which the offset of a
/// position in its brick and the speeds of a ship are `f64` (3 had them `f32`, with a coordinate of three wide integers; 2 had `f64` orientations; 1 had `f32`).
pub const POSES_VERSION: u32 = 4;

/// The version of a ship file's `engine:grid_terrain` that this program writes and reads: 3, in which the mass is an `f64` (2 had it an `f32`; it was written at the version of
/// the plain sections, [`SUPPORTED_VERSION`], then).
pub const TERRAIN_VERSION: u32 = 3;

/// The version of `engine:grid_terrain` for a planet that has air: [`TERRAIN_VERSION`] with the radius the air reaches to after the mass, an `f64`. A planet with none is
/// written at [`TERRAIN_VERSION`], as before there was air.
pub const TERRAIN_WITH_AIR_VERSION: u32 = 4;

/// The version of a ship file's `engine:rail` that this program writes and reads: 3, in which the elements of an orbit (the normal's three numbers, the radius, the period, the
/// phase, the ratio and the periapsis) are wide numbers of any width from 128 bits, each in the one saved form of `wide_float` (2 had them `f64`s, and 1 had circles only; neither
/// is read: there is no upgrade, so when the first release makes this the first version the numbering can start again).
pub const RAIL_VERSION: u32 = 3;

/// The version of `engine:generators` that this program writes and reads: 3, in which a leaf's level has seven bits (levels run to 116).
pub const GENERATORS_VERSION: u32 = 3;

/// Whether this program can read the section `identifier` at this version.
pub fn reads_version(identifier: &NamespacedId, version: u32) -> bool {
    if *identifier == generators_id() {
        version == GENERATORS_VERSION
    } else if *identifier == entities_id() || *identifier == grids_id() {
        version == POSES_VERSION
    } else {
        version == SUPPORTED_VERSION
    }
}

pub fn header_id() -> NamespacedId {
    engine_id("header")
}
pub fn registries_id() -> NamespacedId {
    engine_id("registries")
}
pub fn channels_id() -> NamespacedId {
    engine_id("channels")
}
pub fn generators_id() -> NamespacedId {
    engine_id("generators")
}
pub fn override_bricks_id() -> NamespacedId {
    engine_id("override_bricks")
}
pub fn levels_id() -> NamespacedId {
    engine_id("levels")
}
pub fn entities_id() -> NamespacedId {
    engine_id("entities")
}
pub fn grids_id() -> NamespacedId {
    engine_id("grids")
}
pub fn clock_id() -> NamespacedId {
    engine_id("clock")
}
pub fn universe_time_id() -> NamespacedId {
    engine_id("universe_time")
}
pub fn sky_calendar_id() -> NamespacedId {
    engine_id("sky_calendar")
}
pub fn generator_recipes_id() -> NamespacedId {
    engine_id("generator_recipes")
}
pub fn secret_fingerprints_id() -> NamespacedId {
    engine_id("secret_fingerprints")
}

/// The payload of `engine:secret_fingerprints`: a count, then the 32 bytes of each, in the order the world came to use the secrets.
pub fn encode_secret_fingerprints(fingerprints: &[[u8; 32]]) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(fingerprints.len() as u64);
    for fingerprint in fingerprints {
        writer.write_raw(fingerprint);
    }
    writer.into_bytes()
}

/// The fingerprints of a payload. None at all (the section is not written then) and the same one twice are refused.
pub fn decode_secret_fingerprints(payload: &[u8]) -> Result<Vec<[u8; 32]>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let count = reader.read_count(32)?;
    let mut fingerprints: Vec<[u8; 32]> = Vec::with_capacity(count);
    for _ in 0..count {
        let fingerprint = reader
            .read_raw(32)?
            .try_into()
            .expect("the length that was read");
        if fingerprints.contains(&fingerprint) {
            return Err(DecodeError::Invalid("a fingerprint is there twice"));
        }
        fingerprints.push(fingerprint);
    }
    reader.finish()?;
    if fingerprints.is_empty() {
        return Err(DecodeError::Invalid("there are no fingerprints"));
    }
    Ok(fingerprints)
}

/// A terrain generator that is data: the name it has in the world's table of generators, the family that makes it, and the parameters it makes it from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratorRecipe {
    pub instance: NamespacedId,
    pub family: NamespacedId,
    pub parameters: Vec<u8>,
}

/// The payload of `engine:generator_recipes`: a count, then for each recipe its instance name, its family and its parameters (length-prefixed bytes).
pub fn encode_generator_recipes(recipes: &[GeneratorRecipe]) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(recipes.len() as u64);
    for recipe in recipes {
        writer.write_identifier(&recipe.instance);
        writer.write_identifier(&recipe.family);
        writer.write_bytes(&recipe.parameters);
    }
    writer.into_bytes()
}

/// The recipes of a payload, in the order they were written. Two recipes for one instance are refused.
pub fn decode_generator_recipes(payload: &[u8]) -> Result<Vec<GeneratorRecipe>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    // (An instance name and a family name are at least a byte each, and the parameters' length is one.)
    let count = reader.read_count(3)?;
    let mut recipes: Vec<GeneratorRecipe> = Vec::with_capacity(count);
    for _ in 0..count {
        let recipe = GeneratorRecipe {
            instance: reader.read_identifier()?,
            family: reader.read_identifier()?,
            parameters: reader.read_bytes()?.to_vec(),
        };
        if recipes
            .iter()
            .any(|earlier| earlier.instance == recipe.instance)
        {
            return Err(DecodeError::Invalid("a generator has two recipes"));
        }
        recipes.push(recipe);
    }
    reader.finish()?;
    Ok(recipes)
}

/// The payload of `engine:clock`: the ticks since the world was made, as a varint.
pub fn encode_clock(ticks: u64) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(ticks);
    writer.into_bytes()
}

pub fn decode_clock(payload: &[u8]) -> Result<u64, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let ticks = reader.read_varint()?;
    reader.finish()?;
    Ok(ticks)
}

/// The payload of `engine:sky_calendar`: the first and the last second from time 0 that the sky's computed series are good for.
pub fn encode_sky_calendar(first: i64, last: i64) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_signed_varint(first);
    writer.write_signed_varint(last);
    writer.into_bytes()
}

/// `(first, last)`: see [`encode_sky_calendar`].
pub fn decode_sky_calendar(payload: &[u8]) -> Result<(i64, i64), DecodeError> {
    let mut reader = ByteReader::new(payload);
    let first = reader.read_signed_varint()?;
    let last = reader.read_signed_varint()?;
    reader.finish()?;
    Ok((first, last))
}

/// The payload of `engine:universe_time`: how many ticks the elapsed time is ahead of play time, the sky date ahead of the elapsed time, and, only if the sky has ever
/// been set back, the elapsed time it was last set back at.
pub fn encode_universe_time(elapsed_ahead: i64, sky_ahead: i64, sky_set_back_at: u64) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_signed_varint(elapsed_ahead);
    writer.write_signed_varint(sky_ahead);
    if sky_set_back_at != 0 {
        writer.write_varint(sky_set_back_at);
    }
    writer.into_bytes()
}

/// `(elapsed_ahead, sky_ahead, sky_set_back_at)`: see [`encode_universe_time`].
pub fn decode_universe_time(payload: &[u8]) -> Result<(i64, i64, u64), DecodeError> {
    let mut reader = ByteReader::new(payload);
    let elapsed_ahead = reader.read_signed_varint()?;
    let sky_ahead = reader.read_signed_varint()?;
    let mut sky_set_back_at = 0;
    if !reader.remaining().is_empty() {
        sky_set_back_at = reader.read_varint()?;
        // (Nothing is not written, so a nought here is not what a world writes.)
        if sky_set_back_at == 0 {
            return Err(DecodeError::Invalid(
                "a sky that was never set back says nothing of when",
            ));
        }
    }
    reader.finish()?;
    Ok((elapsed_ahead, sky_ahead, sky_set_back_at))
}

/// Whether a world's entities are worth a section: it has some, or has had some (the counter says so).
pub fn entities_are_saved(store: &EntityStore) -> bool {
    !store.is_empty() || store.next_id() != 1
}

/// The entities of a store as the section, for a store in which none is in the frame of a ship.
pub fn encode_entities(store: &EntityStore) -> Vec<u8> {
    encode_entities_with(store, |_| None)
}

/// The entities of a store as the section. `fallback_of` says, for an entity in the frame of a ship, where it is in the world (a pose in
/// the root grid of a level), which is written with it; for one that is not, or for which it says nothing, no place is written.
pub fn encode_entities_with(
    store: &EntityStore,
    fallback_of: impl Fn(&Entity) -> Option<EntityPose>,
) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(store.next_id());
    writer.write_varint(store.len() as u64);
    for entity in store.iter() {
        writer.write_varint(entity.id.get());
        writer.write_identifier(&entity.kind);
        write_entity_pose(&mut writer, &entity.pose);
        let fallback = fallback_of(entity).filter(|place| {
            place.grid.root_level().is_some() && entity.pose.grid.root_level().is_none()
        });
        match fallback {
            Some(place) => {
                writer.write_u8(1);
                write_entity_pose(&mut writer, &place);
            }
            None => writer.write_u8(0),
        }
        entity.components.write(&mut writer);
    }
    writer.into_bytes()
}

/// The entities of the section, without the places they would be put at if their ships were lost.
pub fn decode_entities(payload: &[u8]) -> Result<EntityStore, DecodeError> {
    decode_entities_with_fallbacks(payload).map(|(store, _)| store)
}

/// The entities of the section, and for each one in the frame of a ship that has one the place in the world it was saved at.
pub fn decode_entities_with_fallbacks(
    payload: &[u8],
) -> Result<(EntityStore, BTreeMap<EntityId, EntityPose>), DecodeError> {
    let mut reader = ByteReader::new(payload);
    let next_id = reader.read_varint()?;
    // An id, a kind, a pose, the fallback byte and a component count.
    let count = reader.read_count(40)?;
    let mut entities = Vec::with_capacity(count);
    let mut fallbacks = BTreeMap::new();
    for _ in 0..count {
        let id = EntityId::new(reader.read_varint()?);
        let kind = reader.read_identifier()?;
        let pose = read_entity_pose(&mut reader)?;
        match reader.read_u8()? {
            0 => {}
            1 => {
                let place = read_entity_pose(&mut reader)?;
                if place.grid.root_level().is_none() {
                    return Err(DecodeError::Invalid(
                        "the place an entity falls back to is not in a level",
                    ));
                }
                if pose.grid.root_level().is_some() {
                    return Err(DecodeError::Invalid(
                        "an entity that is in a level has a place to fall back to",
                    ));
                }
                fallbacks.insert(id, place);
            }
            _ => {
                return Err(DecodeError::Invalid(
                    "an entity has a fallback place flag that is neither 0 nor 1",
                ));
            }
        }
        let components = ComponentBag::read(&mut reader)?;
        entities.push(Entity {
            id,
            kind,
            pose,
            components,
        });
    }
    reader.finish()?;
    let store = EntityStore::restore(next_id, entities).map_err(|error| {
        DecodeError::Invalid(match error {
            EntityError::UnorderedEntities => "the entities are not in order of id, each once",
            _ => "an entity id is not below the saved counter",
        })
    })?;
    Ok((store, fallbacks))
}

/// A ship as the world file lists it: enough to know where it is and which file holds it, without reading the file.
#[derive(Clone, Debug, PartialEq)]
pub struct GridRecord {
    pub id: GridId,
    /// The name of the level it is in.
    pub level: NamespacedId,
    pub pose: GridPose,
    pub bounds: Option<BrickBox>,
    /// The box of the bricks it has in its own coordinates ([`crate::ParkedGrid::extent`]).
    pub extent: Option<BrickBox>,
    /// The number of the write that made its file (the file is named for it and the ship), and the checksum of the file's bytes.
    pub serial: u64,
    pub checksum: u32,
    pub waits_for_those_aboard: bool,
    /// The ship is a planet (has terrain).
    pub has_terrain: bool,
    /// The ship was on a rail when it was put away (see [`crate::ParkedGrid::on_a_rail`]).
    pub on_a_rail: bool,
}

/// The section of ships: the counter, the ships, and the ids that were retired.
#[derive(Clone, Debug, PartialEq)]
pub struct GridsRecord {
    pub next: u64,
    /// The number the next file of a ship will have.
    pub next_serial: u64,
    pub ships: Vec<GridRecord>,
    pub tombstones: Vec<(GridId, Vec<(GridId, LatticeTransform)>)>,
    /// The pairs of ships that were coupled by their joint ends, the lower id first, in order, each once: both ships are in `ships`.
    pub couplings: Vec<(GridId, GridId)>,
    /// The pairs among them that were made rigid at the turn they had, the lower id first, in order, each once: each is one of `couplings`.
    pub immobilized: Vec<(GridId, GridId)>,
}

/// Whether a ship id is one a world has given out.
fn is_allocated_below(id: GridId, next: u64) -> bool {
    (GridId::FIRST_ALLOCATED..next).contains(&id.get())
}

pub fn encode_grids(record: &GridsRecord) -> Vec<u8> {
    let rotations = LatticeRotation::all();
    let mut writer = ByteWriter::new();
    writer.write_varint(record.next);
    writer.write_varint(record.next_serial);
    writer.write_varint(record.ships.len() as u64);
    for ship in &record.ships {
        writer.write_varint(ship.id.get());
        writer.write_identifier(&ship.level);
        write_grid_pose(&mut writer, &ship.pose);
        match ship.bounds {
            Some(bounds) => {
                writer.write_u8(1);
                write_brick_box(&mut writer, bounds);
            }
            None => writer.write_u8(0),
        }
        writer.write_varint(ship.serial);
        writer.write_u32(ship.checksum);
        // The flags of the ship: the first is that it waits for those aboard, the second that it has terrain, the third that it was on a rail, the fourth that the box of
        // its own bricks follows. (A file from before the second, the third or the fourth reads as it is: a flag it does not have is not set.)
        writer.write_u8(
            u8::from(ship.waits_for_those_aboard)
                | (u8::from(ship.has_terrain) << 1)
                | (u8::from(ship.on_a_rail) << 2)
                | (u8::from(ship.extent.is_some()) << 3),
        );
        if let Some(extent) = ship.extent {
            write_brick_box(&mut writer, extent);
        }
    }
    writer.write_varint(record.tombstones.len() as u64);
    for (id, successors) in &record.tombstones {
        writer.write_varint(id.get());
        writer.write_varint(successors.len() as u64);
        for (successor, transform) in successors {
            writer.write_varint(successor.get());
            let rotation = rotations
                .iter()
                .position(|candidate| *candidate == transform.rotation)
                .expect("every rotation is one of the 24");
            writer.write_u8(rotation as u8);
            for component in transform.offset {
                writer.write_wide_signed(component);
            }
        }
    }
    // The coupled pairs are written only when there are any (so a world without any is byte for byte what it was before they were saved): a count, then each pair's two ids.
    if !record.couplings.is_empty() {
        writer.write_varint(record.couplings.len() as u64);
        for (first, second) in &record.couplings {
            writer.write_varint(first.get());
            writer.write_varint(second.get());
        }
        // The pairs that are rigid, after them and only if there are any (so a world with none is byte for byte what it was before they were saved): a count, then each pair's two ids.
        if !record.immobilized.is_empty() {
            writer.write_varint(record.immobilized.len() as u64);
            for (first, second) in &record.immobilized {
                writer.write_varint(first.get());
                writer.write_varint(second.get());
            }
        }
    }
    writer.into_bytes()
}

pub fn decode_grids(payload: &[u8]) -> Result<GridsRecord, DecodeError> {
    let rotations = LatticeRotation::all();
    let mut reader = ByteReader::new(payload);
    let next = reader.read_varint()?;
    if next < GridId::FIRST_ALLOCATED {
        return Err(DecodeError::Invalid(
            "the counter of ship ids is below the first ship id",
        ));
    }
    let next_serial = reader.read_varint()?;
    // An id, a level, a pose, a flag, a serial number, a checksum and the flags.
    let count = reader.read_count(40)?;
    let mut ships: Vec<GridRecord> = Vec::with_capacity(count);
    for _ in 0..count {
        let id = GridId::new(reader.read_varint()?);
        if !is_allocated_below(id, next) {
            return Err(DecodeError::Invalid(
                "a ship has an id the world has not given out",
            ));
        }
        if ships.last().is_some_and(|previous| previous.id >= id) {
            return Err(DecodeError::Invalid(
                "the ships are not in order of id, each once",
            ));
        }
        let level = reader.read_identifier()?;
        let pose = read_grid_pose(&mut reader)?;
        let bounds = match reader.read_u8()? {
            0 => None,
            1 => Some(read_brick_box(&mut reader)?),
            _ => return Err(DecodeError::Invalid("a bounds flag is neither 0 nor 1")),
        };
        let serial = reader.read_varint()?;
        if serial >= next_serial {
            return Err(DecodeError::Invalid(
                "a ship has a file with a number that has not been given out",
            ));
        }
        let checksum = reader.read_u32()?;
        let flags = reader.read_u8()?;
        if flags > 0b1111 {
            return Err(DecodeError::Invalid(
                "the flags of a ship are more than the four there are",
            ));
        }
        let (waits_for_those_aboard, has_terrain, on_a_rail) =
            (flags & 0b001 != 0, flags & 0b010 != 0, flags & 0b100 != 0);
        let extent = if flags & 0b1000 != 0 {
            Some(read_brick_box(&mut reader)?)
        } else {
            None
        };
        ships.push(GridRecord {
            id,
            level,
            pose,
            bounds,
            extent,
            serial,
            checksum,
            waits_for_those_aboard,
            has_terrain,
            on_a_rail,
        });
    }
    // An id, and a count of the ships that took its place.
    let count = reader.read_count(2)?;
    let mut tombstones: Vec<(GridId, Vec<(GridId, LatticeTransform)>)> = Vec::with_capacity(count);
    for _ in 0..count {
        let id = GridId::new(reader.read_varint()?);
        if !is_allocated_below(id, next) {
            return Err(DecodeError::Invalid(
                "a retired id is one the world has not given out",
            ));
        }
        if tombstones
            .last()
            .is_some_and(|(previous, _)| *previous >= id)
        {
            return Err(DecodeError::Invalid(
                "the retired ids are not in order, each once",
            ));
        }
        if ships.iter().any(|ship| ship.id == id) {
            return Err(DecodeError::Invalid("a ship is also a retired id"));
        }
        // A successor, a turn and three offsets.
        let successor_count = reader.read_count(5)?;
        if successor_count == 0 {
            return Err(DecodeError::Invalid(
                "a retired id has nothing in its place",
            ));
        }
        let mut successors = Vec::with_capacity(successor_count);
        for _ in 0..successor_count {
            let successor = GridId::new(reader.read_varint()?);
            if !is_allocated_below(successor, next) || successor == id {
                return Err(DecodeError::Invalid(
                    "a retired id has in its place a ship the world has not given out",
                ));
            }
            let rotation = *rotations
                .get(usize::from(reader.read_u8()?))
                .ok_or(DecodeError::Invalid("a lattice turn is not one of the 24"))?;
            let offset = [
                reader.read_wide_signed()?,
                reader.read_wide_signed()?,
                reader.read_wide_signed()?,
            ];
            successors.push((successor, LatticeTransform { rotation, offset }));
        }
        tombstones.push((id, successors));
    }
    let mut couplings: Vec<(GridId, GridId)> = Vec::new();
    if !reader.remaining().is_empty() {
        // Two ids.
        let count = reader.read_count(2)?;
        if count == 0 {
            return Err(DecodeError::Invalid(
                "the coupled pairs are listed, and there are none",
            ));
        }
        couplings.reserve(count);
        for _ in 0..count {
            let first = GridId::new(reader.read_varint()?);
            let second = GridId::new(reader.read_varint()?);
            if first >= second {
                return Err(DecodeError::Invalid(
                    "a coupled pair does not have the lower id first",
                ));
            }
            if couplings
                .last()
                .is_some_and(|previous| *previous >= (first, second))
            {
                return Err(DecodeError::Invalid(
                    "the coupled pairs are not in order, each once",
                ));
            }
            let is_a_ship = |id: GridId| ships.binary_search_by_key(&id, |ship| ship.id).is_ok();
            if !is_a_ship(first) || !is_a_ship(second) {
                return Err(DecodeError::Invalid(
                    "a coupled pair names a ship the world does not list",
                ));
            }
            couplings.push((first, second));
        }
    }
    let mut immobilized: Vec<(GridId, GridId)> = Vec::new();
    if !reader.remaining().is_empty() {
        let count = reader.read_count(2)?;
        if count == 0 {
            return Err(DecodeError::Invalid(
                "the rigid pairs are listed, and there are none",
            ));
        }
        immobilized.reserve(count);
        for _ in 0..count {
            let first = GridId::new(reader.read_varint()?);
            let second = GridId::new(reader.read_varint()?);
            if first >= second {
                return Err(DecodeError::Invalid(
                    "a rigid pair does not have the lower id first",
                ));
            }
            if immobilized
                .last()
                .is_some_and(|previous| *previous >= (first, second))
            {
                return Err(DecodeError::Invalid(
                    "the rigid pairs are not in order, each once",
                ));
            }
            if couplings.binary_search(&(first, second)).is_err() {
                return Err(DecodeError::Invalid("a rigid pair is not a coupled pair"));
            }
            immobilized.push((first, second));
        }
    }
    reader.finish()?;
    Ok(GridsRecord {
        next,
        next_serial,
        ships,
        tombstones,
        couplings,
        immobilized,
    })
}

/// The registry kind that holds terrain generator versions.
pub fn terrain_generator_registry_kind() -> NamespacedId {
    engine_id("terrain_generator")
}

fn engine_id(name: &str) -> NamespacedId {
    NamespacedId::new("engine", name).expect("engine section names are valid identifiers")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub world_seed: u64,
    pub engine_version: String,
}

pub fn encode_header(header: &Header) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_u64(header.world_seed);
    writer.write_string(&header.engine_version);
    writer.into_bytes()
}

pub fn decode_header(payload: &[u8]) -> Result<Header, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let header = Header {
        world_seed: reader.read_u64()?,
        engine_version: reader.read_string()?.to_owned(),
    };
    reader.finish()?;
    Ok(header)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryTable {
    pub kind: NamespacedId,
    pub entries: Vec<NamespacedId>,
}

pub fn encode_registries(tables: &[RegistryTable]) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(tables.len() as u64);
    for table in tables {
        writer.write_identifier(&table.kind);
        writer.write_varint(table.entries.len() as u64);
        for entry in &table.entries {
            writer.write_identifier(entry);
        }
    }
    writer.into_bytes()
}

pub fn decode_registries(payload: &[u8]) -> Result<Vec<RegistryTable>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let table_count = reader.read_count(2)?;
    let mut tables = Vec::with_capacity(table_count);
    for _ in 0..table_count {
        let kind = reader.read_identifier()?;
        let entry_count = reader.read_count(2)?;
        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            entries.push(reader.read_identifier()?);
        }
        tables.push(RegistryTable { kind, entries });
    }
    reader.finish()?;
    Ok(tables)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelRecord {
    pub identifier: NamespacedId,
    pub default_value: u32,
    pub value_kind: ChannelValueKind,
}

pub fn encode_channels(channels: &[ChannelRecord]) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(channels.len() as u64);
    for channel in channels {
        writer.write_identifier(&channel.identifier);
        writer.write_u32(channel.default_value);
        match &channel.value_kind {
            ChannelValueKind::Number => writer.write_u8(0),
            ChannelValueKind::Content { registry } => {
                writer.write_u8(1);
                writer.write_identifier(registry);
            }
        }
    }
    writer.into_bytes()
}

pub fn decode_channels(payload: &[u8]) -> Result<Vec<ChannelRecord>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let count = reader.read_count(7)?;
    let mut channels = Vec::with_capacity(count);
    for _ in 0..count {
        let identifier = reader.read_identifier()?;
        let default_value = reader.read_u32()?;
        let value_kind = match reader.read_u8()? {
            0 => ChannelValueKind::Number,
            1 => ChannelValueKind::Content {
                registry: reader.read_identifier()?,
            },
            _ => return Err(DecodeError::Invalid("unknown channel value kind")),
        };
        channels.push(ChannelRecord {
            identifier,
            default_value,
            value_kind,
        });
    }
    reader.finish()?;
    Ok(channels)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratorsRecord {
    pub default_generator: NamespacedId,
    pub assignment_cube_level: u8,
    /// Leaves of the assignment octree in Morton order, so they tile the whole space: the cube and
    /// the generator's file id, if assigned.
    pub leaves: Vec<(BrickCube, Option<u32>)>,
}

/// The section. A world's own leaves tile the space; a description of a world's shape has none.
/// Panics for any other list.
pub fn encode_generators(record: &GeneratorsRecord) -> Vec<u8> {
    let levels: Vec<u8> = record.leaves.iter().map(|(cube, _)| cube.level()).collect();
    assert!(
        levels.is_empty()
            || region_octree::tile_from_levels(&levels)
                .is_ok_and(|cubes| cubes.iter().eq(record.leaves.iter().map(|(cube, _)| cube))),
        "assignment leaves must be the leaves of an octree, in order"
    );
    let mut writer = ByteWriter::new();
    writer.write_identifier(&record.default_generator);
    writer.write_u8(record.assignment_cube_level);
    writer.write_varint(record.leaves.len() as u64);
    for (cube, generator) in &record.leaves {
        let generator_plus_one = generator.map_or(0, |id| u64::from(id) + 1);
        writer.write_varint(generator_plus_one << LEVEL_BITS | u64::from(cube.level()));
    }
    writer.into_bytes()
}

/// How many low bits of a leaf's number hold its level (levels run to 116, which is seven bits).
const LEVEL_BITS: u32 = 7;

/// Reads the section (at [`GENERATORS_VERSION`]; see [`reads_version`]).
pub fn decode_generators(payload: &[u8]) -> Result<GeneratorsRecord, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let default_generator = reader.read_identifier()?;
    let assignment_cube_level = reader.read_u8()?;
    let count = reader.read_count(1)?;
    let mut levels = Vec::with_capacity(count);
    let mut generators = Vec::with_capacity(count);
    for _ in 0..count {
        let number = reader.read_varint()?;
        levels
            .push(u8::try_from(number & ((1 << LEVEL_BITS) - 1)).expect("six bits fit in a byte"));
        generators.push(match number >> LEVEL_BITS {
            0 => None,
            plus_one => Some(
                u32::try_from(plus_one - 1)
                    .map_err(|_| DecodeError::Invalid("a generator file id is too large"))?,
            ),
        });
    }
    reader.finish()?;
    if levels.is_empty() {
        return Ok(GeneratorsRecord {
            default_generator,
            assignment_cube_level,
            leaves: Vec::new(),
        });
    }
    let cubes = region_octree::tile_from_levels(&levels)
        .map_err(|_| DecodeError::Invalid("the assignment cubes do not tile the world"))?;
    Ok(GeneratorsRecord {
        default_generator,
        assignment_cube_level,
        leaves: cubes.into_iter().zip(generators).collect(),
    })
}

/// One level as it is written to a file.
#[derive(Debug)]
pub struct LevelToWrite<'a> {
    pub id: &'a NamespacedId,
    pub generators: GeneratorsRecord,
    /// Sorted by coordinate.
    pub bricks: Vec<(BrickCoordinate, &'a Brick)>,
}

/// One level as it is read from a file.
#[derive(Debug)]
pub struct LevelRecord {
    pub id: NamespacedId,
    pub generators: GeneratorsRecord,
    pub bricks: Vec<(BrickCoordinate, Brick)>,
}

pub fn encode_levels(levels: &[LevelToWrite<'_>]) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(levels.len() as u64);
    for level in levels {
        writer.write_identifier(level.id);
        writer.write_bytes(&encode_generators(&level.generators));
        writer.write_bytes(&encode_override_bricks(&level.bricks));
    }
    writer.into_bytes()
}

pub fn decode_levels(payload: &[u8]) -> Result<Vec<LevelRecord>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let count = reader.read_count(3)?;
    if count == 0 {
        return Err(DecodeError::Invalid("a world has at least one level"));
    }
    let mut levels: Vec<LevelRecord> = Vec::with_capacity(count);
    for _ in 0..count {
        let id = reader.read_identifier()?;
        if levels.iter().any(|level| level.id == id) {
            return Err(DecodeError::Invalid("a level is listed twice"));
        }
        let generators = decode_generators(reader.read_bytes()?)?;
        let bricks = decode_override_bricks(reader.read_bytes()?)?;
        levels.push(LevelRecord {
            id,
            generators,
            bricks,
        });
    }
    reader.finish()?;
    Ok(levels)
}

/// Bricks must be given sorted by coordinate so equal worlds produce equal bytes.
pub fn encode_override_bricks(bricks: &[(BrickCoordinate, &Brick)]) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(bricks.len() as u64);
    let mut encoded = Vec::new();
    for (coordinate, brick) in bricks {
        write_brick_coordinate(&mut writer, *coordinate);
        encoded.clear();
        brick.encode(&mut encoded);
        writer.write_bytes(&encoded);
    }
    writer.into_bytes()
}

pub fn decode_override_bricks(
    payload: &[u8],
) -> Result<Vec<(BrickCoordinate, Brick)>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let count = reader.read_count(5)?;
    let mut bricks: Vec<(BrickCoordinate, Brick)> = Vec::with_capacity(count);
    for _ in 0..count {
        let coordinate = read_brick_coordinate(&mut reader)?;
        let mut brick_bytes = reader.read_bytes()?;
        let brick = Brick::decode(&mut brick_bytes)
            .map_err(|_| DecodeError::Invalid("a brick is malformed"))?;
        if !brick_bytes.is_empty() {
            return Err(DecodeError::Invalid("a brick has unused bytes after it"));
        }
        if bricks
            .last()
            .is_some_and(|(previous, _)| *previous >= coordinate)
        {
            return Err(DecodeError::Invalid(
                "bricks are not in strictly increasing order",
            ));
        }
        bricks.push((coordinate, brick));
    }
    reader.finish()?;
    Ok(bricks)
}

#[cfg(test)]
mod tests {
    use region_octree::RegionOctree;
    use voxel_grid::test_support::StandardTestLayout;
    use voxel_space::LocalVoxelIndex;

    use super::*;

    fn id(text: &str) -> NamespacedId {
        text.parse().unwrap()
    }

    #[test]
    fn the_header_round_trips_and_rejects_extra_bytes() {
        let header = Header {
            world_seed: 0xDEAD_BEEF_0123,
            engine_version: "0.1.0".to_owned(),
        };
        let mut bytes = encode_header(&header);
        assert_eq!(decode_header(&bytes), Ok(header));
        bytes.push(0);
        assert_eq!(decode_header(&bytes), Err(DecodeError::TrailingBytes(1)));
    }

    #[test]
    fn registry_tables_round_trip_in_order() {
        let tables = vec![
            RegistryTable {
                kind: id("voxel_content:block"),
                entries: vec![id("base:air"), id("gone:ghost")],
            },
            RegistryTable {
                kind: id("engine:terrain_generator"),
                entries: vec![],
            },
        ];
        assert_eq!(decode_registries(&encode_registries(&tables)), Ok(tables));
    }

    #[test]
    fn channels_round_trip_with_both_value_kinds() {
        let channels = vec![
            ChannelRecord {
                identifier: id("core:block"),
                default_value: 0,
                value_kind: ChannelValueKind::Content {
                    registry: id("voxel_content:block"),
                },
            },
            ChannelRecord {
                identifier: id("core:temperature"),
                default_value: 20,
                value_kind: ChannelValueKind::Number,
            },
        ];
        assert_eq!(decode_channels(&encode_channels(&channels)), Ok(channels));
        // Tag 7 is not a value kind.
        let mut bad = encode_channels(&[ChannelRecord {
            identifier: id("a:b"),
            default_value: 1,
            value_kind: ChannelValueKind::Number,
        }]);
        *bad.last_mut().unwrap() = 7;
        assert_eq!(
            decode_channels(&bad),
            Err(DecodeError::Invalid("unknown channel value kind"))
        );
    }

    /// The leaves of a tree in which two cubes are assigned generators.
    fn sample_generators() -> GeneratorsRecord {
        let cube = |x, y, z, level| BrickCube::new(BrickCoordinate::new(x, y, z), level).unwrap();
        let mut tree = RegionOctree::new(None);
        tree.set_cube(cube(-64, 0, 32, 5), Some(0u32));
        tree.set_cube(cube(8, 0, 0, 3), Some(41));
        tree.set_cube(cube(0, 0, 0, 3), Some(0));
        GeneratorsRecord {
            default_generator: id("base_terrain:hills_v1"),
            assignment_cube_level: 3,
            leaves: tree
                .leaves()
                .into_iter()
                .map(|(cube, generator)| (cube, *generator))
                .collect(),
        }
    }

    #[test]
    fn generator_assignments_round_trip() {
        let record = sample_generators();
        assert!(
            record
                .leaves
                .iter()
                .any(|(_, generator)| *generator == Some(41))
        );
        assert_eq!(
            decode_generators(&encode_generators(&record)),
            Ok(record.clone())
        );
        assert!(decode_generators(&[]).is_err());
    }

    #[test]
    fn assignments_of_cubes_up_to_the_whole_space_round_trip_and_a_leaf_is_one_number() {
        // A cube of the highest levels is in the tree (the level is seven bits: 116 does not fit in six).
        let cube =
            |x: i128, y, z, level| BrickCube::new(BrickCoordinate::new(x, y, z), level).unwrap();
        let mut tree = RegionOctree::new(None);
        tree.set_cube(cube(1 << 100, 0, 0, 100), Some(7u32));
        tree.set_cube(cube(-(1 << 110), -(1 << 110), 0, 110), Some(300));
        let record = GeneratorsRecord {
            default_generator: id("base_terrain:hills_v1"),
            assignment_cube_level: 3,
            leaves: tree
                .leaves()
                .into_iter()
                .map(|(cube, generator)| (cube, *generator))
                .collect(),
        };
        assert!(record.leaves.iter().any(|(cube, _)| cube.level() == 110));
        assert_eq!(
            decode_generators(&encode_generators(&record)),
            Ok(record.clone())
        );
        // The whole space is one leaf, the root, with a generator: (generator + 1) times 128, plus 116.
        let whole = GeneratorsRecord {
            default_generator: id("a:b"),
            assignment_cube_level: 0,
            leaves: vec![(BrickCube::containing(BrickCoordinate::ORIGIN, 116), Some(2))],
        };
        let mut expected = ByteWriter::new();
        expected.write_identifier(&id("a:b"));
        expected.write_u8(0);
        expected.write_varint(1);
        expected.write_varint(3 * 128 + 116);
        assert_eq!(encode_generators(&whole), expected.into_bytes());
    }

    #[test]
    fn a_leaf_takes_about_a_byte() {
        let record = sample_generators();
        let bytes = encode_generators(&record).len();
        let identifier_bytes = 1 + "base_terrain:hills_v1".len() + 1 + 2;
        // (A generator beyond 63 or so takes a second byte for the leaf, as 41 does here.)
        assert!(
            bytes <= identifier_bytes + 2 * record.leaves.len(),
            "{bytes} bytes for {} leaves",
            record.leaves.len()
        );
    }

    #[test]
    fn non_tiling_assignments_are_refused() {
        // Levels that do not cover the space exactly.
        let levels = |numbers: &[u64]| {
            let mut writer = ByteWriter::new();
            writer.write_identifier(&id("base_terrain:hills_v1"));
            writer.write_u8(3);
            writer.write_varint(numbers.len() as u64);
            for number in numbers {
                writer.write_varint(*number);
            }
            decode_generators(&writer.into_bytes())
        };
        let refused = Err(DecodeError::Invalid(
            "the assignment cubes do not tile the world",
        ));
        assert_eq!(levels(&[116]).map(|record| record.leaves.len()), Ok(1));
        assert_eq!(
            levels(&[]).map(|record| record.leaves.len()),
            Ok(0),
            "a description"
        );
        assert_eq!(levels(&[115]), refused, "half the space is missing");
        assert_eq!(levels(&[116, 116]), refused);
        assert_eq!(levels(&[117]), refused, "bigger than the whole space");
        assert_eq!(levels(&[127]), refused);
        // The old root: a lone cube of 56 is a small cube in a corner now, and most of the space is missing.
        assert_eq!(levels(&[56]), refused);
    }

    #[test]
    #[should_panic(expected = "leaves of an octree")]
    fn leaves_that_do_not_tile_the_space_cannot_be_written() {
        let mut record = sample_generators();
        record.leaves.pop();
        encode_generators(&record);
    }

    #[test]
    fn levels_round_trip_in_order_and_refuse_duplicates_and_emptiness() {
        let fixture = StandardTestLayout::default();
        let mut brick = Brick::new(&fixture.layout);
        brick.set(fixture.material, LocalVoxelIndex::new(4, 5, 6), 3);
        let main = id("game:main");
        let nether = id("game:nether");
        let written = encode_levels(&[
            LevelToWrite {
                id: &main,
                generators: sample_generators(),
                bricks: vec![(BrickCoordinate::new(1, 2, 3), &brick)],
            },
            LevelToWrite {
                id: &nether,
                generators: GeneratorsRecord {
                    default_generator: id("game:lava_v1"),
                    assignment_cube_level: 4,
                    leaves: Vec::new(),
                },
                bricks: Vec::new(),
            },
        ]);
        let read = decode_levels(&written).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!((read[0].id.clone(), read[1].id.clone()), (main, nether));
        assert_eq!(read[0].generators, sample_generators());
        assert_eq!(read[0].bricks, vec![(BrickCoordinate::new(1, 2, 3), brick)]);
        assert_eq!(read[1].generators.default_generator, id("game:lava_v1"));
        assert_eq!(read[1].generators.assignment_cube_level, 4);
        assert!(read[1].bricks.is_empty());

        for length in 0..written.len() {
            assert!(decode_levels(&written[..length]).is_err(), "{length}");
        }
        let mut trailing = written.clone();
        trailing.push(0);
        assert!(decode_levels(&trailing).is_err());

        assert_eq!(
            decode_levels(&encode_levels(&[])).unwrap_err(),
            DecodeError::Invalid("a world has at least one level")
        );
        let twice = id("game:main");
        let level = || LevelToWrite {
            id: &twice,
            generators: sample_generators(),
            bricks: Vec::new(),
        };
        assert_eq!(
            decode_levels(&encode_levels(&[level(), level()])).unwrap_err(),
            DecodeError::Invalid("a level is listed twice")
        );
    }

    #[test]
    fn override_bricks_round_trip_and_must_be_sorted() {
        let fixture = StandardTestLayout::default();
        let mut first = Brick::new(&fixture.layout);
        first.set(fixture.material, LocalVoxelIndex::new(1, 2, 3), 9);
        let mut second = Brick::new(&fixture.layout);
        second.set(fixture.temperature, LocalVoxelIndex::new(0, 0, 0), 21);
        let a = BrickCoordinate::new(-5, 0, 2);
        let b = BrickCoordinate::new(-5, 1, 0);
        let bytes = encode_override_bricks(&[(a, &first), (b, &second)]);
        let decoded = decode_override_bricks(&bytes).unwrap();
        assert_eq!(decoded.iter().map(|(c, _)| *c).collect::<Vec<_>>(), [a, b]);
        assert_eq!(decoded[0].1, first);
        assert_eq!(decoded[1].1, second);

        let unsorted = encode_override_bricks(&[(b, &second), (a, &first)]);
        assert_eq!(
            decode_override_bricks(&unsorted),
            Err(DecodeError::Invalid(
                "bricks are not in strictly increasing order"
            ))
        );
        let duplicate = encode_override_bricks(&[(a, &first), (a, &second)]);
        assert!(decode_override_bricks(&duplicate).is_err());
    }
}
