//! The **visible traits** of a material of the prototype (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 10): what the server draws for it from the world's
//! secret and tells the clients that are shown it, and what those traits are on the wire. Their names are part of the derivation: renaming one changes every material.
//!
//! | Trait | Value | What it is |
//! |---|---|---|
//! | [`COLOR_FAMILY`] | 0 to 63 | a favoured colour ([`ColorFamily`]): bright or dim, saturated or grayish, and one of 16 hues |
//! | [`METAL`] | 0 or 1 | the whole material is a metal or not (1 in 4 is) |
//! | [`ROUGHNESS`] | a byte | one roughness for the whole material, 0 a mirror and 255 the roughest |

use namespaced_id::NamespacedId;
use secret_derivation::MaterialDraws;

/// The name of the favoured colour.
pub const COLOR_FAMILY: &str = "voxunami_cave:color_family";
/// The name of whether it is a metal.
pub const METAL: &str = "voxunami_cave:metal";
/// The name of its roughness.
pub const ROUGHNESS: &str = "voxunami_cave:roughness";

/// A material is a metal if the byte drawn for it is under this: 64 of 256.
const METAL_OF_256: u8 = 64;

/// A favoured colour in 6 bits of a byte (the owner, 2026-12-02): bright or dim (bit 5), saturated or grayish (bit 4) and 1 of 16 hues (the four lowest). Bright and
/// saturated are the upper halves of the texture generator's own brightness and saturation channels. A hue is a sixteenth of the circle with its middle at that many
/// sixteenths from red, so that red is not split in two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorFamily(u8);

impl ColorFamily {
    /// How many families there are: their bytes are those under this.
    pub const COUNT: u8 = 64;

    /// The family of a brightness, a saturation and a sixteenth of the circle of hue (0 to 15).
    pub fn new(bright: bool, saturated: bool, hue: u8) -> Self {
        assert!(hue < 16, "a color family has 16 hues");
        Self(u8::from(bright) << 5 | u8::from(saturated) << 4 | hue)
    }

    /// The family of a byte, unless it is none's.
    pub fn from_byte(byte: u8) -> Option<Self> {
        (byte < Self::COUNT).then_some(Self(byte))
    }

    pub fn byte(self) -> u8 {
        self.0
    }

    pub fn bright(self) -> bool {
        self.0 & 32 != 0
    }

    pub fn saturated(self) -> bool {
        self.0 & 16 != 0
    }

    pub fn hue(self) -> u8 {
        self.0 & 15
    }
}

/// The visible traits of one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleTraits {
    pub color_family: ColorFamily,
    pub metal: bool,
    pub roughness: u8,
}

fn named(name: &str) -> NamespacedId {
    name.parse().expect("a constant identifier is valid")
}

impl VisibleTraits {
    /// What a material is given, each trait drawn on its own (so that knowing one says nothing of another): every color family as likely as any other, every
    /// roughness too.
    pub fn drawn(draws: &MaterialDraws) -> Self {
        let byte = |name: &str| draws.visible_trait(&named(name))[0];
        Self {
            // (64 families share the 256 bytes evenly.)
            color_family: ColorFamily(byte(COLOR_FAMILY) % ColorFamily::COUNT),
            metal: byte(METAL) < METAL_OF_256,
            roughness: byte(ROUGHNESS),
        }
    }

    /// As a message carries them: name and value, in order of the names.
    pub fn to_message(self) -> Vec<(NamespacedId, i64)> {
        vec![
            (named(COLOR_FAMILY), i64::from(self.color_family.byte())),
            (named(METAL), i64::from(self.metal)),
            (named(ROUGHNESS), i64::from(self.roughness)),
        ]
    }

    /// What a message says, or `None` unless it gives all three a value they can have. (Traits of other names are another generator's and are passed over.)
    pub fn from_message(traits: &[(NamespacedId, i64)]) -> Option<Self> {
        let value = |name: &str| {
            traits
                .iter()
                .find(|(given, _)| given.as_str() == name)
                .map(|(_, value)| *value)
        };
        let byte = |name: &str| u8::try_from(value(name)?).ok();
        let metal = match value(METAL)? {
            0 => false,
            1 => true,
            _ => return None,
        };
        Some(Self {
            color_family: ColorFamily::from_byte(byte(COLOR_FAMILY)?)?,
            metal,
            roughness: byte(ROUGHNESS)?,
        })
    }
}

#[cfg(test)]
mod tests;
