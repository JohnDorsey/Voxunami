//! The **hidden properties** of a material of the prototype (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 10): what the server draws for it from the
//! world's secret and **does not send**. A client learns one only as the game tells it. Their names are part of the derivation: renaming one changes every material.
//!
//! | Property | Value | What it is |
//! |---|---|---|
//! | [`DENSITY`] | 20 to 38,600 | kilograms a voxel (a cubic metre): what ships built of it weigh |
//! | [`FRICTION`] | 50 to 1,500 | thousandths: the coefficient of friction of its faces |
//!
//! **Density** (the owner, 2026-12-04): a triangle over the **logarithm** of the density, from 20 (half the density of an aerogel, as chosen) to 38,600 (twice
//! tungsten), with its peak at water, 1,000. So every doubling is an equal step: about half of materials are lighter than water, 1 in 11 is under 100 and 1 in 19 is
//! denser than lead.
//!
//! **The formula** (from the first release a file format). The first four bytes of the property's draw, little end first, are a share `u` from 0 to under 1 (in 32
//! bits after the point). With `a`, `c` and `b` the logarithms to base two of the lowest, the peak and the highest (32 bits after the point, the constants below):
//! if `u (b - a) < (c - a)`, `x = a + √(u (b - a) (c - a))`, else `x = b - √((1 - u) (b - a) (b - c))`, the roots rounded down. The density is two to the `x`,
//! rounded to the nearest. Whole-number arithmetic throughout.
//!
//! **Friction** (the owner, 2026-12-06, tied to what shows): a triangle over the logarithm of the friction, from 0.05 to 1.5 with its peak at 0.6, drawn the same way as density from
//! its own property draw. **Tied** to the visible traits (the owner chose that related properties be tied): the logarithm is moved by half an octave toward rougher, at most
//! (`(roughness - 128) / 256` of an octave), the result is kept to the range, and a **metal** is then kept between 0.2 and 0.9. So a rough surface tends to grip and a look says
//! something of a material, which is meant.

use namespaced_id::NamespacedId;
use secret_derivation::MaterialDraws;

use super::traits::VisibleTraits;

/// The name the density is drawn by.
pub const DENSITY: &str = "voxunami_cave:density";

/// The least and greatest density a material has and the one at the peak, in kilograms a voxel.
pub const LOWEST_DENSITY: u32 = 20;
pub const PEAK_DENSITY: u32 = 1_000;
pub const HIGHEST_DENSITY: u32 = 38_600;

/// The name the friction is drawn by.
pub const FRICTION: &str = "voxunami_cave:friction";

/// The least and greatest friction a material has and the one at the peak, in thousandths; and the limits of a metal's.
pub const LOWEST_FRICTION: u16 = 50;
pub const PEAK_FRICTION: u16 = 600;
pub const HIGHEST_FRICTION: u16 = 1_500;
pub const LOWEST_METAL_FRICTION: u16 = 200;
pub const HIGHEST_METAL_FRICTION: u16 = 900;

/// Their logarithms to base two, with 32 bits after the point, rounded to the nearest.
const LOWEST_LOGARITHM: u64 = 18_562_539_823;
const PEAK_LOGARITHM: u64 = 42_802_717_582;
const HIGHEST_LOGARITHM: u64 = 65_439_467_022;
const LOWEST_FRICTION_LOGARITHM: u64 = 24_240_177_758;
const PEAK_FRICTION_LOGARITHM: u64 = 39_637_474_456;
const HIGHEST_FRICTION_LOGARITHM: u64 = 45_315_112_392;
/// One octave, a doubling, in the same logarithms.
const OCTAVE: i64 = 1 << 32;

/// The bits after the point of the numbers two is raised in.
const FINE: u32 = 62;

/// Two to the power of `x`, which has 32 bits after the point and is under 32, rounded to the nearest.
fn two_to_the(x: u64) -> u32 {
    let one = 1_u128 << FINE;
    // Two to the half, the quarter, the eighth and so on, each the square root of the one before; those whose bit of the part after the point is set are multiplied.
    let mut root = 2 * one;
    let mut product = one;
    for bit in (0..32).rev() {
        root = (root << FINE).isqrt();
        if x & (1 << bit) != 0 {
            product = (product * root) >> FINE;
        }
    }
    let whole = x >> 32;
    u32::try_from(((product << whole) + one / 2) >> FINE).expect("under two to the 32")
}

/// The logarithm (32 bits after the point) with the share `share` of a triangle below it, whose lowest, peak and highest are the logarithms given.
fn triangle_at(share: u32, lowest: u64, peak: u64, highest: u64) -> u64 {
    let share = u128::from(share);
    let range = u128::from(highest - lowest);
    let rising = u128::from(peak - lowest);
    let falling = u128::from(highest - peak);
    // (A product of two numbers with 32 bits after the point has 64, and its square root 32 again.)
    let root = |part: u128, side: u128| {
        u64::try_from((((part * range) >> 32) * side).isqrt()).expect("no longer than the range")
    };
    if share * range < rising << 32 {
        lowest + root(share, rising)
    } else {
        highest - root((1 << 32) - share, falling)
    }
}

/// The density with the share `share` (32 bits after the point) of the distribution below it.
fn density_at(share: u32) -> u32 {
    two_to_the(triangle_at(
        share,
        LOWEST_LOGARITHM,
        PEAK_LOGARITHM,
        HIGHEST_LOGARITHM,
    ))
    .clamp(LOWEST_DENSITY, HIGHEST_DENSITY)
}

/// The friction, in thousandths, with the share `share` of the triangle below it, for a material of this roughness (0 to 255) that is a metal or not.
fn friction_at(share: u32, roughness: u8, metal: bool) -> u16 {
    let drawn = triangle_at(
        share,
        LOWEST_FRICTION_LOGARITHM,
        PEAK_FRICTION_LOGARITHM,
        HIGHEST_FRICTION_LOGARITHM,
    );
    // Half an octave toward rougher at the most, and toward smoother.
    let moved = i64::try_from(drawn).expect("a logarithm is small")
        + (i64::from(roughness) - 128) * (OCTAVE / 256);
    let logarithm = moved.clamp(
        LOWEST_FRICTION_LOGARITHM as i64,
        HIGHEST_FRICTION_LOGARITHM as i64,
    ) as u64;
    let friction = u16::try_from(two_to_the(logarithm)).expect("at most 1,500");
    let friction = friction.clamp(LOWEST_FRICTION, HIGHEST_FRICTION);
    if metal {
        friction.clamp(LOWEST_METAL_FRICTION, HIGHEST_METAL_FRICTION)
    } else {
        friction
    }
}

fn named(name: &str) -> NamespacedId {
    name.parse().expect("a constant identifier is valid")
}

/// The hidden properties of one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialProperties {
    /// Kilograms a voxel.
    pub density: u32,
    /// The coefficient of friction in thousandths.
    pub friction: u16,
}

impl MaterialProperties {
    /// What a material is given, each property drawn on its own (so that knowing one says nothing of another or of a visible trait).
    pub fn drawn(draws: &MaterialDraws) -> Self {
        let share = |name: &str| {
            let bytes = draws.property(&named(name));
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        };
        // (Tied to what shows of the material.)
        let traits = VisibleTraits::drawn(draws);
        Self {
            density: density_at(share(DENSITY)),
            friction: friction_at(share(FRICTION), traits.roughness, traits.metal),
        }
    }

    /// As the server keeps them of the material's block: the block properties they are the values of, which are not sent.
    pub fn for_the_server(self) -> Vec<(NamespacedId, i64)> {
        vec![
            (
                named(block_models::engine::DENSITY.id()),
                i64::from(self.density),
            ),
            (
                named(block_models::engine::FRICTION.id()),
                i64::from(self.friction),
            ),
        ]
    }
}

#[cfg(test)]
mod tests;
