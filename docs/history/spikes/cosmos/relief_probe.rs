// A throwaway probe from 2026-12-11 (docs/specs/cosmos-spec.md): how far above and below its radius the ground of a planet of each of the Cosmos sizes reaches, per voxel of hill height.
// Not compiled with the workspace. To run it, copy it to games/voxunami_cave/src/generators/relief_probe.rs, add "#[cfg(test)] mod relief_probe;" to generators/mod.rs and run:
//   cargo test --release -p voxunami_cave --lib relief_per_unit -- --ignored --nocapture

//! THROWAWAY probe (2026-12-11): how far above and below its radius the ground of a planet of these settings reaches, for hills of 1 voxel.
use super::planet::{PlanetGround, PlanetSettings};
use voxel_space::LevelOfDetail;

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[test]
#[ignore]
fn relief_per_unit_of_hill_height() {
    let bodies = [
        ("sun", 695_700_000.0),
        ("mercury", 2_439_700.0),
        ("venus", 6_051_800.0),
        ("earth", 6_371_000.0),
        ("moon", 1_737_400.0),
        ("mars", 3_389_500.0),
        ("jupiter", 69_911_000.0),
        ("saturn", 58_232_000.0),
        ("uranus", 25_362_000.0),
        ("neptune", 24_622_000.0),
    ];
    for (name, radius) in bodies {
        let wavelength = (radius as f64).log2().floor() as u8;
        let octaves = wavelength - 10;
        let settings = PlanetSettings {
            seed: 11,
            radius,
            hill_height: 1.0,
            largest_hill_wavelength_log2: wavelength,
            hill_octave_count: octaves,
            cave_wavelength_log2: 5,
            cave_half_thickness: 0.0,
        };
        let ground = PlanetGround::new(&settings);
        let mut heights = Vec::new();
        let count = 600_000u64;
        for step in 0..count {
            let a = mix(step * 3 + 1) as f64 / u64::MAX as f64;
            let b = mix(step * 3 + 2) as f64 / u64::MAX as f64;
            let z = 1.0 - 2.0 * a;
            let phi = std::f64::consts::TAU * b;
            let r = (1.0 - z * z).sqrt();
            let position = [radius * r * phi.cos(), radius * z, radius * r * phi.sin()];
            heights.push(ground.height(position, radius, LevelOfDetail::FULL_DETAIL));
        }
        heights.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let at = |share: f64| heights[((heights.len() - 1) as f64 * share) as usize];
        println!(
            "{name:8} R {radius:>12} wavelength 2^{wavelength} octaves {octaves}: min {:.3} p0.1 {:.3} median {:.3} p99.9 {:.3} max {:.3}  (per unit of hill height; limit {:.3})",
            heights[0],
            at(0.001),
            at(0.5),
            at(0.999),
            heights[heights.len() - 1],
            (0..6).count() as f64 * 0.0 + 2.0
        );
    }
}
