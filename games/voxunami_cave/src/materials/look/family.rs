//! Bringing a material's picture into its **color family** (`ColorFamily`, the owner, 2026-12-01): its pixels are adjusted in hue, saturation and lightness so that the
//! picture's **average color** is in the family. The average is the one the engine gives a block from far off (`data_packs::average_color`): the mean of the pixels in
//! linear light, written as a color of the screen again.
//!
//! Three steps, all in whole numbers:
//!
//! 1. **Hue, saturation and lightness of every pixel.** The hues are all turned by what takes the hue of the average to the aim's, so that they stay as far from each
//!    other as they were. Saturations and lightnesses are each drawn toward none or toward full ([`drawn_to`]) until their mean is the aim's, which keeps their order
//!    and never has to cut one off.
//! 2. **Linear light.** What step 1 averages to is near the aim and not on it (an average of colors is not the color of the averages; pixels of many hues average to a
//!    grayer one than they are). Red, green and blue are each drawn toward none or full in linear light until the mean is the aim's, which is then exact.
//! 3. **Bytes**, with what each pixel's rounding left out carried to the next, so that the mean stays where it was put.
//!
//! The aim is a point of the family drawn from the material's id: anywhere in it but its outermost sixteenth at each side. The four levels of lightness are fifths from
//! a tenth to nine tenths, not quarters of the whole range, so that no material is nearly black or white (the owner, 2026-12-01).

use super::ONE;
use crate::materials::traits::ColorFamily;

/// The number one of linear light: 24 bits after the point.
const FULL: u32 = 1 << 24;

/// The linear light of each byte of a color of the screen (sRGB), of [`FULL`].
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

/// The linear light (of [`FULL`]) of a color of the screen from 0 to [`ONE`], straight between one byte and the next.
fn linear_of(value: u32) -> u32 {
    let scaled = u64::from(value.min(ONE)) * 255;
    let byte = (scaled >> 16) as usize;
    if byte >= 255 {
        return FULL;
    }
    let past = scaled & u64::from(ONE - 1);
    let (low, high) = (LINEAR_OF_BYTE[byte], LINEAR_OF_BYTE[byte + 1]);
    low + u32::try_from((u64::from(high - low) * past) >> 16).expect("less than a step")
}

/// The color of the screen (0 to [`ONE`]) of a linear light: [`linear_of`] backward.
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

/// The byte whose linear light is nearest.
fn nearest_byte(linear: i64) -> u8 {
    let above = LINEAR_OF_BYTE.partition_point(|&entry| i64::from(entry) < linear);
    let nearest = if above == 0 {
        0
    } else if above >= LINEAR_OF_BYTE.len() {
        255
    } else if i64::from(LINEAR_OF_BYTE[above]) - linear
        < linear - i64::from(LINEAR_OF_BYTE[above - 1])
    {
        above
    } else {
        above - 1
    };
    u8::try_from(nearest).expect("a byte")
}

/// A hue (once round the circle from 0 to [`ONE`]), a saturation and a lightness (0 to [`ONE`]), as in the HSL of the web's colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hsl {
    pub hue: u32,
    pub saturation: u32,
    pub lightness: u32,
}

/// The hue, saturation and lightness of a color of the screen. A gray has no hue and is given 0.
fn hsl_of(color: [u32; 3]) -> Hsl {
    let one = i64::from(ONE);
    let [red, green, blue] = color.map(i64::from);
    let (greatest, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let chroma = greatest - least;
    let sum = greatest + least;
    // The most chroma there can be at this lightness.
    let room = one - (sum - one).abs();
    let saturation = if room > 0 {
        (chroma * one / room).min(one)
    } else {
        0
    };
    let hue = if chroma == 0 {
        0
    } else {
        // Sixths of the circle from red, with 16 bits after the point.
        let sixths = if greatest == red {
            ((green - blue) * one / chroma).rem_euclid(6 * one)
        } else if greatest == green {
            (blue - red) * one / chroma + 2 * one
        } else {
            (red - green) * one / chroma + 4 * one
        };
        sixths / 6
    };
    let number = |value: i64| u32::try_from(value).expect("from none to one");
    Hsl {
        hue: number(hue),
        saturation: number(saturation),
        lightness: number(sum / 2),
    }
}

/// The color of the screen of a hue, saturation and lightness.
fn color_of(hsl: Hsl) -> [u32; 3] {
    let one = i64::from(ONE);
    let (saturation, lightness) = (i64::from(hsl.saturation), i64::from(hsl.lightness));
    let chroma = saturation * (one - (2 * lightness - one).abs()) / one;
    let sixths = i64::from(hsl.hue % ONE) * 6;
    // The channel that is neither the greatest nor the least: it rises and falls across every sixth.
    let middle = chroma * (one - (sixths % (2 * one) - one).abs()) / one;
    let channels = match sixths / one {
        0 => [chroma, middle, 0],
        1 => [middle, chroma, 0],
        2 => [0, chroma, middle],
        3 => [0, middle, chroma],
        4 => [middle, 0, chroma],
        _ => [chroma, 0, middle],
    };
    let least = lightness - chroma / 2;
    channels.map(|value| u32::try_from((value + least).clamp(0, one)).expect("from none to one"))
}

/// Where in its family a picture's average is put: `place` has three numbers from 0 to [`ONE`] (for hue, saturation and lightness), which go over the whole family but
/// its outermost sixteenth at each side.
pub(crate) fn aim_in(family: ColorFamily, place: [u32; 3]) -> Hsl {
    let across = |span: u32, share: u32| {
        u32::try_from((u64::from(span) * u64::from(share)) >> 16).expect("less than the span")
    };
    // The level `which` of those `width` wide from `start`, without a sixteenth of itself at each end.
    let level = |start: u32, width: u32, which: u8, share: u32| {
        start + u32::from(which) * width + width / 16 + across(width - width / 8, share)
    };
    // A sixteenth of the circle, its middle at `hue` sixteenths, without a sixteenth of itself at each end.
    let sixteenth = ONE / 16 - ONE / 128;
    let hue = u32::from(family.hue()) * (ONE / 16) + ONE - sixteenth / 2;
    Hsl {
        hue: (hue + across(sixteenth, place[0])) % ONE,
        saturation: level(0, ONE / 4, family.saturation(), place[1]),
        lightness: level(ONE / 10, ONE / 5, family.lightness(), place[2]),
    }
}

/// A value of values from 0 to `full` whose mean is `mean`, moved so that their mean is `aim`: toward 0, each by the same share of itself, or toward `full`, each by the
/// same share of what it lacks. The order of the values stays and none leaves the range.
fn drawn_to(value: u32, mean: u32, aim: u32, full: u32) -> u32 {
    let [value, mean, aim, full] = [value, mean, aim, full].map(u64::from);
    let moved = if aim <= mean {
        (value * aim).checked_div(mean).unwrap_or(0)
    } else {
        // (An aim above the mean is at most `full`, so the mean is under it.)
        full - (full - value) * (full - aim) / (full - mean)
    };
    u32::try_from(moved.min(full)).expect("at most full")
}

fn mean_of(values: impl ExactSizeIterator<Item = u32>) -> u32 {
    let count = u64::try_from(values.len()).expect("a picture has few pixels");
    let sum: u64 = values.map(u64::from).sum();
    u32::try_from((sum + count / 2) / count).expect("no greater than the greatest")
}

/// The pixels of a picture (bytes of red, green and blue, never none), adjusted so that their average color is `aim`.
pub(crate) fn brought_to(pixels: &[[u8; 3]], aim: Hsl) -> Vec<[u8; 3]> {
    let screen: Vec<[u32; 3]> = pixels
        .iter()
        .map(|pixel| pixel.map(|byte| (u32::from(byte) * ONE + 127) / 255))
        .collect();
    let average = hsl_of(std::array::from_fn(|channel| {
        screen_of(mean_of(
            screen.iter().map(|pixel| linear_of(pixel[channel])),
        ))
    }));

    // Step 1: in hue, saturation and lightness. (A gray pixel is taken to be of the average's hue, so that color it gains is of the aim's.)
    let each: Vec<Hsl> = screen
        .iter()
        .map(|&pixel| {
            let mut hsl = hsl_of(pixel);
            if hsl.saturation == 0 {
                hsl.hue = average.hue;
            }
            hsl
        })
        .collect();
    let saturation = mean_of(each.iter().map(|pixel| pixel.saturation));
    let lightness = mean_of(each.iter().map(|pixel| pixel.lightness));
    let turn = aim.hue + ONE - average.hue;
    let mut linear: Vec<[u32; 3]> = each
        .iter()
        .map(|pixel| {
            color_of(Hsl {
                hue: (pixel.hue + turn) % ONE,
                saturation: drawn_to(pixel.saturation, saturation, aim.saturation, ONE),
                lightness: drawn_to(pixel.lightness, lightness, aim.lightness, ONE),
            })
            .map(linear_of)
        })
        .collect();

    // Step 2: in linear light, so that the mean is exactly the aim's.
    let wanted = color_of(aim).map(linear_of);
    for (channel, wanted) in wanted.into_iter().enumerate() {
        let mean = mean_of(linear.iter().map(|pixel| pixel[channel]));
        for pixel in &mut linear {
            pixel[channel] = drawn_to(pixel[channel], mean, wanted, FULL);
        }
    }

    // Step 3: to bytes, each pixel's rounding carried to the next.
    let mut left_over = [0_i64; 3];
    linear
        .into_iter()
        .map(|pixel| {
            std::array::from_fn(|channel| {
                let wanted = i64::from(pixel[channel]) + left_over[channel];
                let byte = nearest_byte(wanted);
                left_over[channel] = wanted - i64::from(LINEAR_OF_BYTE[usize::from(byte)]);
                byte
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
