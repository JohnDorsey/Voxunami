//! The prototype texture generator: its fifteen numbers, its noise, its post-processing, its colours and its pictures.

use namespaced_id::NamespacedId;
use proptest::prelude::*;

use super::*;
use crate::materials::traits::ColorFamily;

/// Material ids that differ in their digits only.
fn material(number: u32) -> NamespacedId {
    format!("voxunami_cave:m{number:032x}")
        .parse()
        .expect("a material id is an identifier")
}

fn channels(parameters: &Parameters) -> [Channel; 3] {
    [parameters.hue, parameters.saturation, parameters.brightness]
}

/// A channel that is `value` wherever it is sampled, before the exponent of one.
fn flat(value: u32) -> Channel {
    Channel {
        minimum: value,
        maximum: value,
        low_intensity: 0,
        high_intensity: 0,
        exponent: ONE,
    }
}

fn number(value: u32) -> f64 {
    f64::from(value) / f64::from(ONE)
}

#[test]
fn the_fifteen_numbers_are_in_their_ranges_and_each_differs_from_material_to_material() {
    let all: Vec<[Channel; 3]> = (0..2000)
        .map(|n| channels(&Look::of(&material(n)).parameters))
        .collect();
    for look in &all {
        for channel in look {
            assert!(channel.minimum <= channel.maximum, "{channel:?}");
            assert!(channel.maximum <= ONE, "{channel:?}");
            assert!(channel.low_intensity <= ONE, "{channel:?}");
            assert!(channel.high_intensity <= ONE, "{channel:?}");
            assert!(
                (ONE / 4..=ONE * 4).contains(&channel.exponent),
                "{channel:?}"
            );
        }
    }
    type Field = fn(&Channel) -> u32;
    let fields: [Field; 5] = [
        |c| c.minimum,
        |c| c.maximum,
        |c| c.low_intensity,
        |c| c.high_intensity,
        |c| c.exponent,
    ];
    // Fifteen numbers, no two of them the same one under two names.
    let columns: Vec<Vec<u32>> = (0..3)
        .flat_map(|channel| {
            let all = &all;
            fields
                .iter()
                .map(move |field| all.iter().map(|look| field(&look[channel])).collect())
        })
        .collect();
    assert_eq!(columns.len(), 15);
    for (index, column) in columns.iter().enumerate() {
        let mut values = column.clone();
        values.sort_unstable();
        values.dedup();
        assert!(values.len() > 1500, "number {index} takes few values");
        for (other_index, other) in columns.iter().enumerate().skip(index + 1) {
            assert_ne!(column, other, "numbers {index} and {other_index}");
        }
    }
}

#[test]
fn an_exponent_is_as_often_below_one_as_above_it_and_reaches_both_ends() {
    let exponents: Vec<f64> = (0..2000)
        .flat_map(|n| channels(&Look::of(&material(n)).parameters))
        .map(|channel| number(channel.exponent))
        .collect();
    let below = exponents.iter().filter(|e| **e < 1.0).count() as f64 / exponents.len() as f64;
    assert!((0.46..0.54).contains(&below), "{below} of them are below 1");
    // Evenly spread in its logarithm: a quarter of them below a half, a quarter above 2.
    let below_half = exponents.iter().filter(|e| **e < 0.5).count() as f64 / exponents.len() as f64;
    assert!((0.22..0.28).contains(&below_half), "{below_half}");
    let above_two = exponents.iter().filter(|e| **e > 2.0).count() as f64 / exponents.len() as f64;
    assert!((0.22..0.28).contains(&above_two), "{above_two}");
    assert!(exponents.iter().any(|e| *e < 0.26));
    assert!(exponents.iter().any(|e| *e > 3.9));
}

#[test]
fn a_material_is_always_drawn_the_same_and_another_otherwise() {
    let first = Look::of(&material(1)).picture();
    assert_eq!(Look::of(&material(1)).picture(), first);
    assert_ne!(Look::of(&material(2)).picture(), first);
    // The id is the whole of the seed: the same digits in another namespace are another material.
    let elsewhere: NamespacedId = format!("other_pack:m{:032x}", 1).parse().unwrap();
    assert_ne!(Look::of(&elsewhere).picture(), first);
}

#[test]
fn a_picture_is_16_by_16_opaque_and_gives_no_light() {
    for n in 0..50 {
        let tile = Look::of(&material(n)).picture();
        assert_eq!(tile.size(), SIZE);
        assert!(tile.rgba().chunks(4).all(|pixel| pixel[3] == 255));
        // Emission is in the alpha of a specular picture: there is none (no generated material gives light until the owner says otherwise).
        assert_eq!(tile.specular(), None);
        assert_eq!(tile.normal(), None);
    }
}

#[test]
fn the_pictures_of_three_materials_are_pinned() {
    // A picture is worked out in whole numbers, so it is the same on every machine. A change here changes how every material looks.
    let hashes: Vec<String> = [0, 1, 0xdead_beef]
        .iter()
        .map(|n| {
            blake3::hash(Look::of(&material(*n)).picture().rgba())
                .to_hex()
                .as_str()[..16]
                .to_owned()
        })
        .collect();
    assert_eq!(
        hashes,
        ["ef2fa34f87bf649c", "fa403ab5d0e13653", "f84cb16a12e10b9c"]
    );
}

fn traits(family: u8, metal: bool, roughness: u8) -> VisibleTraits {
    VisibleTraits {
        color_family: ColorFamily::from_byte(family).expect("one of the 64"),
        metal,
        roughness,
    }
}

/// What a channel is in a family's half: as it is, or each value taken from one.
fn in_the_half(values: &[u32], high: bool) -> Vec<u32> {
    let sum: u64 = values.iter().map(|&value| u64::from(value)).sum();
    if (sum >= values.len() as u64 * u64::from(ONE / 2)) == high {
        values.to_vec()
    } else {
        values.iter().map(|&value| ONE - value).collect()
    }
}

/// The greatest and least byte of every pixel.
fn extremes(tile: &Tile) -> Vec<(u8, u8)> {
    tile.rgba()
        .chunks(4)
        .map(|pixel| {
            let [red, green, blue] = [pixel[0], pixel[1], pixel[2]];
            (red.max(green).max(blue), red.min(green).min(blue))
        })
        .collect()
}

#[test]
fn a_material_in_a_family_has_its_own_brightness_and_saturation_or_what_each_lacks_of_one() {
    for n in 0..200 {
        let look = Look::of(&material(n));
        for byte in [0, 0x15, 0x2a, 0x3f] {
            let family = ColorFamily::from_byte(byte).unwrap();
            let brightnesses = in_the_half(&look.channel_values(2), family.bright());
            let saturations = in_the_half(&look.channel_values(1), family.saturated());
            // The greatest byte of a pixel is its brightness and the least is that without its saturation, whatever its hue.
            let expected: Vec<(u8, u8)> = brightnesses
                .iter()
                .zip(&saturations)
                .map(|(&brightness, &saturation)| {
                    let red = colour(0, saturation, brightness);
                    (red[0], red[2])
                })
                .collect();
            let found = extremes(&look.picture_with(&traits(byte, false, 0)));
            assert_eq!(found, expected, "material {n}, family {byte}");
            let mean = found
                .iter()
                .map(|&(greatest, _)| f64::from(greatest))
                .sum::<f64>()
                / found.len() as f64;
            assert!(
                if family.bright() {
                    mean >= 127.0
                } else {
                    mean <= 128.0
                },
                "material {n}, family {byte}: {mean}"
            );
        }
    }
}

#[test]
fn the_hues_of_a_material_in_a_family_are_all_turned_alike() {
    let mut compared = 0;
    for n in 0..100 {
        let look = Look::of(&material(n));
        let tile = look.picture_with(&traits((n % 64) as u8, false, 0));
        // How far each clearly colored pixel's hue is from the channel's, round the circle.
        let turns: Vec<f64> = tile
            .rgba()
            .chunks(4)
            .zip(look.channel_values(0))
            .filter_map(|(pixel, was)| {
                let color = [0, 1, 2].map(|c| u32::from(pixel[c]) * ONE / 255);
                let chroma = color.iter().max().unwrap() - color.iter().min().unwrap();
                (chroma > ONE / 4).then(|| number(family::hue_of(color)) - number(was))
            })
            .collect();
        for turn in &turns {
            let apart = turn - turns[0];
            let apart = apart - libm::round(apart);
            assert!(apart.abs() < 0.01, "material {n}: {apart}");
        }
        compared += turns.len();
    }
    assert!(compared > 2000, "{compared}");
}

/// How far the hue of the color the engine gives a block from far off is from the middle of a family's sixteenth, and that color's chroma (0 to 1).
fn hue_off_and_chroma(family: ColorFamily, tile: &Tile) -> (f64, f64) {
    let [red, green, blue] = data_packs::average_color(&[(tile, 1)])
        .expect("opaque")
        .map(f64::from);
    let (greatest, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let chroma = greatest - least;
    if chroma == 0.0 {
        return (0.5, 0.0);
    }
    let sixths = if greatest == red {
        ((green - blue) / chroma).rem_euclid(6.0)
    } else if greatest == green {
        (blue - red) / chroma + 2.0
    } else {
        (red - green) / chroma + 4.0
    };
    let off = sixths / 6.0 - f64::from(family.hue()) / 16.0;
    ((off - libm::round(off)).abs(), chroma)
}

#[test]
fn the_hue_of_the_average_color_is_in_the_family_unless_the_average_is_all_but_gray() {
    let (mut all, mut outside) = (0, Vec::new());
    for byte in 0..64 {
        let family = ColorFamily::from_byte(byte).unwrap();
        for n in 0..64 {
            let look = Look::of(&material(u32::from(byte) * 100 + n));
            let (off, chroma) =
                hue_off_and_chroma(family, &look.picture_with(&traits(byte, false, 0)));
            all += 1;
            if off > 1.0 / 32.0 {
                outside.push((byte, n, off, chroma));
            }
        }
    }
    assert!(
        outside.len() * 100 <= all,
        "{} of {all}: {outside:?}",
        outside.len()
    );
    // Those that miss have so little color that their hue is hardly seen.
    assert!(
        outside.iter().all(|&(.., chroma)| chroma < 0.05),
        "{outside:?}"
    );
}

#[test]
fn the_traits_of_roughness_and_metal_are_in_the_specular_picture_all_over() {
    let look = Look::of(&material(5));
    let (plain, metal, rough) = (
        look.picture_with(&traits(36, false, 0)),
        look.picture_with(&traits(36, true, 0)),
        look.picture_with(&traits(36, false, 255)),
    );
    // Neither changes the colors.
    assert_eq!(plain.rgba(), metal.rgba());
    assert_eq!(plain.rgba(), rough.rgba());
    let every = |tile: &Tile, pixel: [u8; 4]| {
        let specular = tile.specular().expect("a specular picture");
        assert_eq!(specular.len(), (SIZE * SIZE * 4) as usize);
        assert!(
            specular.chunks(4).all(|found| found == pixel),
            "{:?}",
            &specular[..4]
        );
    };
    // Smoothness, reflectance (230 and up is a metal), nothing, and 255 which is no light of its own.
    every(&plain, [255, 10, 0, 255]);
    every(&metal, [255, 255, 0, 255]);
    every(&rough, [0, 10, 0, 255]);
    every(
        &look.picture_with(&traits(36, true, 100)),
        [155, 255, 0, 255],
    );
    assert!(plain.rgba().chunks(4).all(|pixel| pixel[3] == 255));
    assert_eq!(plain.normal(), None);
}

#[test]
fn the_pictures_of_three_materials_with_traits_are_pinned() {
    // Whole numbers all the way, so the same on every machine.
    let hashes: Vec<String> = [(0, 0x15), (1, 0x1a), (0xdead_beef, 0x33)]
        .iter()
        .map(|&(n, family)| {
            let tile = Look::of(&material(n)).picture_with(&traits(family, true, 40));
            blake3::hash(tile.rgba()).to_hex().as_str()[..16].to_owned()
        })
        .collect();
    assert_eq!(
        hashes,
        ["8bcfe514816fdfbc", "ac807b16379d048e", "5e1f3d5d03202a97"]
    );
}

#[test]
fn noise_is_nothing_at_the_corners_of_its_cells_and_repeats_with_them() {
    let gradients: Vec<u8> = (0..64).map(|n| (n * 5 + 3) as u8).collect();
    for cells in [LOW_CELLS, HIGH_CELLS] {
        for x in 0..cells {
            for y in 0..cells {
                assert_eq!(noise(x * ONE, y * ONE, cells, &gradients), 0);
            }
        }
        for step in 0..200 {
            let (x, y) = (step * 977, step * 3571);
            let here = noise(x, y, cells, &gradients);
            assert_eq!(noise(x + cells * ONE, y, cells, &gradients), here);
            assert_eq!(noise(x, y + cells * ONE, cells, &gradients), here);
        }
    }
}

#[test]
fn noise_has_no_seams_and_stays_within_its_bound() {
    // The gradients of a real material, which point every way.
    let look = Look::of(&material(11));
    let gradients = &look.gradients[0][(LOW_CELLS * LOW_CELLS) as usize..];
    let step = ONE / 64;
    let mut greatest = 0;
    for x in 0..HIGH_CELLS * 64 {
        for y in 0..HIGH_CELLS * 64 {
            let here = noise(x * step, y * step, HIGH_CELLS, gradients);
            // The slope of this noise is under 4, so a step of 1/64 of a cell changes it by under 1/16. (Past the last cell is the
            // first again, so the seam is among them.)
            for next in [
                noise((x + 1) * step, y * step, HIGH_CELLS, gradients),
                noise(x * step, (y + 1) * step, HIGH_CELLS, gradients),
            ] {
                assert!(
                    (next - here).abs() < i64::from(ONE / 16),
                    "a jump at {x}, {y}: {here} to {next}"
                );
            }
            greatest = greatest.max(here.abs());
        }
    }
    // Gradients of length one: no further from nothing than half the diagonal of a cell.
    assert!(greatest <= i64::from(ONE) * 7072 / 10000, "{greatest}");
    assert!(
        greatest > i64::from(ONE) / 4,
        "the noise does something: {greatest}"
    );
}

#[test]
fn with_no_intensity_a_channel_is_the_middle_of_its_range_raised_to_its_exponent() {
    for exponent in [ONE / 4, ONE / 2, ONE, ONE * 2, ONE * 4] {
        let channel = Channel {
            minimum: ONE / 5,
            maximum: ONE * 4 / 5,
            low_intensity: 0,
            high_intensity: 0,
            exponent,
        };
        let expected = libm::pow(0.5, number(exponent));
        for (low, high) in [(0, 0), (60_000, -60_000), (-65_536, -65_536)] {
            let found = number(channel.value(low, high, Raised::Value));
            assert!((found - expected).abs() < 2e-4, "{found} and {expected}");
        }
    }
}

#[test]
fn raising_the_value_works_on_what_the_noise_made_between_the_minimum_and_the_maximum() {
    // Not on the noise before it is put in its range: with the range a single value, the result is that value to the power.
    for (value, exponent) in [
        (ONE / 4, ONE / 2),
        (ONE / 2, ONE * 3),
        (ONE * 9 / 10, ONE * 4),
    ] {
        let channel = Channel {
            exponent,
            low_intensity: ONE,
            high_intensity: ONE,
            ..flat(value)
        };
        let expected = libm::pow(number(value), number(exponent));
        let found = number(channel.value(40_000, -20_000, Raised::Value));
        assert!((found - expected).abs() < 2e-4, "{found} and {expected}");
    }
}

#[test]
fn the_exponent_of_brightness_acts_on_the_noise_and_those_of_hue_and_saturation_on_the_result() {
    // The same numbers in all three, and no noise: half way from a fifth to four fifths, with an exponent of two.
    let channel = Channel {
        minimum: ONE / 5,
        maximum: ONE * 4 / 5,
        low_intensity: 0,
        high_intensity: 0,
        exponent: ONE * 2,
    };
    let mut look = Look::of(&material(7));
    look.parameters = Parameters {
        hue: channel,
        saturation: channel,
        brightness: channel,
    };
    // Hue and saturation: (0.2 + 0.6 * 0.5)^2. Brightness: 0.2 + 0.6 * 0.5^2.
    for (which, expected) in [(0, 0.25), (1, 0.25), (2, 0.35)] {
        for value in look.channel_values(which) {
            let found = number(value);
            assert!(
                (found - expected).abs() < 2e-4,
                "channel {which}: {found} and {expected}"
            );
        }
    }
}

#[test]
fn the_brightness_of_a_material_never_leaves_its_minimum_and_maximum() {
    for n in 0..200 {
        let look = Look::of(&material(n));
        let Channel {
            minimum, maximum, ..
        } = look.parameters.brightness;
        for value in look.channel_values(2) {
            assert!(
                (minimum..=maximum).contains(&value),
                "material {n}: {value} not in {minimum}..={maximum}"
            );
        }
    }
}

#[test]
fn each_frequency_moves_a_channel_by_its_own_intensity() {
    let base = Channel {
        minimum: 0,
        maximum: ONE,
        low_intensity: 0,
        high_intensity: 0,
        exponent: ONE,
    };
    let middle = base.value(20_000, 20_000, Raised::Value);
    assert_eq!(middle, ONE / 2);
    let low = Channel {
        low_intensity: ONE,
        ..base
    };
    assert!(
        low.value(20_000, 0, Raised::Value) > middle
            && low.value(-20_000, 0, Raised::Value) < middle
    );
    assert_eq!(
        low.value(0, 30_000, Raised::Value),
        middle,
        "the high noise is not heard"
    );
    let high = Channel {
        high_intensity: ONE,
        ..base
    };
    assert!(
        high.value(0, 20_000, Raised::Value) > middle
            && high.value(0, -20_000, Raised::Value) < middle
    );
    assert_eq!(
        high.value(30_000, 0, Raised::Value),
        middle,
        "the low noise is not heard"
    );
    // Half the intensity moves it half as far.
    let half = Channel {
        low_intensity: ONE / 2,
        ..base
    };
    let (moved, half_moved) = (
        low.value(20_000, 0, Raised::Value) - middle,
        half.value(20_000, 0, Raised::Value) - middle,
    );
    assert!(
        (moved / 2).abs_diff(half_moved) <= 4,
        "{half_moved} of {moved}"
    );
}

proptest! {
    #[test]
    fn a_channel_stays_between_its_minimum_and_its_maximum_raised_to_its_exponent(
        a in 0..=ONE, b in 0..=ONE, low in 0..=ONE, high in 0..=ONE, exponent in ONE / 4..=ONE * 4,
        low_noise in -(ONE as i64)..=ONE as i64, high_noise in -(ONE as i64)..=ONE as i64,
    ) {
        let channel = Channel {
            minimum: a.min(b),
            maximum: a.max(b),
            low_intensity: low,
            high_intensity: high,
            exponent,
        };
        let value = number(channel.value(low_noise, high_noise, Raised::Value));
        let least = libm::pow(number(a.min(b)), number(exponent));
        let most = libm::pow(number(a.max(b)), number(exponent));
        prop_assert!(value >= least - 2e-4 && value <= most + 2e-4, "{} not in {}..{}", value, least, most);
    }

    #[test]
    fn raising_the_share_keeps_a_channel_between_its_minimum_and_its_maximum(
        a in 0..=ONE, b in 0..=ONE, low in 0..=ONE, high in 0..=ONE, exponent in ONE / 4..=ONE * 4,
        low_noise in -(ONE as i64)..=ONE as i64, high_noise in -(ONE as i64)..=ONE as i64,
    ) {
        let channel = Channel {
            minimum: a.min(b),
            maximum: a.max(b),
            low_intensity: low,
            high_intensity: high,
            exponent,
        };
        let value = channel.value(low_noise, high_noise, Raised::Share);
        prop_assert!((a.min(b)..=a.max(b)).contains(&value), "{} not in {}..={}", value, a.min(b), a.max(b));
        // The share of the way that the noise gives, from the sum of the two noises, is what is raised.
        let sum = number(low) * low_noise as f64 / f64::from(ONE) + number(high) * high_noise as f64 / f64::from(ONE);
        let share = libm::pow((0.5 + sum).clamp(0.0, 1.0), number(exponent));
        let expected = number(a.min(b)) + (number(a.max(b)) - number(a.min(b))) * share;
        prop_assert!((number(value) - expected).abs() < 5e-4, "{} and {}", number(value), expected);
    }

    #[test]
    fn a_power_in_whole_numbers_is_the_power(base in 0..=ONE, exponent in ONE / 4..=ONE * 4) {
        let expected = libm::pow(number(base), number(exponent));
        let found = number(power(base, exponent));
        prop_assert!((found - expected).abs() < 2e-4, "{} and {}", found, expected);
    }
}

#[test]
fn the_powers_of_nothing_and_of_one_are_themselves() {
    for exponent in [ONE / 4, ONE, ONE * 4] {
        assert_eq!(power(0, exponent), 0);
        assert_eq!(power(ONE, exponent), ONE);
    }
}

#[test]
fn hue_saturation_and_brightness_become_the_colours_they_name() {
    let sixth = |n: u32| (ONE * n).div_ceil(6);
    for (hue, expected) in [
        (0, [255, 0, 0]),
        (sixth(1), [255, 255, 0]),
        (sixth(2), [0, 255, 0]),
        (sixth(3), [0, 255, 255]),
        (sixth(4), [0, 0, 255]),
        (sixth(5), [255, 0, 255]),
        (ONE, [255, 0, 0]),
    ] {
        assert_eq!(colour(hue, ONE, ONE), expected, "hue {}", number(hue));
    }
    assert_eq!(
        colour(ONE / 3, 0, ONE),
        [255, 255, 255],
        "no saturation is white"
    );
    assert_eq!(colour(ONE / 3, ONE, 0), [0, 0, 0], "no brightness is black");
    assert_eq!(colour(0, 0, ONE / 2), [128, 128, 128]);
    assert_eq!(colour(0, ONE / 2, ONE), [255, 128, 128]);
}

#[test]
fn each_of_the_three_channels_is_the_one_it_says() {
    let look = |hue, saturation, brightness| {
        let mut look = Look::of(&material(7));
        look.parameters = Parameters {
            hue: flat(hue),
            saturation: flat(saturation),
            brightness: flat(brightness),
        };
        look.picture().rgba()[..3].to_vec()
    };
    assert_eq!(look(0, ONE, ONE), [255, 0, 0]);
    assert_eq!(look(0, 0, ONE), [255, 255, 255]);
    assert_eq!(look(0, ONE, 0), [0, 0, 0]);
}

#[test]
fn the_three_channels_have_noise_of_their_own() {
    // The same numbers in all three channels, so that only the noise can tell them apart.
    let mut look = Look::of(&material(3));
    let channel = Channel {
        minimum: 0,
        maximum: ONE,
        low_intensity: ONE,
        high_intensity: ONE,
        exponent: ONE,
    };
    look.parameters = Parameters {
        hue: channel,
        saturation: channel,
        brightness: channel,
    };
    let fields: [Vec<u32>; 3] = std::array::from_fn(|which| look.channel_values(which));
    assert_ne!(fields[0], fields[1]);
    assert_ne!(fields[1], fields[2]);
    assert_ne!(fields[0], fields[2]);
}
