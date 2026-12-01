//! Color families: the conversions in whole numbers against the formulas, where an aim lies, and moving values so that their mean is where it is wanted.

use proptest::prelude::*;

use super::*;

fn number(value: u32) -> f64 {
    f64::from(value) / f64::from(ONE)
}

#[test]
fn the_table_of_linear_light_is_that_of_the_screens_colors() {
    for (byte, &entry) in LINEAR_OF_BYTE.iter().enumerate() {
        let value = byte as f64 / 255.0;
        let linear = if value <= 0.040_45 {
            value / 12.92
        } else {
            libm::pow((value + 0.055) / 1.055, 2.4)
        };
        let expected = libm::round(linear * f64::from(FULL)) as u32;
        assert_eq!(entry, expected, "byte {byte}");
        assert_eq!(nearest_byte(i64::from(entry)), byte as u8);
    }
    // Past the ends, and halfway between two.
    assert_eq!(nearest_byte(-5), 0);
    assert_eq!(nearest_byte(i64::from(FULL) + 5), 255);
    let (low, high) = (LINEAR_OF_BYTE[200], LINEAR_OF_BYTE[201]);
    let third = (high - low) / 3;
    assert_eq!(nearest_byte(i64::from(low + third)), 200);
    assert_eq!(nearest_byte(i64::from(high - third)), 201);
}

#[test]
fn linear_light_and_back_is_the_color_there_was() {
    for value in (0..=ONE).step_by(97).chain([ONE]) {
        let back = screen_of(linear_of(value));
        assert!(back.abs_diff(value) <= 2, "{value} came back as {back}");
    }
    assert_eq!((linear_of(0), linear_of(ONE)), (0, FULL));
    assert_eq!((screen_of(0), screen_of(FULL)), (0, ONE));
}

#[test]
fn the_plain_colors_have_their_hues_saturations_and_lightnesses() {
    let (half, third) = (ONE / 2, ONE / 3);
    for (color, hue, saturation, lightness) in [
        ([ONE, 0, 0], 0, ONE, half),
        ([ONE, ONE, 0], ONE / 6, ONE, half),
        ([0, ONE, 0], third, ONE, half),
        ([0, 0, ONE], 2 * third, ONE, half),
        ([half, half, half], 0, 0, half),
        ([0, 0, 0], 0, 0, 0),
        ([ONE, ONE, ONE], 0, 0, ONE),
        ([ONE, half, half], 0, ONE, ONE * 3 / 4),
        ([half, 0, 0], 0, ONE, ONE / 4),
    ] {
        let found = hsl_of(color);
        assert!(found.hue.abs_diff(hue) <= 2, "{color:?}: {found:?}");
        assert!(
            found.saturation.abs_diff(saturation) <= 2,
            "{color:?}: {found:?}"
        );
        assert!(
            found.lightness.abs_diff(lightness) <= 2,
            "{color:?}: {found:?}"
        );
    }
}

proptest! {
    #[test]
    fn a_color_has_the_hue_saturation_and_lightness_it_was_made_of(
        hue in 0..ONE,
        saturation in ONE / 8..=ONE,
        lightness in ONE / 8..=ONE * 7 / 8,
    ) {
        let found = hsl_of(color_of(Hsl { hue, saturation, lightness }));
        let round_the_circle = found.hue.abs_diff(hue).min(ONE - found.hue.abs_diff(hue));
        prop_assert!(number(round_the_circle) < 0.002, "{found:?}");
        prop_assert!(number(found.saturation.abs_diff(saturation)) < 0.002, "{found:?}");
        prop_assert!(number(found.lightness.abs_diff(lightness)) < 0.002, "{found:?}");
    }

    #[test]
    fn an_aim_is_inside_its_family_and_off_its_edges(
        byte in any::<u8>(),
        place in prop::array::uniform3(0..=ONE),
    ) {
        let family = ColorFamily(byte);
        let aim = aim_in(family, place);
        let quarter = |value: u32, which: u8| {
            let past = number(value) - f64::from(which) * 0.25;
            (0.015..=0.235).contains(&past)
        };
        prop_assert!(quarter(aim.saturation, family.saturation()), "{aim:?}");
        // A lightness level is a fifth, the first from a tenth: none is nearly black or white.
        let past = number(aim.lightness) - 0.1 - f64::from(family.lightness()) * 0.2;
        prop_assert!((0.012..=0.188).contains(&past), "{aim:?}");
        // From the middle of the family's sixteenth, the shorter way round.
        let from_middle = number(aim.hue) - f64::from(family.hue()) / 16.0;
        let from_middle = from_middle - libm::round(from_middle);
        prop_assert!(from_middle.abs() <= 0.0275, "{from_middle} of {aim:?}");
    }

    #[test]
    fn values_moved_to_a_mean_keep_their_order_and_their_range(
        mut values in prop::collection::vec(0..=ONE, 1..300),
        aim in 0..=ONE,
    ) {
        values.sort_unstable();
        let mean = mean_of(values.iter().copied());
        let moved: Vec<u32> = values.iter().map(|&value| drawn_to(value, mean, aim, ONE)).collect();
        prop_assert!(moved.windows(2).all(|pair| pair[0] <= pair[1]));
        prop_assert!(moved.iter().all(|&value| value <= ONE));
        // (Whole numbers leave out under one part each, and the mean they started from is rounded.)
        let reached = mean_of(moved.iter().copied());
        prop_assert!(reached.abs_diff(aim) <= 3, "{reached} and not {aim}");
    }
}

#[test]
fn the_darkest_and_lightest_aims_stop_short_of_black_and_white() {
    let darkest = aim_in(ColorFamily::new(0, 0, 0), [0; 3]);
    let lightest = aim_in(ColorFamily::new(3, 0, 0), [ONE; 3]);
    assert!(
        (0.11..0.115).contains(&number(darkest.lightness)),
        "{darkest:?}"
    );
    assert!(
        (0.885..0.89).contains(&number(lightest.lightness)),
        "{lightest:?}"
    );
}

#[test]
fn an_aim_reaches_the_ends_of_its_family() {
    let family = ColorFamily::new(1, 2, 0);
    let (low, high) = (aim_in(family, [0; 3]), aim_in(family, [ONE; 3]));
    assert!(number(low.saturation) < 0.52 && number(high.saturation) > 0.73);
    assert!(number(low.lightness) < 0.32 && number(high.lightness) > 0.48);
    // The hue of the first sixteenth is on both sides of red.
    assert!(number(low.hue) > 0.97 && number(high.hue) < 0.03);
}
