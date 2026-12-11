//! The **hidden properties** of a material of the prototype (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 10): what the server draws for it from the
//! world's secret and **does not send**. A client learns one only as the game tells it. Their names are part of the derivation: renaming one changes every material.
//!
//! | Property | Value | What it is |
//! |---|---|---|
//! | [`DENSITY`] | 20 to 38,600 | kilograms a voxel (a cubic metre): what ships built of it weigh |
//! | [`FRICTION`] | 50 to 1,500 | thousandths: the coefficient of friction of its faces |
//! | [`RESTITUTION`] | 0 to 990 | thousandths: how much of its closing speed it gives back, its rebound |
//! | [`STRENGTH`] | 100 to 50,000 | kilonewtons: the force a face of it takes before it breaks |
//! | [`Squishiness`] | 1 material in 20 | how far other things sink into it, and how it gives way |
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
//!
//! **Rebound** (the owner, 2026-12-06: *rare above 10 in 100, possible up to 99 in 100, which is extremely rare*): a share `u` is drawn as for the others, then read off a **table of
//! quantiles**, [`RESTITUTION_QUANTILES`], by straight lines between its points (so the table is the whole distribution and can be read as it stands): half of the table's materials rebound
//! under 0.02, 9 in 10 under 0.06, 97 in 100 under 0.1, 995 in 1,000 under 0.3, 9,995 in 10,000 under 0.65, and the very top of the shares reach 0.99. **Tied** to what shows
//! (as the friction is): a metal's share is moved a quarter of the way to the top of the shares, and a smooth surface's up to an eighth (`(255 - roughness) / 255` of it), so
//! what is hard and polished rebounds more, with the odds above 0.1 near 4 in 100 over all materials. The tie moves only the share, so the order of the shares is kept.
//!
//! **Strength** (the owner, 2026-12-08: blocks break under impacts and crushing weight, with game numbers; stone is 2,000): a triangle over the logarithm of the strength,
//! from 200 to 12,500 with its peak at 1,500, drawn as density is from its own property draw. **Tied**, as real things are: moved by half as many octaves as the density is from
//! 1,000 (at most one either way), so that dense materials tend to be strong, and a **metal** is moved an octave up. So the whole range is 100 to 50,000.
//!
//! **Squishiness** (the owner, 2026-12-09: *just some materials*; `docs/specs/squishy-blocks-spec.md`): **one material in 20 that is not a metal gives way** (I chose the number from "about 1 in 20" in
//! the plan, the owner's to overrule). A share drawn as for the others, [`SQUISH`], decides: under a fifteenth of the range for a material that is not a metal (a quarter of all are
//! metals, so that is 1 in 20 of all but a few). **Tied** to what shows, by the one tie I am sure of: a metal rarely gives way (the owner, 2026-12-11: *about 1 in 80 metals*, an
//! eightieth of the range, the same draw, so that it is among those that would have been squishy). The numbers of one that does are each drawn from a property draw of
//! their own, evenly between limits: how deep, 0.2 to 0.8 of a block; how far one face sinks under a block of water, 0.02 to 0.4 of a block; how fast bouncing dies, 50 to 1,500
//! thousandths of critical damping. Then the kinds, each by whether a second share is under its odds and a first within its limits: damping of rocking of its own (1 in 2, 50 to
//! 1,500), coming back slower (1 in 8, 2 to 12 times), firming (1 in 4, doubling at 0.2 to 0.6 of a block) and crumpling (1 in 8, 1.5 to 6 times the 10 kilonewtons of the standard
//! load for a face). The draws are of the names below, which are part of the derivation as the others are.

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

/// The name the rebound is drawn by.
pub const RESTITUTION: &str = "voxunami_cave:restitution";

/// The greatest rebound a material has, in thousandths.
pub const HIGHEST_RESTITUTION: u16 = 990;

/// The distribution of the rebound as points `(share in ten-thousandths, rebound in thousandths)`, from the lowest share to the highest, with straight lines between them.
pub const RESTITUTION_QUANTILES: [(u32, u16); 7] = [
    (0, 0),
    (5_000, 20),
    (9_000, 60),
    (9_700, 100),
    (9_950, 300),
    (9_995, 650),
    (10_000, HIGHEST_RESTITUTION),
];

/// How far a metal's share is moved toward the top, and a perfectly smooth surface's, in 256ths of the way.
const METAL_REACH: u64 = 64;
const SMOOTH_REACH: u64 = 32;

/// The name the strength is drawn by.
pub const STRENGTH: &str = "voxunami_cave:strength";

/// The least, peak and greatest force of the triangle a material's strength is drawn from, in kilonewtons, before it is moved by the density and the metal.
pub const LOWEST_DRAWN_STRENGTH: u32 = 200;
pub const PEAK_DRAWN_STRENGTH: u32 = 1_500;
pub const HIGHEST_DRAWN_STRENGTH: u32 = 12_500;
/// The least and greatest force a face of a material takes before it breaks, in kilonewtons.
pub const LOWEST_STRENGTH: u32 = 100;
pub const HIGHEST_STRENGTH: u32 = 50_000;

/// Their logarithms to base two, with 32 bits after the point, rounded to the nearest.
const LOWEST_LOGARITHM: u64 = 18_562_539_823;
const PEAK_LOGARITHM: u64 = 42_802_717_582;
const HIGHEST_LOGARITHM: u64 = 65_439_467_022;
const LOWEST_FRICTION_LOGARITHM: u64 = 24_240_177_758;
const PEAK_FRICTION_LOGARITHM: u64 = 39_637_474_456;
const HIGHEST_FRICTION_LOGARITHM: u64 = 45_315_112_392;
const LOWEST_STRENGTH_LOGARITHM: u64 = 32_830_112_350;
const PEAK_STRENGTH_LOGARITHM: u64 = 45_315_112_392;
const HIGHEST_STRENGTH_LOGARITHM: u64 = 58_452_960_748;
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

/// The strength, in kilonewtons, with the share `share` of the triangle below it, for a material whose density has the share `density_share` below it, that is a metal or not.
fn strength_at(share: u32, density_share: u32, metal: bool) -> u32 {
    let drawn = triangle_at(
        share,
        LOWEST_STRENGTH_LOGARITHM,
        PEAK_STRENGTH_LOGARITHM,
        HIGHEST_STRENGTH_LOGARITHM,
    );
    let density = triangle_at(
        density_share,
        LOWEST_LOGARITHM,
        PEAK_LOGARITHM,
        HIGHEST_LOGARITHM,
    );
    // Half as many octaves as the density is from that of water, at most one; and a metal an octave more.
    let tie = ((density as i64 - PEAK_LOGARITHM as i64) / 2).clamp(-OCTAVE, OCTAVE)
        + if metal { OCTAVE } else { 0 };
    let logarithm = u64::try_from(i64::try_from(drawn).expect("a logarithm is small") + tie)
        .expect("an octave under the lowest drawn is over zero");
    two_to_the(logarithm).clamp(LOWEST_STRENGTH, HIGHEST_STRENGTH)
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

/// The rebound, in thousandths, with the share `share` of the table below it, for a material of this roughness (0 to 255) that is a metal or not.
fn restitution_at(share: u32, roughness: u8, metal: bool) -> u16 {
    // Moved toward the top of the shares: a part of the way that is a quarter for a metal and up to an eighth for a smooth surface.
    let metal_reach = if metal { METAL_REACH } else { 0 };
    let reach = metal_reach + SMOOTH_REACH * (255 - u64::from(roughness)) / 255;
    let share = u64::from(share);
    let share = share + (((u64::from(u32::MAX) - share) * reach) >> 8);
    // The point of the table, in ten-thousandths of the range, with 32 bits after the point: `share` of `u32::MAX` is 10,000.
    let at = share * 10_000;
    let whole = u64::from(u32::MAX);
    for pair in RESTITUTION_QUANTILES.windows(2) {
        let ((low_at, low), (high_at, high)) = (pair[0], pair[1]);
        if at <= u64::from(high_at) * whole {
            let along = at - u64::from(low_at) * whole;
            let length = u64::from(high_at - low_at) * whole;
            let rise = u64::from(high - low);
            // Rounded to the nearest.
            let step = (rise * along * 2 + length) / (length * 2);
            return low + u16::try_from(step).expect("no more than the rise");
        }
    }
    unreachable!("the share is at most the top of the table")
}

/// The names a material's squishiness is drawn by.
pub const SQUISH: &str = "voxunami_cave:squish";
pub const SQUISH_DEPTH: &str = "voxunami_cave:squish_depth";
pub const SQUISH_SAG: &str = "voxunami_cave:squish_sag";
pub const SQUISH_DAMPING: &str = "voxunami_cave:squish_damping";
pub const SQUISH_TILT_DAMPING: &str = "voxunami_cave:squish_tilt_damping";
pub const SQUISH_SLOW_RETURN: &str = "voxunami_cave:squish_slow_return";
pub const SQUISH_FIRMING: &str = "voxunami_cave:squish_firming";
pub const SQUISH_CRUMPLE: &str = "voxunami_cave:squish_crumple";

/// The share of the range under which a material is squishy: a fifteenth for one that is not a metal (so that 1 in 20 of all are, with a quarter of all metals), and an eightieth for a
/// metal (the owner, 2026-12-11: *rare squishy metals, about 1 in 80*). Both read the same draw, so the metals that are squishy are some of those that would be if they were not metals.
const SQUISHY_OTHERS_SHARE: u32 = u32::MAX / 15;
const SQUISHY_METALS_SHARE: u32 = u32::MAX / 80;

/// The limits of what a squishy material is given, in thousandths of what each is of (a block, critical damping, a block, the standard load).
pub const LOWEST_SQUISH_DEPTH: u16 = 200;
pub const HIGHEST_SQUISH_DEPTH: u16 = 800;
pub const LOWEST_SQUISH_SAG: u16 = 20;
pub const HIGHEST_SQUISH_SAG: u16 = 400;
pub const LOWEST_SQUISH_DAMPING: u16 = 50;
pub const HIGHEST_SQUISH_DAMPING: u16 = 1_500;

/// How a material gives way. All 0 is a material that does not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Squishiness {
    /// Thousandths of a block it can be pushed in; 0 for a material that does not give way.
    pub depth: u16,
    pub sag: u16,
    pub damping: u16,
    pub tilt_damping: u16,
    pub slow_return: u16,
    pub firming: u16,
    pub crumple: u16,
}

/// A share of the range, 32 bits after the point, of the range `low` to `high`, rounded down.
fn between(share: u32, low: u16, high: u16) -> u16 {
    low + u16::try_from((u64::from(high - low) * u64::from(share)) >> 32).expect("within the range")
}

/// What a material is given of squishiness, from its property draws (`draw` gives the 32 bytes of one by name), for one that is a metal or not.
fn squishiness_at(draw: &dyn Fn(&str) -> [u8; 32], metal: bool) -> Squishiness {
    let shares = |name: &str| {
        let bytes = draw(name);
        let share = |at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        (share(0), share(4))
    };
    // A fifteenth of the range for what is not a metal and an eightieth for a metal: a metal that gives way is one of those that would if it were not a metal.
    let range = if metal {
        SQUISHY_METALS_SHARE
    } else {
        SQUISHY_OTHERS_SHARE
    };
    if shares(SQUISH).0 >= range {
        return Squishiness::default();
    }
    let value = |name: &str, low: u16, high: u16| between(shares(name).0, low, high);
    // A kind, if a second share is under its odds (in 256ths): its value from the first.
    let kind = |name: &str, odds: u32, low: u16, high: u16| {
        let (first, second) = shares(name);
        (second >> 24 < odds).then(|| between(first, low, high))
    };
    Squishiness {
        depth: value(SQUISH_DEPTH, LOWEST_SQUISH_DEPTH, HIGHEST_SQUISH_DEPTH),
        sag: value(SQUISH_SAG, LOWEST_SQUISH_SAG, HIGHEST_SQUISH_SAG),
        damping: value(
            SQUISH_DAMPING,
            LOWEST_SQUISH_DAMPING,
            HIGHEST_SQUISH_DAMPING,
        ),
        tilt_damping: kind(SQUISH_TILT_DAMPING, 128, 50, 1_500).unwrap_or(0),
        slow_return: kind(SQUISH_SLOW_RETURN, 32, 2_000, 12_000).unwrap_or(0),
        firming: kind(SQUISH_FIRMING, 64, 200, 600).unwrap_or(0),
        crumple: kind(SQUISH_CRUMPLE, 32, 1_500, 6_000).unwrap_or(0),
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
    /// The rebound in thousandths.
    pub restitution: u16,
    /// The force a face takes before it breaks, in kilonewtons.
    pub strength: u32,
    /// How it gives way, if it does.
    pub squish: Squishiness,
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
            restitution: restitution_at(share(RESTITUTION), traits.roughness, traits.metal),
            strength: strength_at(share(STRENGTH), share(DENSITY), traits.metal),
            squish: squishiness_at(&|name| draws.property(&named(name)), traits.metal),
        }
    }

    /// As the server keeps them of the material's block: the block properties they are the values of, which are not sent.
    pub fn for_the_server(self) -> Vec<(NamespacedId, i64)> {
        let mut properties = vec![
            (
                named(block_models::engine::DENSITY.id()),
                i64::from(self.density),
            ),
            (
                named(block_models::engine::FRICTION.id()),
                i64::from(self.friction),
            ),
            (
                named(block_models::engine::RESTITUTION.id()),
                i64::from(self.restitution),
            ),
            (
                named(block_models::engine::STRENGTH.id()),
                i64::from(self.strength),
            ),
        ];
        let squish = self.squish;
        if squish.depth > 0 {
            // (What is 0 is the property's default.)
            let all = [
                (&block_models::engine::SQUISH_DEPTH, squish.depth),
                (&block_models::engine::SQUISH_SAG, squish.sag),
                (&block_models::engine::SQUISH_DAMPING, squish.damping),
            ];
            let kinds = [
                (
                    &block_models::engine::SQUISH_TILT_DAMPING,
                    squish.tilt_damping,
                ),
                (
                    &block_models::engine::SQUISH_SLOW_RETURN,
                    squish.slow_return,
                ),
                (&block_models::engine::SQUISH_FIRMING, squish.firming),
                (&block_models::engine::SQUISH_CRUMPLE, squish.crumple),
            ];
            properties.extend(
                all.into_iter()
                    .chain(kinds.into_iter().filter(|&(_, value)| value > 0))
                    .map(|(key, value)| (named(key.id()), i64::from(value))),
            );
        }
        properties
    }
}

#[cfg(test)]
mod tests;
