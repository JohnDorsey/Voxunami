//! The visible traits: how they are drawn, what a color family's byte means and what a message holds.

use secret_derivation::WorldSecret;

use super::*;

fn material(number: u32) -> NamespacedId {
    named(&format!("voxunami_cave:m{number:032x}"))
}

fn drawn(number: u32) -> VisibleTraits {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    VisibleTraits::drawn(&keys.material_draws(&material(number)))
}

#[test]
fn a_color_family_is_6_bits_of_a_brightness_a_saturation_and_a_hue() {
    let family = ColorFamily::new(true, false, 11);
    assert_eq!(family.byte(), 0b10_1011);
    assert_eq!(
        (family.bright(), family.saturated(), family.hue()),
        (true, false, 11)
    );
    assert_eq!(ColorFamily::new(false, true, 0).byte(), 0b01_0000);
    for byte in 0..64 {
        let family = ColorFamily::from_byte(byte).expect("one of the 64");
        let again = ColorFamily::new(family.bright(), family.saturated(), family.hue());
        assert_eq!((again, again.byte()), (family, byte));
    }
    for byte in 64..=u8::MAX {
        assert_eq!(ColorFamily::from_byte(byte), None, "{byte}");
    }
}

#[test]
fn the_traits_of_a_material_are_the_secrets_and_its_own() {
    let all: Vec<VisibleTraits> = (0..4000).map(drawn).collect();
    assert_eq!(drawn(17), all[17], "the same every time");
    // Every family is drawn, about as often as the others (4000 over 64 is 62.5 each).
    let mut families = [0; 64];
    for traits in &all {
        families[usize::from(traits.color_family.byte())] += 1;
    }
    assert!(
        families.iter().all(|count| (35..95).contains(count)),
        "{families:?}"
    );
    // A metal 1 in 4, and roughness all over its range.
    let metals = all.iter().filter(|traits| traits.metal).count();
    assert!((900..1100).contains(&metals), "{metals} of 4000");
    let rough = all.iter().filter(|traits| traits.roughness >= 128).count();
    assert!((1850..2150).contains(&rough), "{rough} of 4000");
    // No trait follows another: metals are no rougher and no other color than the rest.
    let rough_metals = all
        .iter()
        .filter(|traits| traits.metal && traits.roughness >= 128)
        .count();
    assert!((metals * 2 / 5..metals * 3 / 5).contains(&rough_metals));
    // Another world's secret gives the same ids other traits.
    let other = WorldSecret::from_bytes([4; 32]).material_keys();
    let same = (0..200)
        .filter(|&n| VisibleTraits::drawn(&other.material_draws(&material(n))) == all[n as usize])
        .count();
    assert_eq!(same, 0);
}

#[test]
fn a_message_holds_the_three_traits_in_order_of_their_names_and_gives_them_back() {
    for number in 0..200 {
        let traits = drawn(number);
        let message = traits.to_message();
        let names: Vec<&str> = message.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, [COLOR_FAMILY, METAL, ROUGHNESS]);
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(VisibleTraits::from_message(&message), Some(traits));
    }
}

#[test]
fn a_message_that_lacks_a_trait_or_gives_one_a_value_it_cannot_have_says_nothing() {
    let message = drawn(1).to_message();
    for missing in 0..3 {
        let mut short = message.clone();
        short.remove(missing);
        assert_eq!(VisibleTraits::from_message(&short), None);
    }
    for (index, value) in [
        (0, -1),
        (0, 64),
        (0, 256),
        (1, 2),
        (1, -1),
        (2, 256),
        (2, -1),
    ] {
        let mut wrong = message.clone();
        wrong[index].1 = value;
        assert_eq!(VisibleTraits::from_message(&wrong), None, "{index} {value}");
    }
    // A trait of a name this generator does not know changes nothing.
    let mut more = message.clone();
    more.push((named("other_pack:shine"), 7));
    assert_eq!(VisibleTraits::from_message(&more), Some(drawn(1)));
}
