//! Color families: the table of linear light and the hue of a color against the formulas, which half a channel is put in, and where a hue is aimed.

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
    }
}

#[test]
fn a_linear_light_is_given_the_screens_color_it_is_of() {
    for byte in 0..=255_u32 {
        let found = screen_of(LINEAR_OF_BYTE[byte as usize]);
        let expected = (byte * ONE + 127) / 255;
        assert!(
            found.abs_diff(expected) <= 2,
            "byte {byte}: {found} and not {expected}"
        );
    }
    assert_eq!((screen_of(0), screen_of(FULL)), (0, ONE));
    // Between two bytes, between their colors.
    let halfway = screen_of((LINEAR_OF_BYTE[100] + LINEAR_OF_BYTE[101]) / 2);
    assert!((100 * ONE / 255..101 * ONE / 255 + 1).contains(&halfway));
}

#[test]
fn the_plain_colors_have_their_hues() {
    let (half, third) = (ONE / 2, ONE / 3);
    for (color, hue) in [
        ([ONE, 0, 0], 0),
        ([ONE, ONE, 0], ONE / 6),
        ([0, ONE, 0], third),
        ([0, ONE, ONE], half),
        ([0, 0, ONE], 2 * third),
        ([ONE, 0, ONE], 5 * ONE / 6),
        ([ONE, half, half], 0),
        // A gray has no hue and is given 0.
        ([half, half, half], 0),
        ([0, 0, 0], 0),
    ] {
        assert!(
            hue_of(color).abs_diff(hue) <= 2,
            "{color:?}: {}",
            hue_of(color)
        );
    }
}

proptest! {
    #[test]
    fn a_channel_is_left_or_taken_from_one_so_that_its_mean_is_in_the_half_wanted(
        values in prop::collection::vec(0..=ONE, 1..300),
        high in any::<bool>(),
    ) {
        let sum = |values: &[u32]| values.iter().map(|&value| u64::from(value)).sum::<u64>();
        let half = values.len() as u64 * u64::from(ONE / 2);
        let found = to_the_half(values.clone(), high);
        let left = found == values;
        let inverted = found.iter().zip(&values).all(|(&is, &was)| is == ONE - was);
        prop_assert!(left || inverted);
        // Left as it was exactly when its mean was there already (the middle counts as the upper half).
        prop_assert_eq!(left, (sum(&values) >= half) == high || values.iter().all(|&value| value == ONE / 2));
        if high {
            prop_assert!(sum(&found) >= half);
        } else {
            prop_assert!(sum(&found) <= half);
        }
    }

    #[test]
    fn a_hue_is_aimed_inside_its_sixteenth_and_off_its_edges(hue in 0..16_u8, place in 0..=ONE) {
        // From the middle of the sixteenth, the shorter way round.
        let from_middle = number(hue_aim(hue, place)) - f64::from(hue) / 16.0;
        let from_middle = from_middle - libm::round(from_middle);
        prop_assert!(from_middle.abs() <= 0.0275, "{from_middle}");
    }
}

#[test]
fn a_hue_aim_reaches_the_ends_of_its_sixteenth() {
    // The hue of the first sixteenth is on both sides of red.
    assert!(number(hue_aim(0, 0)) > 0.97 && number(hue_aim(0, ONE)) < 0.03);
    assert!(number(hue_aim(8, 0)) < 0.475 && number(hue_aim(8, ONE)) > 0.525);
}
