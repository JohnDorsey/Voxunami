//! What a world with materials keeps in a **private file** beside its world file, and never in it: the secrets its materials are made with and
//! the record of those that have been taken (`docs/specs/procedural-materials-spec.md`, section 5). A copy of the world file alone gives
//! away neither a secret nor which planet a material came from. The bytes are in `docs/reference/world-file-format.md`, "The private file".
//!
//! The world file holds only the [fingerprints](Fingerprint) of the secrets, so that a private file that is missing, older than the world or
//! another world's is noticed.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use secret_derivation::{MaterialDraws, MaterialKeys, SECRET_LENGTH, WorldSecret};

use crate::container::{ContainerError, Section, read_container, write_container};
use crate::file::write_private_atomically;
use crate::world::WorldData;

/// What tells one secret from another without giving anything of it away ([`WorldSecret::fingerprint`]).
pub type Fingerprint = [u8; 32];

/// The version of every section of a private file.
const VERSION: u32 = 1;

fn section_id(name: &str) -> NamespacedId {
    NamespacedId::new("engine", name).expect("engine section names are valid identifiers")
}

/// The private file of the world file at `world`: its whole name and then `.private`.
pub fn private_file_beside(world: &Path) -> PathBuf {
    let mut name = world.file_name().unwrap_or_default().to_os_string();
    name.push(".private");
    world.with_file_name(name)
}

/// The version of a material generator, as `1.2.3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneratorVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

/// A material generator and the version of it in use. A material's id comes from the name, so a new version does not move it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialGenerator {
    pub name: NamespacedId,
    pub version: GeneratorVersion,
}

/// Where a material comes from: a slot of a planet, which is a body by its name in the world.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MaterialOrigin {
    pub planet: NamespacedId,
    pub slot: u32,
}

/// What is kept of a material once it has been taken: enough to work out everything about it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialRecord {
    pub origin: MaterialOrigin,
    pub generator: MaterialGenerator,
    /// What its terrain generator said of it.
    pub terrain_traits: BTreeMap<NamespacedId, i64>,
    /// Which secret made it, counted from the world's first.
    pub secret: u32,
}

/// Why a private file cannot be used with a world.
#[derive(Debug, thiserror::Error)]
pub enum PrivateFileError {
    #[error("the world has materials, and its private file is not there")]
    Missing,
    #[error("the private file is not this world's")]
    OfAnotherWorld,
    #[error("the private file is older than the world: it lacks a secret the world has used")]
    OlderThanTheWorld,
    #[error("the private file is damaged: {0}")]
    Damaged(#[from] ContainerError),
    #[error("the private file cannot be read: {0}")]
    Unreadable(String),
}

fn unreadable(why: impl fmt::Display) -> PrivateFileError {
    PrivateFileError::Unreadable(why.to_string())
}

/// The secrets of a world and its records of materials, in memory.
pub struct PrivateWorld {
    /// Never empty. The last is the one new materials are made with.
    secrets: Vec<WorldSecret>,
    /// The generator version each planet was first shown with.
    planets: BTreeMap<NamespacedId, MaterialGenerator>,
    materials: BTreeMap<NamespacedId, MaterialRecord>,
    /// The id of the record of each origin that has one.
    origins: BTreeMap<MaterialOrigin, NamespacedId>,
}

impl fmt::Debug for PrivateWorld {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "PrivateWorld({} secrets, {} planets, {} materials, hidden)",
            self.secrets.len(),
            self.planets.len(),
            self.materials.len()
        )
    }
}

impl PrivateWorld {
    pub(crate) fn new(first: WorldSecret) -> Self {
        Self {
            secrets: vec![first],
            planets: BTreeMap::new(),
            materials: BTreeMap::new(),
            origins: BTreeMap::new(),
        }
    }

    pub(crate) fn fingerprints(&self) -> Vec<Fingerprint> {
        self.secrets.iter().map(WorldSecret::fingerprint).collect()
    }

    /// Whether `secret` is the one this world's materials were first made with.
    pub fn started_with(&self, secret: &WorldSecret) -> bool {
        self.secrets[0].fingerprint() == secret.fingerprint()
    }

    fn current_secret(&self) -> u32 {
        u32::try_from(self.secrets.len() - 1).expect("a world has fewer than 2^32 secrets")
    }

    /// The keys of the secret numbered `secret`, which is one the world has.
    fn keys(&self, secret: u32) -> MaterialKeys {
        self.secrets[secret as usize].material_keys()
    }

    /// Keeps `generator` as the one of `planet`, if none was kept for it before; returns the one that is kept.
    pub fn pin_generator(
        &mut self,
        planet: &NamespacedId,
        generator: &MaterialGenerator,
    ) -> &MaterialGenerator {
        self.planets
            .entry(planet.clone())
            .or_insert_with(|| generator.clone())
    }

    pub fn generator_of(&self, planet: &NamespacedId) -> Option<&MaterialGenerator> {
        self.planets.get(planet)
    }

    /// The material of a slot of a planet as it is now, and what it is drawn from: the record's if it has one, and otherwise what the
    /// current secret makes with the planet's generator. `None` if the planet has no generator yet.
    pub fn material(&self, origin: &MaterialOrigin) -> Option<(NamespacedId, MaterialDraws)> {
        if let Some(material) = self.origins.get(origin) {
            let draws = self.draws_of(material)?;
            return Some((material.clone(), draws));
        }
        let generator = self.planets.get(&origin.planet)?;
        let keys = self.keys(self.current_secret());
        let material = keys.material_id(&generator.name, &origin.planet, origin.slot);
        let draws = keys.material_draws(&material);
        Some((material, draws))
    }

    /// Records the material of a slot, the first time it is taken, and returns its id; a record that is there already is left as it is.
    /// `None` if the planet has no generator yet.
    pub fn record(
        &mut self,
        origin: &MaterialOrigin,
        terrain_traits: &BTreeMap<NamespacedId, i64>,
    ) -> Option<NamespacedId> {
        if let Some(material) = self.origins.get(origin) {
            return Some(material.clone());
        }
        let generator = self.planets.get(&origin.planet)?.clone();
        let secret = self.current_secret();
        let material = self
            .keys(secret)
            .material_id(&generator.name, &origin.planet, origin.slot);
        self.origins.insert(origin.clone(), material.clone());
        self.materials.insert(
            material.clone(),
            MaterialRecord {
                origin: origin.clone(),
                generator,
                terrain_traits: terrain_traits.clone(),
                secret,
            },
        );
        Some(material)
    }

    /// The record of a material. A server accepts only ids that have one, or that it makes for a planet it is showing.
    pub fn record_of(&self, material: &NamespacedId) -> Option<&MaterialRecord> {
        self.materials.get(material)
    }

    /// Every material that has a record, by id.
    pub fn records(&self) -> impl Iterator<Item = (&NamespacedId, &MaterialRecord)> {
        self.materials.iter()
    }

    /// What a recorded material is drawn from, by the secret that made it.
    pub fn draws_of(&self, material: &NamespacedId) -> Option<MaterialDraws> {
        let record = self.materials.get(material)?;
        Some(self.keys(record.secret).material_draws(material))
    }

    /// Makes materials from now on with `secret`, after a leak: what is recorded stays made with the secret it was made with.
    ///
    /// # Panics
    ///
    /// If the world has had this secret before.
    pub fn change_secret(&mut self, secret: WorldSecret) {
        assert!(
            !self.fingerprints().contains(&secret.fingerprint()),
            "a world does not go back to a secret it has had"
        );
        self.secrets.push(secret);
    }

    /// The bytes of the private file: the same for the same contents, whatever order they were put in.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut secrets = ByteWriter::new();
        secrets.write_varint(self.secrets.len() as u64);
        for secret in &self.secrets {
            secrets.write_raw(&secret.bytes_for_the_private_file());
        }
        let mut planets = ByteWriter::new();
        planets.write_varint(self.planets.len() as u64);
        for (planet, generator) in &self.planets {
            planets.write_identifier(planet);
            write_generator(&mut planets, generator);
        }
        let mut records = ByteWriter::new();
        records.write_varint(self.materials.len() as u64);
        for (material, record) in &self.materials {
            records.write_identifier(material);
            records.write_identifier(&record.origin.planet);
            records.write_varint(u64::from(record.origin.slot));
            write_generator(&mut records, &record.generator);
            records.write_varint(u64::from(record.secret));
            records.write_varint(record.terrain_traits.len() as u64);
            for (name, value) in &record.terrain_traits {
                records.write_identifier(name);
                records.write_signed_varint(*value);
            }
        }
        let section = |name, writer: ByteWriter| Section {
            identifier: section_id(name),
            version: VERSION,
            payload: writer.into_bytes(),
        };
        write_container(&[
            section("secrets", secrets),
            section("planet_materials", planets),
            section("material_records", records),
        ])
    }

    /// The contents of a private file. Anything the encoder would not write is refused, and so is a record whose id is not the one its
    /// secret, planet and slot give: a file that does not agree with itself is not used.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, PrivateFileError> {
        let sections = read_container(bytes)?;
        let [secrets, planets, records] = sections.as_slice() else {
            return Err(unreadable("it does not have its three sections"));
        };
        for (section, name) in [
            (secrets, "secrets"),
            (planets, "planet_materials"),
            (records, "material_records"),
        ] {
            if section.identifier != section_id(name) || section.version != VERSION {
                return Err(unreadable(format_args!(
                    "it has {} version {} where {name} version {VERSION} belongs",
                    section.identifier, section.version
                )));
            }
        }
        let mut private = decode_secrets(&secrets.payload)?;
        private.planets = decode_planets(&planets.payload).map_err(unreadable)?;
        private.decode_records(&records.payload)?;
        Ok(private)
    }

    fn decode_records(&mut self, payload: &[u8]) -> Result<(), PrivateFileError> {
        let mut reader = ByteReader::new(payload);
        let count = reader.read_count(1).map_err(unreadable)?;
        for _ in 0..count {
            let (material, record) = read_record(&mut reader).map_err(unreadable)?;
            if self
                .materials
                .last_key_value()
                .is_some_and(|(last, _)| *last >= material)
            {
                return Err(unreadable("its records are not in order"));
            }
            if record.secret > self.current_secret() {
                return Err(unreadable("a record names a secret that is not there"));
            }
            let derived = self.keys(record.secret).material_id(
                &record.generator.name,
                &record.origin.planet,
                record.origin.slot,
            );
            if derived != material {
                return Err(unreadable(format_args!(
                    "the record of {material} is not of that material"
                )));
            }
            // (Two records of one origin and one secret have one id, which the order refuses; of two secrets they are two ids.)
            if self
                .origins
                .insert(record.origin.clone(), material.clone())
                .is_some()
            {
                return Err(unreadable("two records are of one slot of a planet"));
            }
            self.materials.insert(material, record);
        }
        reader.finish().map_err(unreadable)
    }
}

fn write_generator(writer: &mut ByteWriter, generator: &MaterialGenerator) {
    writer.write_identifier(&generator.name);
    for number in [
        generator.version.major,
        generator.version.minor,
        generator.version.patch,
    ] {
        writer.write_varint(u64::from(number));
    }
}

fn read_number(reader: &mut ByteReader<'_>) -> Result<u32, DecodeError> {
    u32::try_from(reader.read_varint()?).map_err(|_| DecodeError::Invalid("a number is too large"))
}

fn read_generator(reader: &mut ByteReader<'_>) -> Result<MaterialGenerator, DecodeError> {
    Ok(MaterialGenerator {
        name: reader.read_identifier()?,
        version: GeneratorVersion {
            major: read_number(reader)?,
            minor: read_number(reader)?,
            patch: read_number(reader)?,
        },
    })
}

fn read_record(reader: &mut ByteReader<'_>) -> Result<(NamespacedId, MaterialRecord), DecodeError> {
    let material = reader.read_identifier()?;
    let origin = MaterialOrigin {
        planet: reader.read_identifier()?,
        slot: read_number(reader)?,
    };
    let generator = read_generator(reader)?;
    let secret = read_number(reader)?;
    let mut terrain_traits = BTreeMap::new();
    for _ in 0..reader.read_count(2)? {
        let name = reader.read_identifier()?;
        let value = reader.read_signed_varint()?;
        if terrain_traits
            .last_key_value()
            .is_some_and(|(last, _)| *last >= name)
        {
            return Err(DecodeError::Invalid("terrain traits are not in order"));
        }
        terrain_traits.insert(name, value);
    }
    Ok((
        material,
        MaterialRecord {
            origin,
            generator,
            terrain_traits,
            secret,
        },
    ))
}

fn decode_secrets(payload: &[u8]) -> Result<PrivateWorld, PrivateFileError> {
    let mut reader = ByteReader::new(payload);
    let count = reader.read_count(SECRET_LENGTH).map_err(unreadable)?;
    let mut private: Option<PrivateWorld> = None;
    for _ in 0..count {
        let bytes = reader.read_raw(SECRET_LENGTH).map_err(unreadable)?;
        let secret = WorldSecret::from_bytes(bytes.try_into().expect("the length that was read"));
        match &mut private {
            None => private = Some(PrivateWorld::new(secret)),
            Some(private) if private.fingerprints().contains(&secret.fingerprint()) => {
                return Err(unreadable("a secret is there twice"));
            }
            Some(private) => private.secrets.push(secret),
        }
    }
    reader.finish().map_err(unreadable)?;
    private.ok_or_else(|| unreadable("it has no secret"))
}

fn decode_planets(
    payload: &[u8],
) -> Result<BTreeMap<NamespacedId, MaterialGenerator>, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let mut planets = BTreeMap::new();
    for _ in 0..reader.read_count(1)? {
        let planet = reader.read_identifier()?;
        let generator = read_generator(&mut reader)?;
        if planets
            .last_key_value()
            .is_some_and(|(last, _)| *last >= planet)
        {
            return Err(DecodeError::Invalid("planets are not in order"));
        }
        planets.insert(planet, generator);
    }
    reader.finish()?;
    Ok(planets)
}

/// What a world has of the secrets of its materials.
#[derive(Debug, Default)]
pub(crate) enum Secrets {
    /// It has never had materials.
    #[default]
    Never,
    /// The secrets are here, with the records.
    Held(Box<PrivateWorld>),
    /// The world file names these, and its private file was not opened, or the world was told to run without it: nothing is made, no new
    /// secret takes their place, and the world file goes on naming them.
    Without(Vec<Fingerprint>),
}

impl Secrets {
    /// What a world is as it is read from its file.
    pub(crate) fn from_world_file(fingerprints: Vec<Fingerprint>) -> Self {
        if fingerprints.is_empty() {
            Self::Never
        } else {
            Self::Without(fingerprints)
        }
    }

    /// What the world file is to say.
    pub(crate) fn fingerprints(&self) -> Vec<Fingerprint> {
        match self {
            Self::Never => Vec::new(),
            Self::Held(private) => private.fingerprints(),
            Self::Without(fingerprints) => fingerprints.clone(),
        }
    }
}

/// The world is without its private file, so it makes no materials.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the world is without its private file, so no materials are made")]
pub struct WithoutPrivateFile;

impl WorldData {
    /// The world's secrets and records, if it has materials and its private file is open.
    pub fn private_world(&self) -> Option<&PrivateWorld> {
        match &self.secrets {
            Secrets::Held(private) => Some(private),
            Secrets::Never | Secrets::Without(_) => None,
        }
    }

    /// The secrets and records, to make or record materials; a world that never had any gets its first secret from `first`
    /// ([`WorldSecret::generate`]).
    pub fn private_world_or_start(
        &mut self,
        first: impl FnOnce() -> WorldSecret,
    ) -> Result<&mut PrivateWorld, WithoutPrivateFile> {
        if matches!(self.secrets, Secrets::Never) {
            self.secrets = Secrets::Held(Box::new(PrivateWorld::new(first())));
        }
        match &mut self.secrets {
            Secrets::Held(private) => Ok(private),
            Secrets::Never | Secrets::Without(_) => Err(WithoutPrivateFile),
        }
    }

    /// Takes the contents of the world's private file, or notices that there is none: for a world just read from its file, or just made.
    /// A world that has never had materials takes no private file, since one that is there is some other world's. After an error the
    /// world is as it was.
    pub fn open_private_file(&mut self, bytes: Option<&[u8]>) -> Result<(), PrivateFileError> {
        let expected = self.secrets.fingerprints();
        let Some(bytes) = bytes else {
            return if expected.is_empty() {
                Ok(())
            } else {
                Err(PrivateFileError::Missing)
            };
        };
        if expected.is_empty() {
            return Err(PrivateFileError::OfAnotherWorld);
        }
        let private = PrivateWorld::decode(bytes)?;
        let there = private.fingerprints();
        // (A save writes the private file first, so one that stopped part way leaves a private file that knows more than the world file.)
        if there.starts_with(&expected) {
            self.secrets = Secrets::Held(Box::new(private));
            Ok(())
        } else if expected.starts_with(&there) {
            Err(PrivateFileError::OlderThanTheWorld)
        } else {
            Err(PrivateFileError::OfAnotherWorld)
        }
    }

    /// Goes on without the private file: no materials are made, and no save writes one.
    pub fn run_without_private_file(&mut self) {
        self.secrets = Secrets::Without(self.secrets.fingerprints());
    }
}

/// The private file of a save, to write before anything that names a material of it.
pub struct PrivateFile {
    bytes: Vec<u8>,
    fingerprints: Vec<Fingerprint>,
}

impl fmt::Debug for PrivateFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PrivateFile(hidden)")
    }
}

impl PrivateFile {
    pub(crate) fn new(private: &PrivateWorld) -> Self {
        Self {
            bytes: private.encode(),
            fingerprints: private.fingerprints(),
        }
    }

    /// What the file is to hold: secrets among it, so it goes to the private file and nowhere else.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Writes the file at `path`, all or nothing, readable by its owner alone where the system has such a thing. A file that is there is
    /// replaced only if every secret of it is one of this world's: another world's file, or one that cannot be read, may hold the only copy
    /// of a secret, and is left as it is.
    pub(crate) fn write(&self, path: &Path) -> io::Result<()> {
        match fs::read(path) {
            Ok(there) => {
                let there = PrivateWorld::decode(&there).map_err(|error| {
                    io::Error::other(format!("{} is not written over: {error}", path.display()))
                })?;
                if !self.fingerprints.starts_with(&there.fingerprints()) {
                    return Err(io::Error::other(format!(
                        "{} is not written over: it holds secrets this world does not",
                        path.display()
                    )));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        write_private_atomically(path, &self.bytes)
    }
}
