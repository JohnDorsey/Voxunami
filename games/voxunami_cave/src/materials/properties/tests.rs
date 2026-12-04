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
    let properties = MaterialProperties { density: 421 };
    assert_eq!(
        properties.for_the_server(),
        [(named(block_models::engine::DENSITY.id()), 421)]
    );
}
