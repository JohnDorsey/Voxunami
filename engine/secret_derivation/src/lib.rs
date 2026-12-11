//! What is worked out from a world's secret: the ids of the materials of its planets, and the numbers their properties and visible traits are
//! drawn from (`docs/specs/procedural-materials-spec.md`, sections 2 and 5).
//!
//! Everything goes one way, through BLAKE3. The engine's `mix` and noise never touch a secret or anything made from one, since they can be run
//! backwards. **The derivation is a file format**: a change to it changes every material of every world.
//!
//! ```text
//! id key          = derive_key("voxunami 2026-11-29 materials: id key", secret)
//! property key    = derive_key("voxunami 2026-11-29 materials: property key", secret)
//! fingerprint     = derive_key("voxunami 2026-11-29 materials: fingerprint", secret)    (kept in the world file)
//! chosen secret   = derive_key("voxunami 2026-12-11 materials: secret from a chosen seed", seed)    (only where one was asked for)
//! material id     = PACK:m + hex(first 16 bytes of keyed_hash(id key, generator, planet, slot))
//! derived value   = keyed_hash(property key, material id)                   (never handed out)
//! one draw        = keyed_hash(derived value, kind, name)                   (kind 1 a property, 2 a visible trait)
//! ```
//!
//! A text goes in as its length (`u32`, little-endian) and its bytes, so that no two lists of inputs spell the same bytes; the slot is a
//! little-endian `u32`; `PACK` is the namespace of the generator's identifier.
//!
//! The secret cannot be copied by accident, since it is not `Clone`:
//!
//! ```compile_fail,E0277
//! fn needs_a_clone<T: Clone>() {}
//! needs_a_clone::<secret_derivation::WorldSecret>();
//! ```

use std::fmt;

use namespaced_id::NamespacedId;
use rand_core::{OsRng, RngCore};

/// How many bytes a world's secret has.
pub const SECRET_LENGTH: usize = 32;

/// What a key is for (BLAKE3's context strings).
const ID_KEY_PURPOSE: &str = "voxunami 2026-11-29 materials: id key";
const PROPERTY_KEY_PURPOSE: &str = "voxunami 2026-11-29 materials: property key";
const FINGERPRINT_PURPOSE: &str = "voxunami 2026-11-29 materials: fingerprint";
const CHOSEN_SECRET_PURPOSE: &str = "voxunami 2026-12-11 materials: secret from a chosen seed";

/// How many bytes of the hash are in a material's id: 128 bits, so that two materials do not share one.
const ID_BYTES: usize = 16;

/// The secret of a world. It is not `Clone`, has no encoder, and shows nothing of itself.
pub struct WorldSecret([u8; SECRET_LENGTH]);

impl WorldSecret {
    /// A new secret from the operating system's randomness.
    pub fn generate() -> Self {
        let mut bytes = [0; SECRET_LENGTH];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// The secret that a seed somebody chose stands for, the same every time: for trying the same materials again
    /// (`--material-seed`). It is as secret as the seed is, so a world whose materials are to be found out by playing it must not be
    /// made with one. Like the rest of the derivation it must not change, or a seed would stand for other materials.
    pub fn from_chosen_seed(seed: &str) -> Self {
        Self(blake3::derive_key(CHOSEN_SECRET_PURPOSE, seed.as_bytes()))
    }

    /// The secret read from where it is kept.
    pub fn from_bytes(bytes: [u8; SECRET_LENGTH]) -> Self {
        Self(bytes)
    }

    /// The bytes, for the private file beside the world and for nothing else.
    pub fn bytes_for_the_private_file(&self) -> [u8; SECRET_LENGTH] {
        self.0
    }

    /// A number that tells this secret from others and cannot be run backwards to it: a world file holds it, so that a private file that is
    /// missing or belongs to another world is noticed.
    pub fn fingerprint(&self) -> [u8; 32] {
        blake3::derive_key(FINGERPRINT_PURPOSE, &self.0)
    }

    /// The keys the materials of the world are made with.
    pub fn material_keys(&self) -> MaterialKeys {
        MaterialKeys {
            id_key: blake3::derive_key(ID_KEY_PURPOSE, &self.0),
            property_key: blake3::derive_key(PROPERTY_KEY_PURPOSE, &self.0),
        }
    }
}

impl fmt::Debug for WorldSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorldSecret(hidden)")
    }
}

/// The two keys of one secret's materials: one makes ids, which are public, and one makes what properties are drawn from.
pub struct MaterialKeys {
    id_key: [u8; 32],
    property_key: [u8; 32],
}

impl MaterialKeys {
    /// The id of the material in `slot` of `planet` (the body's name in the world), made by `generator`. The id is public and says nothing.
    pub fn material_id(
        &self,
        generator: &NamespacedId,
        planet: &NamespacedId,
        slot: u32,
    ) -> NamespacedId {
        let mut hasher = blake3::Hasher::new_keyed(&self.id_key);
        write_text(&mut hasher, generator.as_str());
        write_text(&mut hasher, planet.as_str());
        hasher.update(&slot.to_le_bytes());
        let digits: String = hasher.finalize().as_bytes()[..ID_BYTES]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        NamespacedId::new(generator.namespace(), &format!("m{digits}"))
            .expect("a namespace that was valid, and a letter and 32 hexadecimal digits")
    }

    /// What the properties and visible traits of the material with this id are drawn from.
    pub fn material_draws(&self, material: &NamespacedId) -> MaterialDraws {
        let mut hasher = blake3::Hasher::new_keyed(&self.property_key);
        write_text(&mut hasher, material.as_str());
        MaterialDraws {
            derived_value: *hasher.finalize().as_bytes(),
        }
    }
}

impl fmt::Debug for MaterialKeys {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MaterialKeys(hidden)")
    }
}

/// The numbers of one material, one for each name asked. The value they come from is never handed out.
pub struct MaterialDraws {
    derived_value: [u8; 32],
}

impl MaterialDraws {
    /// The number a hidden property is drawn from. It says nothing of any other.
    pub fn property(&self, property: &NamespacedId) -> [u8; 32] {
        self.draw(DrawKind::Property, property)
    }

    /// The number a visible trait is drawn from. It says nothing of any other.
    pub fn visible_trait(&self, visible_trait: &NamespacedId) -> [u8; 32] {
        self.draw(DrawKind::VisibleTrait, visible_trait)
    }

    fn draw(&self, kind: DrawKind, name: &NamespacedId) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new_keyed(&self.derived_value);
        hasher.update(&[kind as u8]);
        write_text(&mut hasher, name.as_str());
        *hasher.finalize().as_bytes()
    }
}

impl fmt::Debug for MaterialDraws {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MaterialDraws(hidden)")
    }
}

/// What a draw is of, so that a property and a visible trait of one name are two draws. The numbers are part of the derivation.
#[derive(Clone, Copy)]
enum DrawKind {
    Property = 1,
    VisibleTrait = 2,
}

/// A text as its length and its bytes, so that no two lists of texts give the same bytes.
fn write_text(hasher: &mut blake3::Hasher, text: &str) {
    let length = u32::try_from(text.len()).expect("an identifier is short");
    hasher.update(&length.to_le_bytes());
    hasher.update(text.as_bytes());
}
