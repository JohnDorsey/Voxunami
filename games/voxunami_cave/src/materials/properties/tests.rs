//! The hidden properties: how a material's density is drawn, and what the draw gives.

use proptest::prelude::*;
use secret_derivation::WorldSecret;

use super::*;

/// One in the shares and logarithms of the formula: 2^32.
const ONE: f64 = 4_294_967_296.0;

fn material(number: u32) -> NamespacedId {
    named(&format!("voxunami_cave:m{number:032x}"))
}

fn drawn(secret: u8, number: u32) -> MaterialProperties {
    let keys = WorldSecret::from_bytes([secret; 32]).material_keys();
    MaterialProperties::drawn(&keys.material_draws(&material(number)))
}

/// The same distribution worked out in floating point, which the whole numbers must agree with: a triangle over the logarithm of the density, from the lowest to the
/// highest, with its peak at that of water, and `share` of it below the density returned.
fn reference(share: u32) -> f64 {
    let [low, peak, high] = [LOWEST_DENSITY, PEAK_DENSITY, HIGHEST_DENSITY]
        .map(|density| libm::log2(f64::from(density)));
    let share = f64::from(share) / ONE;
    let logarithm = if share < (peak - low) / (high - low) {
        low + (share * (high - low) * (peak - low)).sqrt()
    } else {
        high - ((1.0 - share) * (high - low) * (high - peak)).sqrt()
    };
    libm::exp2(logarithm)
}

#[test]
fn the_density_goes_from_half_of_an_aerogel_to_twice_tungsten_with_its_peak_at_water() {
    assert_eq!(
        (LOWEST_DENSITY, PEAK_DENSITY, HIGHEST_DENSITY),
        (20, 1_000, 38_600)
    );
    for (logarithm, density) in [
        (LOWEST_LOGARITHM, LOWEST_DENSITY),
        (PEAK_LOGARITHM, PEAK_DENSITY),
        (HIGHEST_LOGARITHM, HIGHEST_DENSITY),
    ] {
        let exact = libm::log2(f64::from(density)) * ONE;
        assert!(
            (logarithm as f64 - exact).abs() <= 0.5,
            "{density}: {logarithm} against {exact}"
        );
    }
    assert_eq!(density_at(0), LOWEST_DENSITY);
    // The very top share is a hair under the highest: the triangle ends with a point.
    assert!((38_590..=38_600).contains(&density_at(u32::MAX)));
    // The share below the peak is the part of the range (in logarithms) that is below it.
    let below = (libm::log2(1_000.0 / 20.0) / libm::log2(38_600.0 / 20.0) * ONE) as u32;
    assert!(
        (999..=1_001).contains(&density_at(below)),
        "{}",
        density_at(below)
    );
}

proptest! {
    #[test]
    fn the_whole_numbers_agree_with_the_same_triangle_in_floating_point(share: u32) {
        let (got, exact) = (f64::from(density_at(share)), reference(share));
        prop_assert!(
            (got - exact).abs() <= 0.5 + exact * 1e-6,
            "{share}: {got} against {exact}"
        );
    }

    #[test]
    fn a_greater_share_is_never_a_lighter_material(first: u32, second: u32) {
        let (low, high) = (first.min(second), first.max(second));
        prop_assert!(density_at(low) <= density_at(high));
        prop_assert!((LOWEST_DENSITY..=HIGHEST_DENSITY).contains(&density_at(low)));
    }
}

#[test]
fn the_densities_of_many_materials_lie_as_the_triangle_has_them() {
    let all: Vec<u32> = (0..20_000).map(|number| drawn(3, number).density).collect();
    // Shares worked out from the triangle's own formula, each allowed three standard errors and a little (0.4 in 100 of 20,000 at most).
    let share_under = |limit: u32| {
        100.0 * all.iter().filter(|&&density| density < limit).count() as f64 / 20_000.0
    };
    for (limit, expected) in [
        (100, 8.8),
        (500, 35.1),
        (1_000, 51.8),
        (5_000, 85.0),
        (11_340, 94.7),
    ] {
        let got = share_under(limit);
        assert!((got - expected).abs() < 1.2, "under {limit}: {got}");
    }
}

#[test]
fn a_materials_density_is_its_own_property_draw_of_the_secret() {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let draws = keys.material_draws(&material(5));
    let bytes = draws.property(&named("voxunami_cave:density"));
    let share = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    assert_eq!(drawn(3, 5).density, density_at(share));
    // Another world's secret gives the same id another.
    assert_ne!(
        (0..8)
            .map(|number| drawn(3, number).density)
            .collect::<Vec<_>>(),
        (0..8)
            .map(|number| drawn(4, number).density)
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_densities_of_these_materials_are_these() {
    // The formula and the bytes it reads are a file format from the first release: these numbers must not move.
    let pinned: Vec<u32> = [0, 1, 0xdead_beef]
        .into_iter()
        .map(|number| drawn(3, number).density)
        .collect();
    assert_eq!(pinned, [63, 1_549, 19_397]);
}

#[test]
fn the_density_is_kept_as_the_property_that_weighs_blocks() {
    let properties = MaterialProperties {
        density: 421,
        friction: 733,
    };
    assert_eq!(
        properties.for_the_server(),
        [
            (named(block_models::engine::DENSITY.id()), 421),
            (named(block_models::engine::FRICTION.id()), 733),
        ]
    );
}

// ---- friction ----

/// The friction of a material that is neither rough nor smooth (128 of 256) and no metal: the triangle alone.
fn plain_friction(share: u32) -> u16 {
    friction_at(share, 128, false)
}

/// The same triangle in floating point: over the logarithm of the friction, from the lowest to the highest, with its peak at 0.6.
fn friction_reference(share: u32) -> f64 {
    let [low, peak, high] = [LOWEST_FRICTION, PEAK_FRICTION, HIGHEST_FRICTION]
        .map(|friction| libm::log2(f64::from(friction)));
    let share = f64::from(share) / ONE;
    let logarithm = if share < (peak - low) / (high - low) {
        low + (share * (high - low) * (peak - low)).sqrt()
    } else {
        high - ((1.0 - share) * (high - low) * (high - peak)).sqrt()
    };
    libm::exp2(logarithm)
}

#[test]
fn the_friction_goes_from_005_to_15_with_its_peak_at_06() {
    assert_eq!(
        (LOWEST_FRICTION, PEAK_FRICTION, HIGHEST_FRICTION),
        (50, 600, 1_500)
    );
    for (logarithm, friction) in [
        (LOWEST_FRICTION_LOGARITHM, LOWEST_FRICTION),
        (PEAK_FRICTION_LOGARITHM, PEAK_FRICTION),
        (HIGHEST_FRICTION_LOGARITHM, HIGHEST_FRICTION),
    ] {
        let exact = libm::log2(f64::from(friction)) * ONE;
        assert!(
            (logarithm as f64 - exact).abs() <= 0.5,
            "{friction}: {logarithm} against {exact}"
        );
    }
    assert_eq!(plain_friction(0), LOWEST_FRICTION);
}

proptest! {
    #[test]
    fn the_whole_numbers_of_the_friction_agree_with_the_same_triangle_in_floating_point(share: u32) {
        let (got, exact) = (f64::from(plain_friction(share)), friction_reference(share));
        prop_assert!((got - exact).abs() <= 0.5 + exact * 1e-6, "{share}: {got} against {exact}");
    }

    #[test]
    fn a_rougher_material_never_grips_less_and_a_metal_stays_between_its_limits(share: u32, rough: u8, rougher: u8) {
        let (smooth, rough) = (rough.min(rougher), rough.max(rougher));
        prop_assert!(friction_at(share, smooth, false) <= friction_at(share, rough, false));
        prop_assert!(friction_at(share, smooth, true) <= friction_at(share, rough, true));
        for friction in [friction_at(share, rough, false), friction_at(share, rough, true)] {
            prop_assert!((LOWEST_FRICTION..=HIGHEST_FRICTION).contains(&friction));
        }
        prop_assert!((LOWEST_METAL_FRICTION..=HIGHEST_METAL_FRICTION).contains(&friction_at(share, rough, true)));
    }

    #[test]
    fn a_greater_share_never_grips_less(first: u32, second: u32, rough: u8, metal: bool) {
        let (low, high) = (first.min(second), first.max(second));
        prop_assert!(friction_at(low, rough, metal) <= friction_at(high, rough, metal));
    }
}

#[test]
fn the_roughest_grips_twice_what_the_smoothest_does_at_the_middle_of_the_range() {
    // Half an octave each way of the middle, so the ratio of the two ends is 2 (not at the limits of the range, where it is cut).
    let share = (libm::log2(600.0 / 50.0) / libm::log2(1_500.0 / 50.0) * ONE) as u32;
    let (smooth, middle, rough) = (
        friction_at(share, 0, false),
        friction_at(share, 128, false),
        friction_at(share, 255, false),
    );
    assert!((middle as i32 - 600).abs() <= 1, "{middle}");
    assert!(
        (f64::from(rough) / f64::from(smooth) - 2.0).abs() < 0.02,
        "{smooth} {rough}"
    );
}

#[test]
fn a_metal_grips_between_02_and_09_and_the_rest_between_005_and_15() {
    let all: Vec<_> = (0..4_000)
        .map(|number| {
            let keys = WorldSecret::from_bytes([3; 32]).material_keys();
            let draws = keys.material_draws(&material(number));
            (
                crate::materials::traits::VisibleTraits::drawn(&draws),
                MaterialProperties::drawn(&draws).friction,
            )
        })
        .collect();
    let metals: Vec<u16> = all
        .iter()
        .filter(|(traits, _)| traits.metal)
        .map(|(_, friction)| *friction)
        .collect();
    assert!(metals.len() > 800, "{} metals", metals.len());
    assert!(metals.iter().all(|friction| (200..=900).contains(friction)));
    let others: Vec<u16> = all
        .iter()
        .filter(|(traits, _)| !traits.metal)
        .map(|(_, friction)| *friction)
        .collect();
    assert!(
        others.iter().any(|&friction| friction < 200)
            && others.iter().any(|&friction| friction > 900)
    );
    assert!(
        others
            .iter()
            .all(|friction| (50..=1_500).contains(friction))
    );
}

#[test]
fn what_is_rough_grips_more_on_average() {
    let (mut smooth, mut rough) = ((0.0, 0), (0.0, 0));
    for number in 0..8_000 {
        let keys = WorldSecret::from_bytes([3; 32]).material_keys();
        let draws = keys.material_draws(&material(number));
        let traits = crate::materials::traits::VisibleTraits::drawn(&draws);
        if traits.metal {
            continue;
        }
        let friction = f64::from(MaterialProperties::drawn(&draws).friction);
        if traits.roughness < 64 {
            smooth = (smooth.0 + friction, smooth.1 + 1);
        } else if traits.roughness >= 192 {
            rough = (rough.0 + friction, rough.1 + 1);
        }
    }
    let (smooth, rough) = (smooth.0 / f64::from(smooth.1), rough.0 / f64::from(rough.1));
    assert!(rough > 1.25 * smooth, "{smooth} against {rough}");
}

#[test]
fn a_materials_friction_is_its_own_property_draw_of_the_secret() {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let draws = keys.material_draws(&material(5));
    let bytes = draws.property(&named("voxunami_cave:friction"));
    let share = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let traits = crate::materials::traits::VisibleTraits::drawn(&draws);
    assert_eq!(
        drawn(3, 5).friction,
        friction_at(share, traits.roughness, traits.metal)
    );
    // Not the density's share.
    let density_bytes = draws.property(&named("voxunami_cave:density"));
    assert_ne!(bytes, density_bytes);
}

#[test]
fn the_frictions_of_these_materials_are_these() {
    // The formula and the bytes it reads are a file format from the first release: these numbers must not move.
    let pinned: Vec<u16> = [0, 1, 0xdead_beef]
        .into_iter()
        .map(|number| drawn(3, number).friction)
        .collect();
    assert_eq!(pinned, [289, 389, 91]);
}
