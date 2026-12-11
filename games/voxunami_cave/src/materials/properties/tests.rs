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
        restitution: 58,
        strength: 3_210,
        squish: Squishiness::default(),
    };
    assert_eq!(
        properties.for_the_server(),
        [
            (named(block_models::engine::DENSITY.id()), 421),
            (named(block_models::engine::FRICTION.id()), 733),
            (named(block_models::engine::RESTITUTION.id()), 58),
            (named(block_models::engine::STRENGTH.id()), 3_210),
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

// ---- restitution (the rebound) ----

/// The restitution of a material that is neither smooth nor a metal's (roughness 255, no metal): the table alone.
fn plain_restitution(share: u32) -> u16 {
    restitution_at(share, 255, false)
}

/// The share of materials (as a fraction) whose restitution is above `limit` thousandths, of the first `count` materials of a secret.
fn fraction_above(limit: u16, count: u32) -> f64 {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let above = (0..count)
        .filter(|&number| {
            MaterialProperties::drawn(&keys.material_draws(&material(number))).restitution > limit
        })
        .count();
    above as f64 / f64::from(count)
}

/// The table worked out in floating point, which the whole numbers must agree with.
fn restitution_reference(share: u32) -> f64 {
    let at = f64::from(share) / (ONE - 1.0) * 10_000.0;
    for pair in RESTITUTION_QUANTILES.windows(2) {
        let ((low_at, low), (high_at, high)) = (pair[0], pair[1]);
        if at <= f64::from(high_at) {
            return f64::from(low)
                + (f64::from(high) - f64::from(low)) * (at - f64::from(low_at))
                    / f64::from(high_at - low_at);
        }
    }
    unreachable!("the table ends at 10,000")
}

#[test]
fn the_rebound_goes_from_nothing_to_99_in_100_and_is_dead_for_most() {
    assert_eq!(HIGHEST_RESTITUTION, 990);
    assert_eq!(plain_restitution(0), 0);
    assert_eq!(plain_restitution(u32::MAX), 990);
    // The owner's wish (2026-12-06): above 10 in 100 is rare, and 99 in 100 is possible but extremely rare.
    let above_a_tenth = fraction_above(100, 40_000);
    assert!(
        (0.02..0.06).contains(&above_a_tenth),
        "{above_a_tenth} of materials rebound by more than 0.1"
    );
    let above_half = fraction_above(500, 40_000);
    assert!(
        (0.0005..0.006).contains(&above_half),
        "{above_half} of materials rebound by more than 0.5"
    );
    assert!(
        fraction_above(900, 40_000) < 0.0008,
        "more than 0.9 is extremely rare"
    );
    // Most are as good as dead: the table alone has half under 0.02, and the tie (metals, smooth surfaces) leaves about 43 in 100 there.
    let above_a_fiftieth = fraction_above(20, 40_000);
    assert!(
        (0.5..0.65).contains(&above_a_fiftieth),
        "{above_a_fiftieth} of materials rebound by more than 0.02"
    );
}

#[test]
fn the_top_of_the_range_reaches_99_in_100_and_a_few_in_a_thousand_reach_over_65() {
    // The materials are possible: the shares that give them exist (the top 5 in 10,000 of the shares reach 650 and over).
    assert!(plain_restitution(((ONE - 1.0) * 0.99951) as u32) >= 650);
    assert!(plain_restitution(((ONE - 1.0) * 0.9999) as u32) >= 900);
    assert!(plain_restitution(u32::MAX - 100) >= 989);
}

proptest! {
    #[test]
    fn the_whole_numbers_of_the_rebound_agree_with_the_table_in_floating_point(share: u32) {
        let (got, exact) = (f64::from(plain_restitution(share)), restitution_reference(share));
        prop_assert!((got - exact).abs() <= 0.5 + 1e-6, "{share}: {got} against {exact}");
    }

    #[test]
    fn a_greater_share_never_rebounds_less(first: u32, second: u32, rough: u8, metal: bool) {
        let (low, high) = (first.min(second), first.max(second));
        prop_assert!(restitution_at(low, rough, metal) <= restitution_at(high, rough, metal));
        prop_assert!(restitution_at(high, rough, metal) <= HIGHEST_RESTITUTION);
    }

    #[test]
    fn a_smoother_material_and_a_metal_never_rebound_less(share: u32, rough: u8, rougher: u8) {
        let (smooth, rough) = (rough.min(rougher), rough.max(rougher));
        prop_assert!(restitution_at(share, smooth, false) >= restitution_at(share, rough, false));
        prop_assert!(restitution_at(share, smooth, true) >= restitution_at(share, rough, true));
        prop_assert!(restitution_at(share, rough, true) >= restitution_at(share, rough, false));
    }
}

#[test]
fn what_is_smooth_or_a_metal_rebounds_more_on_average() {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let (mut metals, mut rough, mut smooth) = ((0.0, 0), (0.0, 0), (0.0, 0));
    for number in 0..30_000 {
        let draws = keys.material_draws(&material(number));
        let traits = crate::materials::traits::VisibleTraits::drawn(&draws);
        let restitution = f64::from(MaterialProperties::drawn(&draws).restitution);
        let group = if traits.metal {
            &mut metals
        } else if traits.roughness < 64 {
            &mut smooth
        } else if traits.roughness >= 192 {
            &mut rough
        } else {
            continue;
        };
        *group = (group.0 + restitution, group.1 + 1);
    }
    let mean = |(sum, count): (f64, u32)| sum / f64::from(count);
    let (metals, smooth, rough) = (mean(metals), mean(smooth), mean(rough));
    assert!(
        metals > 1.2 * rough,
        "metals {metals} against rough {rough}"
    );
    // (A smooth surface's share is moved by an eighth of the way to the top at the most, so its mean gains by about 7 in 100, which is the least that is meant.)
    assert!(
        smooth > 1.04 * rough,
        "smooth {smooth} against rough {rough}"
    );
}

#[test]
fn a_materials_rebound_is_its_own_property_draw_of_the_secret() {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let draws = keys.material_draws(&material(5));
    let bytes = draws.property(&named("voxunami_cave:restitution"));
    let share = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let traits = crate::materials::traits::VisibleTraits::drawn(&draws);
    assert_eq!(
        drawn(3, 5).restitution,
        restitution_at(share, traits.roughness, traits.metal)
    );
    // Not the friction's or the density's share.
    for other in ["voxunami_cave:friction", "voxunami_cave:density"] {
        assert_ne!(bytes, draws.property(&named(other)));
    }
}

#[test]
fn the_rebounds_of_these_materials_are_these() {
    // The table and the bytes it reads are a file format from the first release: these numbers must not move.
    let pinned: Vec<u16> = [0, 1, 0xdead_beef]
        .into_iter()
        .map(|number| drawn(3, number).restitution)
        .collect();
    assert_eq!(pinned, [28, 78, 45]);
}

// ---- strength ----

/// The same triangle in floating point: over the logarithm of the strength, with its peak at 1,500, moved by the density and the metal.
fn strength_reference(share: u32, density: u32, metal: bool) -> f64 {
    let [low, peak, high] = [
        LOWEST_DRAWN_STRENGTH,
        PEAK_DRAWN_STRENGTH,
        HIGHEST_DRAWN_STRENGTH,
    ]
    .map(|strength| libm::log2(f64::from(strength)));
    let share = f64::from(share) / ONE;
    let logarithm = if share < (peak - low) / (high - low) {
        low + (share * (high - low) * (peak - low)).sqrt()
    } else {
        high - ((1.0 - share) * (high - low) * (high - peak)).sqrt()
    };
    let tie = (libm::log2(f64::from(density) / 1000.0) / 2.0).clamp(-1.0, 1.0)
        + if metal { 1.0 } else { 0.0 };
    libm::pow(2.0, logarithm + tie)
}

#[test]
fn the_strength_follows_its_triangle_and_its_ties_to_the_density_and_the_metal() {
    for share in [0, 1, 1 << 28, 1 << 30, 1 << 31, 3 << 30, u32::MAX] {
        for density_share in [0, 1 << 30, 1 << 31, u32::MAX] {
            for metal in [false, true] {
                let made = f64::from(strength_at(share, density_share, metal));
                let reference = strength_reference(share, density_at(density_share), metal);
                // (The density is rounded to a whole number before the reference takes its logarithm.)
                assert!(
                    (made / reference - 1.0).abs() < 0.02,
                    "{share} {density_share} {metal}: {made} for {reference}"
                );
            }
        }
    }
}

#[test]
fn a_denser_material_and_a_metal_are_stronger_and_all_are_within_the_range() {
    let middle = 1 << 31;
    assert!(strength_at(middle, u32::MAX, false) > strength_at(middle, 0, false));
    assert!(strength_at(middle, middle, true) > strength_at(middle, middle, false));
    for share in [0, 1, middle, u32::MAX] {
        for density_share in [0, u32::MAX] {
            for metal in [false, true] {
                let strength = strength_at(share, density_share, metal);
                assert!((LOWEST_STRENGTH..=HIGHEST_STRENGTH).contains(&strength));
            }
        }
    }
}

#[test]
fn the_strengths_of_these_materials_are_these() {
    // The formula and the bytes it reads are a file format from the first release: these numbers must not move.
    let pinned: Vec<u32> = [0, 1, 0xdead_beef]
        .into_iter()
        .map(|number| drawn(3, number).strength)
        .collect();
    assert_eq!(pinned, [1_027, 2_210, 19_924]);
}

// ---- squishiness ----

/// How many of `count` materials of a secret are squishy.
fn squishy_of(secret: u8, count: u32) -> Vec<MaterialProperties> {
    (0..count)
        .map(|number| drawn(secret, number))
        .filter(|properties| properties.squish.depth > 0)
        .collect()
}

#[test]
fn one_material_in_fifteen_that_is_no_metal_is_squishy_and_one_metal_in_eighty() {
    let count = 100_000;
    let keys = WorldSecret::from_bytes([4; 32]).material_keys();
    // (how many there are, how many of them are squishy) of the metals and of the rest.
    let (mut metals, mut others) = ((0_u32, 0_u32), (0_u32, 0_u32));
    for number in 0..count {
        let draws = keys.material_draws(&material(number));
        let squishy = MaterialProperties::drawn(&draws).squish.depth > 0;
        let group = if crate::materials::traits::VisibleTraits::drawn(&draws).metal {
            &mut metals
        } else {
            &mut others
        };
        group.0 += 1;
        group.1 += u32::from(squishy);
    }
    let part = |(all, squishy): (u32, u32)| f64::from(squishy) / f64::from(all);
    // Four standard deviations of a count either way, or more.
    assert!(
        (0.0617..0.0717).contains(&part(others)),
        "{} of {} that are no metal are squishy: {:.4}",
        others.1,
        others.0,
        part(others)
    );
    assert!(
        (0.0095..0.0155).contains(&part(metals)),
        "{} of {} metals are squishy: {:.4}",
        metals.1,
        metals.0,
        part(metals)
    );
    // So that of all of them about 1 in 19 (0.0531), a quarter of them being metals.
    let all = part((metals.0 + others.0, metals.1 + others.1));
    assert!((0.049..0.057).contains(&all), "{all:.4} of all are squishy");
}

#[test]
fn a_metal_that_is_squishy_is_given_what_it_would_have_been_if_it_were_not_a_metal() {
    // The same draw decides both, at an eightieth of the range for a metal and a fifteenth for the rest: so no metal is squishy that would not be as a stone, and the numbers agree.
    let keys = WorldSecret::from_bytes([7; 32]).material_keys();
    let mut squishy_metals = 0;
    for number in 0..60_000 {
        let draws = keys.material_draws(&material(number));
        let draw = |name: &str| draws.property(&named(name));
        let as_metal = squishiness_at(&draw, true);
        if as_metal.depth > 0 {
            squishy_metals += 1;
            assert_eq!(as_metal, squishiness_at(&draw, false), "material {number}");
        }
    }
    // (60,000 draws of 1 in 80 are 750, more than 600 by a long way.)
    assert!(squishy_metals > 600, "{squishy_metals} squishy as metals");
}

#[test]
fn what_is_squishy_has_its_numbers_within_the_ranges_and_the_rest_has_none() {
    let all: Vec<MaterialProperties> = (0..4_000).map(|number| drawn(5, number)).collect();
    let squishy: Vec<_> = all.iter().filter(|p| p.squish.depth > 0).collect();
    assert!(squishy.len() > 100, "{} squishy", squishy.len());
    for properties in &squishy {
        let squish = properties.squish;
        assert!((LOWEST_SQUISH_DEPTH..=HIGHEST_SQUISH_DEPTH).contains(&squish.depth));
        assert!((LOWEST_SQUISH_SAG..=HIGHEST_SQUISH_SAG).contains(&squish.sag));
        assert!((LOWEST_SQUISH_DAMPING..=HIGHEST_SQUISH_DAMPING).contains(&squish.damping));
        assert!(squish.slow_return == 0 || squish.slow_return >= 2_000);
        assert!(squish.crumple == 0 || squish.crumple >= 1_500);
    }
    for properties in all.iter().filter(|p| p.squish.depth == 0) {
        assert_eq!(properties.squish, Squishiness::default());
    }
}

#[test]
fn a_squishy_material_has_the_kinds_of_squishiness_in_the_odds_they_are_given() {
    let squishy = squishy_of(6, 60_000);
    let count = squishy.len() as f64;
    assert!(count > 2_000.0, "{count} squishy");
    let part = |has: fn(&Squishiness) -> bool| {
        squishy.iter().filter(|p| has(&p.squish)).count() as f64 / count
    };
    let near = |found: f64, wanted: f64| (found - wanted).abs() < 0.03;
    assert!(near(part(|s| s.tilt_damping > 0), 0.5), "tilt damping");
    assert!(near(part(|s| s.slow_return > 0), 0.125), "slow return");
    assert!(near(part(|s| s.firming > 0), 0.25), "firming");
    assert!(near(part(|s| s.crumple > 0), 0.125), "crumple");
}

#[test]
fn a_materials_squishiness_is_its_own_property_draws_of_the_secret() {
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let draws = keys.material_draws(&material(5));
    let traits = crate::materials::traits::VisibleTraits::drawn(&draws);
    assert_eq!(
        drawn(3, 5).squish,
        squishiness_at(&|name| draws.property(&named(name)), traits.metal),
    );
    for name in [SQUISH, SQUISH_DEPTH, SQUISH_SAG, SQUISH_DAMPING] {
        for other in [
            "voxunami_cave:friction",
            "voxunami_cave:density",
            "voxunami_cave:restitution",
        ] {
            assert_ne!(draws.property(&named(name)), draws.property(&named(other)));
        }
    }
}

#[test]
fn a_material_that_is_not_squishy_is_given_the_server_as_it_was_before_there_were_any() {
    let plain = drawn(3, 0);
    assert_eq!(plain.squish.depth, 0);
    let names: Vec<String> = plain
        .for_the_server()
        .iter()
        .map(|(id, _)| id.to_string())
        .collect();
    assert_eq!(
        names,
        [
            "engine:density",
            "engine:friction",
            "engine:restitution",
            "engine:strength"
        ]
    );
}

#[test]
fn a_squishy_material_is_given_the_server_with_the_properties_that_say_how() {
    let squishy = squishy_of(3, 2_000);
    let properties = squishy.first().copied().expect("some are squishy");
    let given = properties.for_the_server();
    let value = |name: &str| {
        given
            .iter()
            .find(|(id, _)| id.to_string() == name)
            .map(|(_, value)| *value)
    };
    assert_eq!(
        value("engine:squish_depth"),
        Some(i64::from(properties.squish.depth))
    );
    assert_eq!(
        value("engine:squish_sag"),
        Some(i64::from(properties.squish.sag))
    );
    assert_eq!(
        value("engine:squish_damping"),
        Some(i64::from(properties.squish.damping))
    );
    // (What is 0 is left to the default.)
    assert_eq!(
        value("engine:squish_crumple").is_some(),
        properties.squish.crumple > 0
    );
}

#[test]
fn the_squishiness_of_these_metals_is_this() {
    // The first metals of a secret that give way: the draw and the eightieth it is read against are a file format from the first release.
    let keys = WorldSecret::from_bytes([3; 32]).material_keys();
    let found: Vec<(u32, Squishiness)> = (0..20_000)
        .filter_map(|number| {
            let draws = keys.material_draws(&material(number));
            let metal = crate::materials::traits::VisibleTraits::drawn(&draws).metal;
            let squish = MaterialProperties::drawn(&draws).squish;
            (metal && squish.depth > 0).then_some((number, squish))
        })
        .take(2)
        .collect();
    let squish = |depth, sag, damping, tilt_damping, firming| Squishiness {
        depth,
        sag,
        damping,
        tilt_damping,
        firming,
        ..Squishiness::default()
    };
    assert_eq!(
        found,
        [
            (432, squish(773, 212, 708, 484, 495)),
            (674, squish(415, 137, 551, 0, 0)),
        ]
    );
}

#[test]
fn the_squishiness_of_these_materials_is_this() {
    // The formula and the bytes it reads are a file format from the first release: these numbers must not move.
    let found: Vec<(u32, Squishiness)> = (0..3_000)
        .map(|number| (number, drawn(3, number).squish))
        .filter(|(_, squish)| squish.depth > 0)
        .take(3)
        .collect();
    let squish = |depth, sag, damping, tilt_damping, slow_return, firming, crumple| Squishiness {
        depth,
        sag,
        damping,
        tilt_damping,
        slow_return,
        firming,
        crumple,
    };
    assert_eq!(
        found,
        [
            (9, squish(363, 348, 1_107, 910, 9_920, 0, 0)),
            (26, squish(795, 23, 1_268, 0, 0, 0, 0)),
            (42, squish(525, 145, 366, 0, 0, 0, 2_130)),
        ]
    );
}
