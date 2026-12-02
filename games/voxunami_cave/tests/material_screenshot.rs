//! A picture taken without a window shows a material as the game was told of it, though it was told only while the world was loading
//! (`docs/specs/procedural-materials-spec.md`, section 4). Needs a GPU; without one it prints a notice and passes, unless `VOX_REQUIRE_GPU` is set.

use std::fs;

use game_shell::files::save_world;
use game_shell::{GameContent, place_planet_materials};
use namespaced_id::NamespacedId;
use renderer::GraphicsContext;
use secret_derivation::WorldSecret;
use voxel_space::VoxelCoordinate;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;
use voxunami_cave::materials::look::Look;
use voxunami_cave::materials::traits::VisibleTraits;
use world_storage::MaterialOrigin;

const SEED: u64 = 2024;
/// Far from the planet, so that the player is told of a material only when shown a block of it.
const PLACE: [i128; 3] = [90, 200_000, 90];

/// The red, green and blue of a color as shares of their sum: what stays as a face is lit more or less.
fn shares(color: [f64; 3]) -> [f64; 3] {
    let sum: f64 = color.iter().sum::<f64>().max(1.0e-9);
    color.map(|part| part / sum)
}

fn apart(first: [f64; 3], second: [f64; 3]) -> f64 {
    first.iter().zip(second).map(|(a, b)| (a - b).abs()).sum()
}

fn average(tile: &data_packs::Tile) -> [f64; 3] {
    data_packs::average_color(&[(tile, 1)])
        .expect("opaque")
        .map(f64::from)
}

#[test]
fn a_screenshot_shows_a_material_told_while_the_world_loaded() {
    if GraphicsContext::all_physical_adapters().is_empty() {
        assert!(
            std::env::var_os("VOX_REQUIRE_GPU").is_none(),
            "VOX_REQUIRE_GPU is set but no graphics adapter is available"
        );
        eprintln!("no graphics adapter available; skipping GPU test");
        return;
    }
    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_material_screenshot_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    let (world_file, picture) = (directory.join("cave.vox"), directory.join("floor.png"));

    // A world of a secret chosen here, so that its materials are the same every time.
    let mut content = CaveContent::new();
    let mut world = content.new_world(SEED);
    world
        .private_world_or_start(|| WorldSecret::from_bytes([9; 32]))
        .unwrap();
    place_planet_materials(&mut content, &mut world).unwrap();
    // The material of the planet whose two looks, from its id alone and with its traits, differ the most in color.
    let planet: NamespacedId = "voxunami_cave:planet".parse().unwrap();
    let (material, difference, by_id, told) = world.planet_materials()[&planet]
        .iter()
        .enumerate()
        .map(|(slot, material)| {
            let origin = MaterialOrigin {
                planet: planet.clone(),
                slot: slot as u32,
            };
            let (_, draws) = world.private_world().unwrap().material(&origin).unwrap();
            let by_id = shares(average(&Look::of(material).picture()));
            let told = shares(average(
                &Look::of(material).picture_with(&VisibleTraits::drawn(&draws)),
            ));
            (material.clone(), apart(by_id, told), by_id, told)
        })
        .max_by(|first, second| first.1.total_cmp(&second.1))
        .unwrap();
    assert!(
        difference > 0.15,
        "the two looks can be told apart: {difference}"
    );

    // A floor of it under where the player looks from.
    let number = content.package_data().raw_of(&material).unwrap();
    let channel = content.block_channel();
    for x in -6..7 {
        for z in -6..7 {
            let at = VoxelCoordinate::new(PLACE[0] + x, PLACE[1] - 3, PLACE[2] + z);
            world.main_mut().overrides.set(channel, at, number);
        }
    }
    save_world(&content, &mut world, &world_file).unwrap();

    let camera = format!("{}.5,{},{}.5", PLACE[0], PLACE[1], PLACE[2]);
    let arguments = [
        "--world",
        world_file.to_str().unwrap(),
        "--camera",
        &camera,
        "--pitch",
        "-89",
        "--time",
        "noon",
        "--size",
        "64x64",
        "--view-radius",
        "3",
        "--screenshot",
        picture.to_str().unwrap(),
    ];
    game_shell::run_play::<Cave>(arguments.map(str::to_owned)).unwrap();

    let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(&picture).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    // The middle of the picture, off the crosshair: 8 by 8 pixels up and to the left of the centre.
    let mut sum = [0.0; 3];
    for y in 20..28 {
        for x in 20..28 {
            let at = (y * 64 + x) * 4;
            for part in 0..3 {
                sum[part] += f64::from(pixels[at + part]);
            }
        }
    }
    let seen = shares(sum);
    assert!(
        apart(seen, told) < apart(seen, by_id),
        "{material} is drawn from its id alone: seen {seen:?}, told {told:?}, by id {by_id:?}"
    );
    fs::remove_dir_all(&directory).unwrap();
}
