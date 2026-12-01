//! The **prototype** texture generator of materials: a material's picture, drawn from its id alone (`docs/specs/procedural-materials-spec.md`,
//! section 10). Red, green and blue only, one picture for every face.
//!
//! The picture is made of three channels (hue, saturation, brightness), each with noise of its own and **five numbers**, fifteen in all, which
//! the id gives:
//!
//! | Number | Range | What it does |
//! |---|---|---|
//! | minimum, maximum | 0 to 1 | the noise moves the channel between these and never past them |
//! | low frequency intensity | 0 to 1 | how far noise of [`LOW_CELLS`] cells across a face moves it |
//! | high frequency intensity | 0 to 1 | how far noise of [`HIGH_CELLS`] cells across a face moves it |
//! | exponent | 0.25 to 4, evenly in its logarithm | post-processing of what the noise made, raised to it (see below) |
//!
//! With the noise `low` and `high` each from -1 to 1: `t = 1/2 + low_intensity * low + high_intensity * high`, held between 0 and 1. Then,
//! for hue and saturation, `value = (minimum + (maximum - minimum) * t) ^ exponent`, and for brightness
//! `value = minimum + (maximum - minimum) * t ^ exponent` (the owner, 2026-11-30), so that the minimum and maximum of brightness are its
//! limits whatever the exponent ([`Raised`]). At the pixels of a face nine in ten values of either noise are within about
//! half of nothing (measured over 2,000 materials: -0.51 to 0.51 low, -0.46 to 0.46 high), so one frequency at full intensity takes about
//! the whole of the range, and two together reach its ends and stay there in places.
//!
//! Everything is **whole-number arithmetic** (numbers with 16 bits after the point), so a picture is the same on every machine. The bytes taken
//! from the id are BLAKE3 in its key derivation mode with the context `CONTEXT` over the id's text: fifteen numbers of two bytes each (the five of hue,
//! then of saturation, then of brightness, in the order of the table, the first two of a channel being two draws of which the lesser is the
//! minimum), then for each channel a gradient (one byte) for each corner of the low noise and of the high.
//!
//! A material that has **visible traits** ([`VisibleTraits`]) is drawn from the same picture ([`Look::picture_with`]): adjusted so that its average color is in the
//! material's color family (the `family` module; three more numbers of two bytes each from the id, after the rest, say where in the family), and with a specular
//! picture (LabPBR `_s`) that makes it as rough as the trait says all over, and a metal or not. Without them (a material nobody has been told the traits of, and one
//! made by the development command, which has none) the picture is the one the id alone gives.
//!
//! This is a prototype: no generator version is released, so any of this may change, and every material with it.

use data_packs::Tile;
use namespaced_id::NamespacedId;

use crate::materials::traits::VisibleTraits;

mod family;

/// The green of the specular picture of a metal, which is what the renderer reads as one (230 and up).
const METAL_REFLECTANCE: u8 = 255;
/// The green of the specular picture of anything else: the reflectance of an ordinary solid, about 4 in 100.
const PLAIN_REFLECTANCE: u8 = 10;

/// The number one, with 16 bits after the point.
pub const ONE: u32 = 1 << 16;
/// The side of a material's picture, in pixels: that of the game's other pictures.
pub const SIZE: u32 = 16;
/// The cells of the low noise across a face.
pub const LOW_CELLS: u32 = 2;
/// The cells of the high noise across a face.
pub const HIGH_CELLS: u32 = 8;

/// What the bytes drawn from an id are drawn for (BLAKE3's key derivation mode): changing it changes every material.
const CONTEXT: &str = "voxunami 2026-11-30 prototype material look";
/// The bytes of the gradients of one channel.
const GRADIENTS_OF_A_CHANNEL: usize = (LOW_CELLS * LOW_CELLS + HIGH_CELLS * HIGH_CELLS) as usize;
/// All the bytes an id gives: the fifteen numbers, the gradients, and three numbers for where in a color family the average is put.
const DRAWN_BYTES: usize = 15 * 2 + 3 * GRADIENTS_OF_A_CHANNEL + 3 * 2;

/// Eight vectors of length one, evenly round the circle: the gradients of the noise.
const DIRECTIONS: [(i64, i64); 8] = [
    (65_536, 0),
    (46_341, 46_341),
    (0, 65_536),
    (-46_341, 46_341),
    (-65_536, 0),
    (-46_341, -46_341),
    (0, -65_536),
    (46_341, -46_341),
];
/// The square root of two: noise with gradients of length one reaches 0.7071 at most, and this stretches it to 1.
const STRETCH: i64 = 92_682;

/// The five numbers of one channel, each with 16 bits after the point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub minimum: u32,
    pub maximum: u32,
    pub low_intensity: u32,
    pub high_intensity: u32,
    pub exponent: u32,
}

/// What a channel's exponent is applied to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raised {
    /// The share of the way from the minimum to the maximum that the noise gives, so that those two stay the limits of the channel
    /// (brightness).
    Share,
    /// The value between the minimum and the maximum (hue and saturation).
    Value,
}

impl Channel {
    /// The channel where the two noises are `low` and `high` (from -[`ONE`] to [`ONE`]).
    fn value(&self, low: i64, high: i64, raised: Raised) -> u32 {
        let one = i64::from(ONE);
        let sum =
            (i64::from(self.low_intensity) * low + i64::from(self.high_intensity) * high) >> 16;
        let share = u32::try_from((one / 2 + sum).clamp(0, one)).expect("from none to one");
        let between = |share: u32| {
            let range = i64::from(self.maximum) - i64::from(self.minimum);
            let value = i64::from(self.minimum) + ((range * i64::from(share)) >> 16);
            u32::try_from(value).expect("between a minimum and a maximum")
        };
        match raised {
            Raised::Share => between(power(share, self.exponent)),
            Raised::Value => power(between(share), self.exponent),
        }
    }
}

/// The fifteen numbers of a material's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parameters {
    pub hue: Channel,
    pub saturation: Channel,
    pub brightness: Channel,
}

/// Everything a material's picture is drawn from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub parameters: Parameters,
    /// For each channel, the gradients of its low noise and then of its high.
    gradients: [[u8; GRADIENTS_OF_A_CHANNEL]; 3],
    /// Where in a color family the average color goes, if the material has one: hue, saturation and lightness, each 0 to 1.
    place_in_family: [u32; 3],
}

impl Look {
    /// What the id of a material gives.
    pub fn of(material: &NamespacedId) -> Self {
        let mut bytes = [0; DRAWN_BYTES];
        blake3::Hasher::new_derive_key(CONTEXT)
            .update(material.as_str().as_bytes())
            .finalize_xof()
            .fill(&mut bytes);
        let (numbers, rest) = bytes.split_at(15 * 2);
        // A number from 0 to 1, both ends included.
        let number = |index: usize| {
            let drawn = u16::from_le_bytes([numbers[2 * index], numbers[2 * index + 1]]);
            (u32::from(drawn) * ONE + 32_767) / 65_535
        };
        let channel = |first: usize| {
            let (a, b) = (number(first), number(first + 1));
            // Evenly in its logarithm: 2 to a power from -2 to 2.
            let logarithm = 4 * i64::from(number(first + 4)) - 2 * i64::from(ONE);
            Channel {
                minimum: a.min(b),
                maximum: a.max(b),
                low_intensity: number(first + 2),
                high_intensity: number(first + 3),
                exponent: u32::try_from(two_to_the(logarithm)).expect("at most 4"),
            }
        };
        Self {
            parameters: Parameters {
                hue: channel(0),
                saturation: channel(5),
                brightness: channel(10),
            },
            gradients: std::array::from_fn(|which| {
                std::array::from_fn(|corner| rest[which * GRADIENTS_OF_A_CHANNEL + corner])
            }),
            place_in_family: std::array::from_fn(|which| {
                let at = 3 * GRADIENTS_OF_A_CHANNEL + 2 * which;
                let drawn = u16::from_le_bytes([rest[at], rest[at + 1]]);
                (u32::from(drawn) * ONE + 32_767) / 65_535
            }),
        }
    }

    /// The values of the channel numbered `which` (hue, saturation, brightness), pixel after pixel, row after row.
    fn channel_values(&self, which: usize) -> Vec<u32> {
        let (channel, raised) = [
            (self.parameters.hue, Raised::Value),
            (self.parameters.saturation, Raised::Value),
            (self.parameters.brightness, Raised::Share),
        ][which];
        let (low, high) = self.gradients[which].split_at((LOW_CELLS * LOW_CELLS) as usize);
        // The middle of a pixel, in cells.
        let place = |pixel: u32, cells: u32| (2 * pixel + 1) * cells * ONE / (2 * SIZE);
        let stretched = |x: u32, y: u32, cells: u32, gradients: &[u8]| {
            (noise(place(x, cells), place(y, cells), cells, gradients) * STRETCH) >> 16
        };
        (0..SIZE)
            .flat_map(|y| (0..SIZE).map(move |x| (x, y)))
            .map(|(x, y)| {
                channel.value(
                    stretched(x, y, LOW_CELLS, low),
                    stretched(x, y, HIGH_CELLS, high),
                    raised,
                )
            })
            .collect()
    }

    /// The picture's colors, pixel after pixel, row after row.
    fn colors(&self) -> Vec<[u8; 3]> {
        let [hues, saturations, brightnesses] =
            std::array::from_fn(|which| self.channel_values(which));
        hues.into_iter()
            .zip(saturations)
            .zip(brightnesses)
            .map(|((hue, saturation), brightness)| colour(hue, saturation, brightness))
            .collect()
    }

    /// The picture from the id alone: [`SIZE`] by [`SIZE`] opaque pixels that repeat without a seam, with no companion pictures (so no light of its own).
    pub fn picture(&self) -> Tile {
        tile(&self.colors())
    }

    /// The picture of a material with visible traits: its average color in the color family, and a specular picture that says how rough it is and whether a metal
    /// (which has no light of its own either).
    pub fn picture_with(&self, traits: &VisibleTraits) -> Tile {
        let aim = family::aim_in(traits.color_family, self.place_in_family);
        let colors = family::brought_to(&self.colors(), aim);
        let reflectance = if traits.metal {
            METAL_REFLECTANCE
        } else {
            PLAIN_REFLECTANCE
        };
        // Smoothness, reflectance, no porosity or scattering, and an alpha of 255, which in this format is no light of its own.
        let specular = [255 - traits.roughness, reflectance, 0, 255].repeat(colors.len());
        tile(&colors).with_specular(specular)
    }
}

/// Opaque pixels of these colors.
fn tile(colors: &[[u8; 3]]) -> Tile {
    let pixels = colors
        .iter()
        .flat_map(|&[red, green, blue]| [red, green, blue, 255])
        .collect();
    Tile::from_rgba(SIZE, pixels)
}

/// Gradient noise (Perlin's) at a place given in cells, which repeats every `cells` of them each way; `gradients` has one for each of the
/// `cells * cells` corners, row after row. From -0.7071 to 0.7071, and nothing at the corners.
fn noise(x: u32, y: u32, cells: u32, gradients: &[u8]) -> i64 {
    let one = i64::from(ONE);
    // The two corners round a coordinate, and how far past the first it is.
    let split = |coordinate: u32| {
        let cell = coordinate >> 16;
        (
            cell % cells,
            (cell + 1) % cells,
            i64::from(coordinate & (ONE - 1)),
        )
    };
    let (left, right, across) = split(x);
    let (above, below, down) = split(y);
    let slope = |column: u32, row: u32, dx: i64, dy: i64| {
        let (gradient_x, gradient_y) =
            DIRECTIONS[usize::from(gradients[(row * cells + column) as usize] % 8)];
        (gradient_x * dx + gradient_y * dy) >> 16
    };
    // Perlin's easing, 6t^5 - 15t^4 + 10t^3: level at both ends, so that the cells join without a crease.
    let ease = |t: i64| {
        let cubed = (((t * t) >> 16) * t) >> 16;
        let rest = ((t * (6 * t - 15 * one)) >> 16) + 10 * one;
        (cubed * rest) >> 16
    };
    let mix = |from: i64, to: i64, share: i64| from + (((to - from) * share) >> 16);
    let top = mix(
        slope(left, above, across, down),
        slope(right, above, across - one, down),
        ease(across),
    );
    let bottom = mix(
        slope(left, below, across, down - one),
        slope(right, below, across - one, down - one),
        ease(across),
    );
    mix(top, bottom, ease(down))
}

/// The square roots of two, taken again and again, with 30 bits after the point: 2^(1/2), 2^(1/4), and so on.
const ROOTS_OF_TWO: [u64; 16] = {
    let mut roots = [0; 16];
    let mut last: u64 = 2 << 30;
    let mut index = 0;
    while index < 16 {
        last = (last << 30).isqrt();
        roots[index] = last;
        index += 1;
    }
    roots
};

/// The logarithm to base 2 of a number above nothing, both with 16 bits after the point.
fn logarithm_of(value: u32) -> i64 {
    let highest = value.ilog2();
    // The number divided by the power of two under it, so from 1 to 2, with 30 bits after the point.
    let mut rest = u64::from(value) << (30 - highest);
    let mut fraction = 0;
    // Squaring doubles the logarithm: whether that passes 1 is the next bit of it.
    for bit in (0..16).rev() {
        rest = (rest * rest) >> 30;
        if rest >= 2 << 30 {
            rest >>= 1;
            fraction |= 1 << bit;
        }
    }
    ((i64::from(highest) - 16) << 16) + fraction
}

/// Two to a power, both with 16 bits after the point, for powers of at most a few.
fn two_to_the(power: i64) -> u64 {
    let whole = power >> 16;
    let mut value: u64 = 1 << 30;
    for (index, root) in ROOTS_OF_TWO.iter().enumerate() {
        if power & (1 << (15 - index)) != 0 {
            value = (value * root) >> 30;
        }
    }
    // From 30 bits after the point to 16, and the whole part of the power.
    let shift = 14 - whole;
    match u32::try_from(shift) {
        Ok(shift) if shift < 64 => (value + ((1 << shift) >> 1)) >> shift,
        Ok(_) => 0,
        Err(_) => value << (-shift),
    }
}

/// `base` (from 0 to 1) raised to `exponent`, all with 16 bits after the point.
fn power(base: u32, exponent: u32) -> u32 {
    if base == 0 {
        return 0;
    }
    let logarithm = (i64::from(exponent) * logarithm_of(base)) >> 16;
    u32::try_from(two_to_the(logarithm).min(u64::from(ONE))).expect("at most one")
}

/// The red, green and blue of a hue (once round the circle from 0 to 1: red, yellow, green, cyan, blue, magenta), a saturation and a
/// brightness, each from 0 to 1.
fn colour(hue: u32, saturation: u32, brightness: u32) -> [u8; 3] {
    let one = u64::from(ONE);
    let (saturation, brightness) = (u64::from(saturation), u64::from(brightness));
    let sixths = u64::from(hue) * 6;
    let past = sixths & (one - 1);
    let part = |lost: u64| (brightness * (one - lost)) >> 16;
    let (least, falling, rising) = (
        part(saturation),
        part((saturation * past) >> 16),
        part((saturation * (one - past)) >> 16),
    );
    let channels = match (sixths >> 16) % 6 {
        0 => [brightness, rising, least],
        1 => [falling, brightness, least],
        2 => [least, brightness, rising],
        3 => [least, falling, brightness],
        4 => [rising, least, brightness],
        _ => [brightness, least, falling],
    };
    channels.map(|value| u8::try_from((value * 255 + one / 2) >> 16).expect("at most 255"))
}

#[cfg(test)]
mod tests;
