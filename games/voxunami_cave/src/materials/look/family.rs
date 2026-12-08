//! Bringing a material's picture into its **color family** (`ColorFamily`, the owner, 2026-12-02), on the generator's own channels:
//!
//! - **Brightness** and **saturation**: a family has the upper or the lower half of each. A channel whose mean over the picture is in the other half has every value
//!   taken from one, which puts the mean in the half wanted and keeps every difference between pixels. Otherwise it is left as it is.
//! - **Hue**: all hues are turned alike, so that they stay as far from each other as they were, until the hue of the picture's **average color** is at a point of the
//!   family's sixteenth drawn from the material's id (anywhere but its outermost sixteenth at each side). The average is the one the engine gives a block from far off
//!   (`data_packs::average_color`): the mean of the pixels in linear light, written as a color of the screen again. Averaging and turning do not commute, so the turn is
//!   corrected a few times. An average that is all but gray has hardly a hue, and may be left outside the family.
//!
//! All in whole numbers.

use super::{ONE, colour};
use crate::materials::traits::ColorFamily;

/// How often a turn of the hues is tried and corrected: the best of them is taken.
const CORRECTIONS: u32 = 8;
/// How near the aim the hue of an average has to come: this near, it is inside the family wherever the aim is.
const NEAR: u32 = ONE / 256;
/// How many turns, evenly round the circle, are looked through if correcting from none did not come near.
const STARTS: u32 = 64;

/// The number one of linear light: 24 bits after the point.
#[cfg(test)]
const FULL: u32 = 1 << 24;

/// The linear light of each byte of a color of the screen (sRGB), as a number with 24 bits after the point.
#[rustfmt::skip]
const LINEAR_OF_BYTE: [u32; 256] = [
    0, 5_092, 10_185, 15_277, 20_369, 25_462, 30_554, 35_646,
    40_739, 45_831, 50_923, 56_146, 61_682, 67_524, 73_676, 80_144,
    86_931, 94_043, 101_483, 109_255, 117_364, 125_813, 134_607, 143_749,
    153_244, 163_095, 173_306, 183_880, 194_821, 206_133, 217_819, 229_883,
    242_327, 255_157, 268_373, 281_981, 295_983, 310_382, 325_182, 340_386,
    355_996, 372_016, 388_449, 405_298, 422_565, 440_255, 458_369, 476_910,
    495_881, 515_286, 535_127, 555_406, 576_126, 597_291, 618_902, 640_963,
    663_476, 686_443, 709_868, 733_752, 758_099, 782_910, 808_189, 833_938,
    860_159, 886_854, 914_027, 941_680, 969_814, 998_433, 1_027_538, 1_057_133,
    1_087_218, 1_117_798, 1_148_873, 1_180_447, 1_212_520, 1_245_097, 1_278_179, 1_311_767,
    1_345_865, 1_380_475, 1_415_598, 1_451_237, 1_487_394, 1_524_071, 1_561_270, 1_598_994,
    1_637_244, 1_676_023, 1_715_332, 1_755_173, 1_795_550, 1_836_463, 1_877_915, 1_919_907,
    1_962_442, 2_005_522, 2_049_149, 2_093_324, 2_138_049, 2_183_328, 2_229_161, 2_275_550,
    2_322_497, 2_370_005, 2_418_074, 2_466_708, 2_515_908, 2_565_675, 2_616_012, 2_666_920,
    2_718_402, 2_770_458, 2_823_092, 2_876_304, 2_930_097, 2_984_472, 3_039_432, 3_094_977,
    3_151_110, 3_207_832, 3_265_145, 3_323_052, 3_381_553, 3_440_650, 3_500_346, 3_560_641,
    3_621_538, 3_683_038, 3_745_144, 3_807_855, 3_871_176, 3_935_106, 3_999_648, 4_064_803,
    4_130_573, 4_196_960, 4_263_965, 4_331_589, 4_399_836, 4_468_706, 4_538_200, 4_608_321,
    4_679_069, 4_750_448, 4_822_457, 4_895_099, 4_968_376, 5_042_288, 5_116_838, 5_192_027,
    5_267_856, 5_344_328, 5_421_443, 5_499_204, 5_577_611, 5_656_667, 5_736_372, 5_816_729,
    5_897_738, 5_979_402, 6_061_722, 6_144_699, 6_228_335, 6_312_631, 6_397_589, 6_483_210,
    6_569_496, 6_656_448, 6_744_068, 6_832_357, 6_921_317, 7_010_948, 7_101_253, 7_192_233,
    7_283_889, 7_376_223, 7_469_237, 7_562_930, 7_657_306, 7_752_366, 7_848_110, 7_944_540,
    8_041_658, 8_139_465, 8_237_963, 8_337_152, 8_437_035, 8_537_612, 8_638_885, 8_740_855,
    8_843_524, 8_946_893, 9_050_964, 9_155_737, 9_261_215, 9_367_397, 9_474_287, 9_581_885,
    9_690_192, 9_799_210, 9_908_940, 10_019_383, 10_130_542, 10_242_416, 10_355_008, 10_468_318,
    10_582_349, 10_697_100, 10_812_575, 10_928_773, 11_045_697, 11_163_346, 11_281_724, 11_400_831,
    11_520_668, 11_641_236, 11_762_538, 11_884_573, 12_007_344, 12_130_852, 12_255_098, 12_380_082,
    12_505_807, 12_632_274, 12_759_484, 12_887_438, 13_016_137, 13_145_583, 13_275_776, 13_406_719,
    13_538_412, 13_670_857, 13_804_054, 13_938_006, 14_072_712, 14_208_175, 14_344_396, 14_481_375,
    14_619_114, 14_757_615, 14_896_878, 15_036_905, 15_177_696, 15_319_253, 15_461_578, 15_604_671,
    15_748_533, 15_893_166, 16_038_571, 16_184_750, 16_331_702, 16_479_430, 16_627_934, 16_777_216,
];

/// The color of the screen (0 to [`ONE`]) of a linear light, straight between one byte and the next.
fn screen_of(linear: u32) -> u32 {
    let above = LINEAR_OF_BYTE.partition_point(|&entry| entry <= linear);
    if above >= LINEAR_OF_BYTE.len() {
        return ONE;
    }
    let (low, high) = (LINEAR_OF_BYTE[above - 1], LINEAR_OF_BYTE[above]);
    let past = (u64::from(linear - low) << 16) / u64::from(high - low);
    let byte_and_past = (u64::try_from(above - 1).expect("a byte") << 16) + past;
    u32::try_from(byte_and_past / 255).expect("at most one")
}

/// The hue of a color of the screen (each part 0 to [`ONE`]), once round the circle from 0 to [`ONE`]. A gray has no hue and is given 0.
pub(super) fn hue_of(color: [u32; 3]) -> u32 {
    let one = i64::from(ONE);
    let [red, green, blue] = color.map(i64::from);
    let greatest = red.max(green).max(blue);
    let chroma = greatest - red.min(green).min(blue);
    if chroma == 0 {
        return 0;
    }
    // Sixths of the circle from red, with 16 bits after the point.
    let sixths = if greatest == red {
        ((green - blue) * one / chroma).rem_euclid(6 * one)
    } else if greatest == green {
        (blue - red) * one / chroma + 2 * one
    } else {
        (red - green) * one / chroma + 4 * one
    };
    u32::try_from(sixths / 6).expect("from none to one")
}

/// The hue of the average color of some pixels (never none).
fn average_hue(pixels: &[[u8; 3]]) -> u32 {
    let count = u64::try_from(pixels.len()).expect("a picture has few pixels");
    hue_of(std::array::from_fn(|channel| {
        let sum: u64 = pixels
            .iter()
            .map(|pixel| u64::from(LINEAR_OF_BYTE[usize::from(pixel[channel])]))
            .sum();
        screen_of(u32::try_from((sum + count / 2) / count).expect("no greater than the greatest"))
    }))
}

/// A channel's values (each 0 to [`ONE`]), or each taken from [`ONE`], whichever has its mean in the upper half (`high`) or the lower. A mean in the middle counts as
/// in the upper.
fn to_the_half(values: Vec<u32>, high: bool) -> Vec<u32> {
    let sum: u64 = values.iter().map(|&value| u64::from(value)).sum();
    let middle =
        u64::try_from(values.len()).expect("a picture has few pixels") * u64::from(ONE / 2);
    if (sum >= middle) == high {
        values
    } else {
        values.into_iter().map(|value| ONE - value).collect()
    }
}

/// The hue a picture's average is aimed at: in the sixteenth of the circle with its middle at `hue` sixteenths, without a sixteenth of itself at each end, as far
/// across as `place` (0 to [`ONE`]).
fn hue_aim(hue: u8, place: u32) -> u32 {
    let span = ONE / 16 - ONE / 128;
    let across =
        u32::try_from((u64::from(span) * u64::from(place)) >> 16).expect("at most the span");
    (u32::from(hue) * (ONE / 16) + ONE - span / 2 + across) % ONE
}

/// The colors of a picture of these channels (hue, saturation and brightness, pixel after pixel, never none) in a color family, its hue at `place` in the family's
/// sixteenth.
pub(super) fn colors_in(
    [hues, saturations, brightnesses]: [Vec<u32>; 3],
    family: ColorFamily,
    place: u32,
) -> Vec<[u8; 3]> {
    let saturations = to_the_half(saturations, family.saturated());
    let brightnesses = to_the_half(brightnesses, family.bright());
    let aim = hue_aim(family.hue(), place);
    let turned = |turn: u32| -> Vec<[u8; 3]> {
        hues.iter()
            .zip(&saturations)
            .zip(&brightnesses)
            .map(|((&hue, &saturation), &brightness)| {
                colour((hue + turn) % ONE, saturation, brightness)
            })
            .collect()
    };
    // How far the average of a turn's colors is short of the aim, going round the circle.
    let short_of = |colors: &[[u8; 3]]| (aim + ONE - average_hue(colors)) % ONE;
    // (Past half way round, it is nearer the other way.)
    let miss_of = |short: u32| short.min(ONE - short);
    let mut best = (ONE, 0, Vec::new());
    let try_turn = |turn: u32, best: &mut (u32, u32, Vec<[u8; 3]>)| -> u32 {
        let colors = turned(turn);
        let short = short_of(&colors);
        if miss_of(short) < best.0 {
            *best = (miss_of(short), turn, colors);
        }
        short
    };
    let correct_from = |mut turn: u32, best: &mut (u32, u32, Vec<[u8; 3]>)| {
        for _ in 0..CORRECTIONS {
            turn = (turn + try_turn(turn, best)) % ONE;
        }
    };
    correct_from(0, &mut best);
    if best.0 > NEAR {
        // Correcting can swing to and fro where the average's hue moves much faster or slower than the pixels'. So look all round, and correct from the nearest.
        for start in 0..STARTS {
            try_turn(start * (ONE / STARTS), &mut best);
        }
        // Then halve the step about the nearest, which comes closer wherever the hue moves without a jump.
        let mut step = ONE / STARTS / 2;
        while step > 0 && best.0 > NEAR {
            let middle = best.1;
            try_turn((middle + step) % ONE, &mut best);
            try_turn((middle + ONE - step) % ONE, &mut best);
            step /= 2;
        }
    }
    best.2
}

#[cfg(test)]
mod tests;
