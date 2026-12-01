//! The **visible traits** of a material of the prototype (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 10): what the server draws for it from the world's
//! secret and tells the clients that are shown it, and what those traits are on the wire. Their names are part of the derivation: renaming one changes every material.
//!
//! | Trait | Value | What it is |
//! |---|---|---|
//! | [`COLOR_FAMILY`] | a byte | a favoured colour ([`ColorFamily`]): the picture's average colour is in it |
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

/// A favoured colour in one byte (the owner, 2026-12-01): 1 of 4 lightnesses (the two highest bits; what the owner calls brightness, the L of hue, saturation and
/// lightness), 1 of 4 saturations (the next two) and 1 of 16 hues (the four lowest). A saturation is a quarter of its range, counted from the grey end; a lightness is a
/// fifth, counted from a tenth, so that none is nearly black or white. A hue is a sixteenth of the circle with its middle at that many sixteenths from red, so that red is not split in two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorFamily(pub u8);

impl ColorFamily {
    /// The family of a level of lightness, a quarter of saturation (0 to 3 each) and a sixteenth of the circle of hue (0 to 15).
    pub fn new(lightness: u8, saturation: u8, hue: u8) -> Self {
        assert!(
            lightness < 4 && saturation < 4 && hue < 16,
            "a color family has 4 lightnesses, 4 saturations and 16 hues"
        );
        Self(lightness << 6 | saturation << 4 | hue)
    }

    pub fn lightness(self) -> u8 {
        self.0 >> 6
    }

    pub fn saturation(self) -> u8 {
        self.0 >> 4 & 3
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
            color_family: ColorFamily(byte(COLOR_FAMILY)),
            metal: byte(METAL) < METAL_OF_256,
            roughness: byte(ROUGHNESS),
        }
    }

    /// As a message carries them: name and value, in order of the names.
    pub fn to_message(self) -> Vec<(NamespacedId, i64)> {
        vec![
            (named(COLOR_FAMILY), i64::from(self.color_family.0)),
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
            color_family: ColorFamily(byte(COLOR_FAMILY)?),
            metal,
            roughness: byte(ROUGHNESS)?,
        })
    }
}

#[cfg(test)]
mod tests;
