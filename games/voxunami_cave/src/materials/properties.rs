//! The **hidden properties** of a material of the prototype (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 10): what the server draws for it from the
//! world's secret and **does not send**. A client learns one only as the game tells it. Their names are part of the derivation: renaming one changes every material.
//!
//! | Property | Value | What it is |
//! |---|---|---|
//! | [`DENSITY`] | 20 to 38,600 | kilograms a voxel (a cubic metre): what ships built of it weigh |
//!
//! **Density** (the owner, 2026-12-04): a triangle over the **logarithm** of the density, from 20 (half the density of an aerogel, as chosen) to 38,600 (twice
//! tungsten), with its peak at water, 1,000. So every doubling is an equal step: about half of materials are lighter than water, 1 in 11 is under 100 and 1 in 19 is
//! denser than lead.
//!
//! **The formula** (from the first release a file format). The first four bytes of the property's draw, little end first, are a share `u` from 0 to under 1 (in 32
//! bits after the point). With `a`, `c` and `b` the logarithms to base two of the lowest, the peak and the highest (32 bits after the point, the constants below):
//! if `u (b - a) < (c - a)`, `x = a + √(u (b - a) (c - a))`, else `x = b - √((1 - u) (b - a) (b - c))`, the roots rounded down. The density is two to the `x`,
//! rounded to the nearest. Whole-number arithmetic throughout.

use namespaced_id::NamespacedId;
use secret_derivation::MaterialDraws;

/// The name the density is drawn by.
pub const DENSITY: &str = "voxunami_cave:density";

/// The least and greatest density a material has and the one at the peak, in kilograms a voxel.
pub const LOWEST_DENSITY: u32 = 20;
pub const PEAK_DENSITY: u32 = 1_000;
pub const HIGHEST_DENSITY: u32 = 38_600;

/// Their logarithms to base two, with 32 bits after the point, rounded to the nearest.
const LOWEST_LOGARITHM: u64 = 18_562_539_823;
const PEAK_LOGARITHM: u64 = 42_802_717_582;
const HIGHEST_LOGARITHM: u64 = 65_439_467_022;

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

/// The density with the share `share` (32 bits after the point) of the distribution below it.
fn density_at(share: u32) -> u32 {
    let share = u128::from(share);
    let range = u128::from(HIGHEST_LOGARITHM - LOWEST_LOGARITHM);
    let rising = u128::from(PEAK_LOGARITHM - LOWEST_LOGARITHM);
    let falling = u128::from(HIGHEST_LOGARITHM - PEAK_LOGARITHM);
    // (A product of two numbers with 32 bits after the point has 64, and its square root 32 again.)
    let root = |part: u128, side: u128| {
        u64::try_from((((part * range) >> 32) * side).isqrt()).expect("no longer than the range")
    };
    let logarithm = if share * range < rising << 32 {
        LOWEST_LOGARITHM + root(share, rising)
    } else {
        HIGHEST_LOGARITHM - root((1 << 32) - share, falling)
    };
    two_to_the(logarithm).clamp(LOWEST_DENSITY, HIGHEST_DENSITY)
}

fn named(name: &str) -> NamespacedId {
    name.parse().expect("a constant identifier is valid")
}

/// The hidden properties of one material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialProperties {
    /// Kilograms a voxel.
    pub density: u32,
}

impl MaterialProperties {
    /// What a material is given, each property drawn on its own (so that knowing one says nothing of another or of a visible trait).
    pub fn drawn(draws: &MaterialDraws) -> Self {
        let bytes = draws.property(&named(DENSITY));
        Self {
            density: density_at(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
        }
    }

    /// As the server keeps them of the material's block: the block properties they are the values of, which are not sent.
    pub fn for_the_server(self) -> Vec<(NamespacedId, i64)> {
        vec![(
            named(block_models::engine::DENSITY.id()),
            i64::from(self.density),
        )]
    }
}

#[cfg(test)]
mod tests;
