//! The materials of Cave's planet (`docs/specs/procedural-materials-spec.md`, sections 2 to 5): made when a world is opened to be run, from its secret; placed in the
//! ground by the planet's generator; recorded when taken.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use common::{SEED, Scene, VIEW_RADIUS, pose_at, say, tick_and_follow, tick_until};
use game_shell::files::{
    PrivateFileUse, open_recording, open_world, open_world_with, record_connection, save_world,
};
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use game_shell::{GameContent, Identity, PackageData};
use namespaced_id::NamespacedId;
use protocol::{Message, ServerMessage};
use server::GridView;
use transport::Connection;
use voxel_grid::{Brick, ChannelIndex};
use voxel_space::{BrickCoordinate, GridId, LevelIndex, VoxelCoordinate};
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;
use voxunami_cave::materials::is_material;
use voxunami_cave::materials::look::Look;
use voxunami_cave::materials::properties::MaterialProperties;
use voxunami_cave::materials::traits::VisibleTraits;
use voxunami_cave::messages::SetBlock;
use world_storage::{MaterialOrigin, WorldData, private_file_beside};

fn named(text: &str) -> NamespacedId {
    text.parse().expect("a valid identifier")
}

fn planet() -> NamespacedId {
    named("voxunami_cave:planet")
}

fn scratch_directory() -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_planet_materials_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

/// The materials the planet of this world places.
fn materials(world: &WorldData) -> Vec<NamespacedId> {
    world
        .planet_materials()
        .get(&planet())
        .expect("the planet has materials")
        .clone()
}

#[test]
fn a_world_opened_to_be_run_gives_its_planet_four_materials_of_its_own_made_from_its_secret() {
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();

    let ids = materials(&world);
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(is_material), "{ids:?}");
    let private = world.private_world().expect("a secret was started");
    for (slot, id) in ids.iter().enumerate() {
        let origin = MaterialOrigin {
            planet: planet(),
            slot: slot as u32,
        };
        assert_eq!(private.material(&origin).unwrap().0, *id);
        // Made, and not taken: no record.
        assert!(private.record_of(id).is_none());
        // And there is a block of it, which the package a client is welcomed with defines.
        let data = content.package_data();
        let number = data.raw_of(id).expect("a block of the material");
        assert!(data.blocks[number as usize].1.is_some());
    }

    // Another world's planet, of the same terrain seed, has other materials.
    let mut other_content = CaveContent::new();
    let other = open_world(&mut other_content, None, SEED).unwrap();
    assert!(materials(&other).iter().all(|id| !ids.contains(id)));
}

#[test]
fn the_blocks_of_materials_are_made_in_the_order_of_their_ids_which_says_nothing_of_their_slots() {
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let data = content.package_data();
    let mut by_number: Vec<(u32, NamespacedId)> = materials(&world)
        .into_iter()
        .map(|id| (data.raw_of(&id).unwrap(), id))
        .collect();
    by_number.sort();
    assert!(
        by_number.windows(2).all(|pair| pair[0].1 < pair[1].1),
        "{by_number:?}"
    );
}

#[test]
fn a_saved_world_keeps_its_materials_and_its_private_file_does_not_name_untaken_ones_twice() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let mut world = open_world(&mut content, Some(&path), SEED).unwrap();
    let ids = materials(&world);
    save_world(&content, &mut world, &path).unwrap();
    assert!(private_file_beside(&path).exists());

    let mut later = CaveContent::new();
    let opened = open_world(&mut later, Some(&path), SEED).unwrap();
    assert_eq!(materials(&opened), ids);
    assert!(opened.private_world().unwrap().record_of(&ids[0]).is_none());
    fs::remove_dir_all(&directory).unwrap();
}

/// A world opened with a material seed, as `--material-seed` asks.
fn open_with_material_seed(path: Option<&std::path::Path>, material_seed: &str) -> WorldData {
    open_world_with(
        &mut CaveContent::new(),
        path,
        SEED,
        PrivateFileUse::Open,
        Some(material_seed),
    )
    .unwrap()
}

/// What the planet of this world places, and what is told of each: all that makes a material look as it does.
fn materials_and_traits(world: &WorldData) -> Vec<(NamespacedId, Vec<(NamespacedId, i64)>)> {
    materials(world)
        .into_iter()
        .map(|id| {
            let number = world
                .described_material_number(&id)
                .expect("a material that is described");
            let traits = world.described_material(number).unwrap().traits.clone();
            (id, traits)
        })
        .collect()
}

#[test]
fn worlds_started_with_the_same_material_seed_have_the_same_materials() {
    let first = open_with_material_seed(None, "quartz hunting");
    let again = open_with_material_seed(None, "quartz hunting");
    assert_eq!(materials_and_traits(&first), materials_and_traits(&again));

    let other = open_with_material_seed(None, "quartz huntinG");
    assert!(
        materials(&other)
            .iter()
            .all(|id| !materials(&first).contains(id))
    );
}

#[test]
fn a_world_that_has_materials_keeps_them_and_is_not_opened_with_another_material_seed() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let mut world = open_world_with(
        &mut content,
        Some(&path),
        SEED,
        PrivateFileUse::Open,
        Some("mine"),
    )
    .unwrap();
    let ids = materials(&world);
    save_world(&content, &mut world, &path).unwrap();

    // The same command line a second time, and one that says nothing of it.
    assert_eq!(
        materials(&open_with_material_seed(Some(&path), "mine")),
        ids
    );
    let unsaid = open_world(&mut CaveContent::new(), Some(&path), SEED).unwrap();
    assert_eq!(materials(&unsaid), ids);

    // Another seed is a mistake that is said, not one that is passed over.
    let refused = open_world_with(
        &mut CaveContent::new(),
        Some(&path),
        SEED,
        PrivateFileUse::Open,
        Some("yours"),
    )
    .unwrap_err();
    assert!(refused.contains("--material-seed"), "{refused}");
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_world_run_without_its_private_file_places_no_materials() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let mut world = open_world(&mut content, Some(&path), SEED).unwrap();
    save_world(&content, &mut world, &path).unwrap();

    let without = open_world_with(
        &mut CaveContent::new(),
        Some(&path),
        SEED,
        PrivateFileUse::RunWithout,
        None,
    )
    .unwrap();
    assert!(without.planet_materials().is_empty());
    fs::remove_dir_all(&directory).unwrap();
}

/// A scene over a world whose planet's materials are placed as when it is opened to be run, with the material of slot 2 and its block number.
fn scene_with_materials() -> (Scene, NamespacedId, u32) {
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let material = materials(&world)[2].clone();
    let number = content.package_data().raw_of(&material).unwrap();
    (Scene::in_this_world(content, world), material, number)
}

fn recorded(scene: &Scene, material: &NamespacedId) -> bool {
    scene
        .rig
        .server
        .world()
        .private_world()
        .expect("the world has a secret")
        .record_of(material)
        .is_some()
}

/// Has the player ask for `block` at a voxel of the level they are in, and runs some ticks.
fn ask_for(scene: &mut Scene, player: &mut common::Player, block: &NamespacedId, at: [i128; 3]) {
    let message = SetBlock {
        grid: GridId::root(LevelIndex::MAIN),
        at: VoxelCoordinate::new(at[0], at[1], at[2]),
        block: block.clone(),
        state: 0,
        against: None,
    };
    player.send_game_message(SetBlock::kind(), message.encode());
    tick_and_follow(scene, player, 3);
}

#[test]
fn a_material_of_a_planet_is_recorded_when_a_player_places_a_block_of_it_or_breaks_one() {
    let (mut scene, material, number) = scene_with_materials();
    let mut player = scene.rig.join([30.5, 205.0, 30.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);

    // A block that is no planet's material is placed and nothing is recorded.
    ask_for(
        &mut scene,
        &mut player,
        &named("base_blocks:stone"),
        [30, 205, 34],
    );
    assert!(!recorded(&scene, &material));

    ask_for(&mut scene, &mut player, &material, [30, 205, 35]);
    let channel = CaveContent::new().block_channel();
    let held = scene
        .rig
        .server
        .world()
        .main()
        .overrides
        .get(channel, VoxelCoordinate::new(30, 205, 35));
    assert_eq!(held, number, "the block was placed");
    assert!(recorded(&scene, &material));
}

#[test]
fn a_material_broken_out_of_the_ground_is_recorded() {
    let (mut scene, material, number) = scene_with_materials();
    // A block of the material that nobody placed, as the ground of a planet holds it: written into the terrain by the world.
    let channel = CaveContent::new().block_channel();
    scene.run(move |world| {
        world
            .grid(GridId::root(LevelIndex::MAIN))
            .unwrap()
            .set(channel, VoxelCoordinate::new(30, 205, 34), number)
            .unwrap();
    });
    let mut player = scene.rig.join([30.5, 205.0, 30.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    assert!(!recorded(&scene, &material));

    ask_for(
        &mut scene,
        &mut player,
        &named("base_blocks:air"),
        [30, 205, 34],
    );
    assert!(recorded(&scene, &material));
}

/// Where the planet of a scene's world is: the middle of the ship that is its ground.
fn planet_centre(scene: &Scene) -> [f64; 3] {
    let data = scene.rig.server.world();
    let (_, ship) = data
        .grids()
        .iter()
        .find(|(_, ship)| ship.terrain.is_some())
        .expect("the planet is in memory");
    ship.pose.position.in_voxels()
}

/// The bricks round the top of the planet, as the generator named for it in this world makes them.
fn top_of_the_planet(world: &WorldData) -> Vec<Brick> {
    let generators = world.main().terrain.generators();
    let generator = generators
        .entry(generators.runtime_id(&planet()).unwrap())
        .unwrap()
        .content()
        .unwrap();
    let layout = world.main().overrides.layout();
    (0..6)
        .flat_map(|x| (1988..1993).flat_map(move |y| (0..6).map(move |z| (x, y, z))))
        .map(|(x, y, z)| generator.generate_brick(layout, BrickCoordinate::new(x, y, z)))
        .collect()
}

/// How many voxels of these bricks are of one of these blocks.
fn voxels_of(bricks: &[Brick], channel: ChannelIndex, blocks: &[u32]) -> usize {
    bricks
        .iter()
        .map(|brick| {
            brick
                .channel(channel)
                .indices_where(|block| blocks.contains(&block))
                .len()
        })
        .sum()
}

#[test]
fn a_player_near_the_planet_is_told_its_materials_and_makes_the_ground_the_server_does_and_one_far_off_is_not()
 {
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let numbers: Vec<u32> = materials(&world)
        .iter()
        .map(|material| content.package_data().raw_of(material).unwrap())
        .collect();
    let channel = content.block_channel();
    let mut scene = Scene::in_this_world(content, world);
    let [x, y, z] = planet_centre(&scene);

    // Beside the planet's top, and a long way over it: 200,000 voxels from a planet of 63,710 is farther than the server tells.
    let mut near = scene.rig.join([x + 90.0, y + 63_950.0, z + 90.0], 0.0, 0.0);
    let mut far = scene
        .rig
        .join([x + 90.0, y + 200_000.0, z + 90.0], 0.0, 0.0);
    for _ in 0..4 {
        tick_and_follow(&mut scene, &mut near, 1);
        far.advance().unwrap();
    }

    let server = top_of_the_planet(scene.rig.server.world());
    assert!(
        voxels_of(&server, channel, &numbers) > 100,
        "the server's ground holds its materials"
    );
    let told = top_of_the_planet(near.client().world().world());
    assert_eq!(told, server, "bit for bit");
    let untold = top_of_the_planet(far.client().world().world());
    assert_eq!(voxels_of(&untold, channel, &numbers), 0);
}

/// How many times a recording says the materials of a planet.
fn times_told(recording: &std::path::Path) -> usize {
    use std::io::Cursor;
    let bytes = fs::read(recording).unwrap();
    let mut reader = replay::ReplayReader::new(Cursor::new(bytes)).unwrap();
    let mut told = 0;
    while let Some(frame) = reader.next_frame().unwrap() {
        if matches!(
            ServerMessage::decode(&frame).unwrap(),
            ServerMessage::PlanetMaterials { .. }
        ) {
            told += 1;
        }
    }
    told
}

#[test]
fn materials_are_told_when_the_body_comes_near_once_and_a_recording_of_it_holds_them() {
    let directory = scratch_directory();
    let recording = directory.join("arrival.voxreplay");
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let mut scene = Scene::in_this_world(content, world);
    let [x, y, z] = planet_centre(&scene);
    let connection = record_connection(scene.rig.connector.connect().unwrap(), &recording).unwrap();
    let mut player = scene
        .rig
        .join_with(connection, [x + 90.0, y + 200_000.0, z + 90.0], 0.0, 0.0);
    tick_and_follow(&mut scene, &mut player, 3);

    say(
        &mut scene,
        &mut player,
        &format!("/tp {} {} {}", x + 90.0, y + 63_950.0, z + 90.0),
    );
    tick_and_follow(&mut scene, &mut player, 6);
    let server = top_of_the_planet(scene.rig.server.world());
    assert_eq!(top_of_the_planet(player.client().world().world()), server);
    drop(player);
    assert_eq!(times_told(&recording), 1);

    // And playing the recording gets there too: a viewer of it has the planet the player had.
    let connection: Box<dyn Connection> = Box::new(open_recording(&recording).unwrap());
    let mut viewer = Session::<_, Cave>::connect(
        connection,
        &Identity::generate(),
        "player",
        Mode::Replaying,
        VIEW_RADIUS,
        camera_at([0.0; 3], 0.0, 0.0),
        || {},
    )
    .unwrap();
    while viewer.advance_one_tick().is_ok_and(|applied| applied) {}
    assert_eq!(top_of_the_planet(viewer.client().world().world()), server);
    fs::remove_dir_all(&directory).unwrap();
}

/// The visible traits this world's secret gives the material of a slot of the planet.
fn traits_of_slot(world: &WorldData, slot: u32) -> VisibleTraits {
    let origin = MaterialOrigin {
        planet: planet(),
        slot,
    };
    let (_, draws) = world
        .private_world()
        .expect("the world has a secret")
        .material(&origin)
        .expect("the planet has a generator");
    VisibleTraits::drawn(&draws)
}

/// The flat colour and the picture a player's program has for a material.
fn drawn_for<'a>(
    player: &'a common::Player,
    material: &NamespacedId,
) -> ([f32; 3], &'a data_packs::Tile) {
    let package = player.package();
    let number = package.raw_of(material).expect("it is listed") as usize;
    let block = package.blocks[number].1.as_ref().expect("it is defined");
    let place = block.pictures().expect("it is drawn").top;
    (
        block.color,
        &package.tile_classes[place.class()][place.layer()],
    )
}

/// The materials of one telling, each with its traits.
type Told = Vec<(NamespacedId, Vec<(NamespacedId, i64)>)>;

/// The messages a recording holds that tell materials, in order: whether each is a planet's set, and the materials of it.
fn tellings(recording: &std::path::Path) -> Vec<(bool, Told)> {
    use std::io::Cursor;
    let bytes = fs::read(recording).unwrap();
    let mut reader = replay::ReplayReader::new(Cursor::new(bytes)).unwrap();
    let mut found = Vec::new();
    while let Some(frame) = reader.next_frame().unwrap() {
        let (planets, materials) = match ServerMessage::decode(&frame).unwrap() {
            ServerMessage::PlanetMaterials { slots, .. } => (true, slots),
            ServerMessage::MaterialsMet { materials, .. } => (false, materials),
            _ => continue,
        };
        let materials = materials
            .into_iter()
            .map(|shown| (shown.material, shown.traits))
            .collect();
        found.push((planets, materials));
    }
    found
}

#[test]
fn a_player_near_the_planet_is_told_each_materials_visible_traits_and_draws_it_with_them() {
    let directory = scratch_directory();
    let recording = directory.join("near.voxreplay");
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let ids = materials(&world);
    let number = content.package_data().raw_of(&ids[0]).unwrap();
    let channel = content.block_channel();
    let traits: Vec<VisibleTraits> = (0..4).map(|slot| traits_of_slot(&world, slot)).collect();
    let mut scene = Scene::in_this_world(content, world);
    let [x, y, z] = planet_centre(&scene);
    let connection = record_connection(scene.rig.connector.connect().unwrap(), &recording).unwrap();
    let mut near = scene
        .rig
        .join_with(connection, [x + 90.0, y + 63_950.0, z + 90.0], 0.0, 0.0);
    tick_and_follow(&mut scene, &mut near, 4);
    scene.rig.settle(&mut [&mut near]);
    // A block of one of them put beside the player, after the set was told.
    let beside = VoxelCoordinate::new(
        (x + 94.0) as i128,
        (y + 63_950.0) as i128,
        (z + 90.0) as i128,
    );
    scene.run(move |world| {
        world
            .grid(GridId::root(LevelIndex::MAIN))
            .unwrap()
            .set(channel, beside, number)
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut near, 3);
    let seen = near
        .client()
        .world()
        .world()
        .main()
        .overrides
        .get(channel, beside);
    assert_eq!(seen, number, "the player was sent the block");

    for (material, traits) in ids.iter().zip(&traits) {
        let (color, tile) = drawn_for(&near, material);
        assert_eq!(*tile, Look::of(material).picture_with(traits), "{material}");
        assert_eq!(Some(color), data_packs::average_color(&[(tile, 1)]));
    }
    drop(near);
    // Told as the planet's set, and not again one by one.
    let told = tellings(&recording);
    assert_eq!(told.len(), 1, "{told:?}");
    let (planets, shown) = &told[0];
    assert!(planets);
    let expected: Vec<_> = ids
        .iter()
        .cloned()
        .zip(traits.iter().map(|traits| traits.to_message()))
        .collect();
    assert_eq!(*shown, expected);
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_player_far_from_the_planet_is_told_a_materials_traits_when_first_shown_a_block_of_it() {
    let directory = scratch_directory();
    let recording = directory.join("far.voxreplay");
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let ids = materials(&world);
    let numbers: Vec<u32> = ids
        .iter()
        .map(|material| content.package_data().raw_of(material).unwrap())
        .collect();
    let channel = content.block_channel();
    let traits = traits_of_slot(&world, 1);
    let mut scene = Scene::in_this_world(content, world);
    let [x, y, z] = planet_centre(&scene);
    let place = [x + 90.0, y + 200_000.0, z + 90.0];
    let connection = record_connection(scene.rig.connector.connect().unwrap(), &recording).unwrap();
    let mut far = scene.rig.join_with(connection, place, 0.0, 0.0);
    tick_and_follow(&mut scene, &mut far, 4);
    // (It has asked what to watch, and been answered.)
    scene.rig.settle(&mut [&mut far]);

    // Nothing told yet: every material is drawn from its id alone.
    for material in &ids {
        assert_eq!(*drawn_for(&far, material).1, Look::of(material).picture());
    }

    // A block of one of them is put where the player is, as if brought there.
    let voxel = |along: i128| {
        VoxelCoordinate::new(
            place[0] as i128 + 4 + along,
            place[1] as i128,
            place[2] as i128,
        )
    };
    let number = numbers[1];
    for along in 0..2 {
        let at = voxel(along);
        scene.run(move |world| {
            world
                .grid(GridId::root(LevelIndex::MAIN))
                .unwrap()
                .set(channel, at, number)
                .unwrap();
        });
        tick_and_follow(&mut scene, &mut far, 3);
    }

    let (color, tile) = drawn_for(&far, &ids[1]);
    assert_eq!(*tile, Look::of(&ids[1]).picture_with(&traits));
    assert_eq!(Some(color), data_packs::average_color(&[(tile, 1)]));
    // The others it has still not been shown.
    assert_eq!(*drawn_for(&far, &ids[0]).1, Look::of(&ids[0]).picture());
    drop(far);
    // Once, for the one block shown, and no planet's set.
    assert_eq!(
        tellings(&recording),
        [(false, vec![(ids[1].clone(), traits.to_message())])]
    );

    // A viewer of the recording draws it the same.
    let connection: Box<dyn Connection> = Box::new(open_recording(&recording).unwrap());
    let mut viewer = Session::<_, Cave>::connect(
        connection,
        &Identity::generate(),
        "player",
        Mode::Replaying,
        VIEW_RADIUS,
        camera_at([0.0; 3], 0.0, 0.0),
        || {},
    )
    .unwrap();
    while viewer.advance_one_tick().is_ok_and(|applied| applied) {}
    let package = viewer.package();
    let block = package.blocks[number as usize].1.as_ref().unwrap();
    let tile = Look::of(&ids[1]).picture_with(&traits);
    assert_eq!(Some(block.color), data_packs::average_color(&[(&tile, 1)]));
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_materials_traits_are_the_same_when_the_world_is_opened_again() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let mut world = open_world(&mut content, Some(&path), SEED).unwrap();
    let described = |content: &CaveContent, world: &WorldData| -> Vec<_> {
        materials(world)
            .iter()
            .map(|material| {
                let number = content.package_data().raw_of(material).unwrap();
                let described = world.described_material(number).expect("it has traits");
                assert_eq!(described.material, *material);
                assert_eq!(described.generator, voxunami_cave::materials::generator());
                described.traits.clone()
            })
            .collect()
    };
    let first = described(&content, &world);
    let expected: Vec<_> = (0..4)
        .map(|slot| traits_of_slot(&world, slot).to_message())
        .collect();
    assert_eq!(first, expected);
    save_world(&content, &mut world, &path).unwrap();

    let mut later = CaveContent::new();
    let opened = open_world(&mut later, Some(&path), SEED).unwrap();
    assert_eq!(described(&later, &opened), first);
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_material_seen_only_in_a_distant_picture_of_the_world_is_told_too() {
    let mut content = CaveContent::new();
    let world = open_world(&mut content, None, SEED).unwrap();
    let ids = materials(&world);
    let number = content.package_data().raw_of(&ids[2]).unwrap();
    let channel = content.block_channel();
    let traits = traits_of_slot(&world, 2);
    let mut scene = Scene::in_this_world(content, world);
    let [x, y, z] = planet_centre(&scene);
    let place = [x + 90.0, y + 200_000.0, z + 90.0];
    let mut far = scene.rig.join(place, 0.0, 0.0);
    far.enable_level_detail();
    scene.rig.settle(&mut [&mut far]);

    // A solid brick of it, far past the bricks this player is sent (3 bricks each way) and well inside what they draw from far off.
    let corner = [
        (place[0] as i128).div_euclid(32) + 20,
        (place[1] as i128).div_euclid(32),
        (place[2] as i128).div_euclid(32),
    ]
    .map(|brick| brick * 32);
    scene.run(move |world| {
        let mut grid = world.grid(GridId::root(LevelIndex::MAIN)).unwrap();
        for x in 0..32 {
            for y in 0..32 {
                for z in 0..32 {
                    let at = VoxelCoordinate::new(corner[0] + x, corner[1] + y, corner[2] + z);
                    grid.set(channel, at, number).unwrap();
                }
            }
        }
    });

    // The nodes of it are made on other threads and then sent.
    let told = Look::of(&ids[2]).picture_with(&traits);
    let color = data_packs::average_color(&[(&told, 1)]).unwrap();
    let player = std::cell::RefCell::new(far);
    tick_until(
        &mut scene,
        "the material of a distant picture to be told",
        |scene| {
            let mut player = player.borrow_mut();
            scene.rig.step();
            player.advance().unwrap();
            player.update_view();
        },
        |_| drawn_for(&player.borrow(), &ids[2]).0 == color,
    );
    // No brick of it was sent: the distant picture alone showed it.
    let brick = BrickCoordinate::new(corner[0] / 32, corner[1] / 32, corner[2] / 32);
    assert!(
        player
            .borrow()
            .client()
            .world()
            .world()
            .main()
            .overrides
            .brick(brick)
            .is_none()
    );
}

// ---- density ----

/// The density the secret of this world gives the material of a slot of its planet.
fn density_of_slot(world: &WorldData, slot: u32) -> u32 {
    let private = world.private_world().expect("a secret was started");
    let (_, draws) = private
        .material(&MaterialOrigin {
            planet: planet(),
            slot,
        })
        .unwrap();
    MaterialProperties::drawn(&draws).density
}

/// What a block weighs in the table made of a package.
fn weight_in(package: &PackageData, block: &NamespacedId) -> u32 {
    let table = package.block_table().unwrap();
    let density = table.handle::<u32>(&block_models::engine::DENSITY).unwrap();
    table.get_of(density, package.raw_of(block).unwrap(), 0)
}

/// The densities of the materials of the slots of the planet in the table of a package, which are checked to be what the secret says.
fn assert_weighs_as_the_secret_says(package: &PackageData, world: &WorldData) -> Vec<u32> {
    materials(world)
        .iter()
        .zip(0..)
        .map(|(material, slot)| {
            let density = density_of_slot(world, slot);
            assert_eq!(weight_in(package, material), density, "slot {slot}");
            density
        })
        .collect()
}

#[test]
fn each_planet_material_weighs_on_the_server_what_the_secret_says_through_a_reload_and_a_reopening()
{
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let mut world = open_world(&mut content, Some(&path), SEED).unwrap();
    let densities = assert_weighs_as_the_secret_says(&content.package_data(), &world);
    // (Four draws that all came out the default would show nothing; no two worlds' secrets are alike, but this is as good as sure.)
    assert!(
        densities.iter().any(|&density| density != 1_000),
        "{densities:?}"
    );

    content.reload_packs(&[]).unwrap();
    assert_eq!(
        assert_weighs_as_the_secret_says(&content.package_data(), &world),
        densities
    );

    save_world(&content, &mut world, &path).unwrap();
    let mut later = CaveContent::new();
    let opened = open_world(&mut later, Some(&path), SEED).unwrap();
    assert_eq!(
        assert_weighs_as_the_secret_says(&later.package_data(), &opened),
        densities
    );

    // Without the private file there is nothing to say what they weigh: they are unknown blocks of the default.
    let mut without = CaveContent::new();
    open_world_with(
        &mut without,
        Some(&path),
        SEED,
        PrivateFileUse::RunWithout,
        None,
    )
    .unwrap();
    assert!(without.package_data().server_only.is_empty());
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn no_package_a_client_is_sent_says_what_a_material_weighs() {
    let directory = scratch_directory();
    let recording = directory.join("weights.voxreplay");
    let (mut scene, material, _) = scene_with_materials();
    let connection = record_connection(scene.rig.connector.connect().unwrap(), &recording).unwrap();
    let mut player = scene
        .rig
        .join_with(connection, [30.5, 205.0, 30.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    // A new block makes the server send its package again.
    let discovered = "voxunami_cave:m00112233445566778899aabbccddeeff";
    say(
        &mut scene,
        &mut player,
        &format!("/dev_discover_material {discovered}"),
    );
    assert_eq!(common::host_between_ticks(&mut scene), 1);
    tick_and_follow(&mut scene, &mut player, 3);
    assert_ne!(weight_in(&scene.package.package(), &material), 1_000);
    drop(player);

    let bytes = fs::read(&recording).unwrap();
    let mut reader = replay::ReplayReader::new(std::io::Cursor::new(bytes)).unwrap();
    let mut packages = 0;
    while let Some(frame) = reader.next_frame().unwrap() {
        let sent = match ServerMessage::decode(&frame).unwrap() {
            ServerMessage::Welcome(welcome) => welcome.package,
            ServerMessage::PackageReplaced { package, .. } => package,
            _ => continue,
        };
        packages += 1;
        let sent = PackageData::decode(&sent).unwrap();
        assert_eq!(weight_in(&sent, &material), 1_000, "the default");
    }
    assert_eq!(packages, 2, "the welcome and the replacement");
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_ship_of_a_material_weighs_what_the_material_does() {
    let (mut scene, material, number) = scene_with_materials();
    let density = density_of_slot(scene.rig.server.world(), 2);
    assert_eq!(weight_in(&scene.package.package(), &material), density);
    let channel = CaveContent::new().block_channel();
    let made = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&made);
    scene.run(move |world| {
        let grid = world
            .create_grid(LevelIndex::MAIN, pose_at(30.0, 260.0, 30.0))
            .unwrap();
        *slot.lock().unwrap() = Some(grid);
        world.set_grid_held(grid, true).unwrap();
        let mut view = world.grid(grid).unwrap();
        for x in 0..3 {
            view.set(channel, VoxelCoordinate::new(x, 0, 0), number)
                .unwrap();
        }
    });
    scene.ticks(5);
    let mass = scene
        .rig
        .server
        .world()
        .grids()
        .get(made.lock().unwrap().expect("a ship was made"))
        .unwrap()
        .mass;
    assert_eq!(mass, 3.0 * f64::from(density));
}

/// What a block rubs with, in thousandths, in the table made of a package.
fn friction_in(package: &PackageData, block: &NamespacedId) -> u16 {
    let table = package.block_table().unwrap();
    let friction = table
        .handle::<u16>(&block_models::engine::FRICTION)
        .unwrap();
    table.get_of(friction, package.raw_of(block).unwrap(), 0)
}

#[test]
fn each_planet_material_grips_on_the_server_as_the_secret_says_and_a_client_is_sent_the_default() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let world = open_world(&mut content, Some(&path), SEED).unwrap();
    let private = world.private_world().expect("a secret was started");
    let wanted: Vec<u16> = (0..)
        .zip(materials(&world))
        .map(|(slot, _)| {
            let (_, draws) = private
                .material(&MaterialOrigin {
                    planet: planet(),
                    slot,
                })
                .unwrap();
            MaterialProperties::drawn(&draws).friction
        })
        .collect();
    assert!(wanted.iter().any(|&friction| friction != 600), "{wanted:?}");
    let package = content.package_data();
    let got: Vec<u16> = materials(&world)
        .iter()
        .map(|material| friction_in(&package, material))
        .collect();
    assert_eq!(got, wanted);
    // What a client is sent has the default for every one.
    let sent = PackageData::decode(&package.encode()).unwrap();
    for material in materials(&world) {
        assert_eq!(friction_in(&sent, &material), 600);
    }
    // And a reload keeps them.
    content.reload_packs(&[]).unwrap();
    let again: Vec<u16> = materials(&world)
        .iter()
        .map(|material| friction_in(&content.package_data(), material))
        .collect();
    assert_eq!(again, wanted);
    fs::remove_dir_all(&directory).unwrap();
}

/// What a block gives back of its closing speed, in thousandths, in the table made of a package.
fn rebound_in(package: &PackageData, block: &NamespacedId) -> u16 {
    let table = package.block_table().unwrap();
    let rebound = table
        .handle::<u16>(&block_models::engine::RESTITUTION)
        .unwrap();
    table.get_of(rebound, package.raw_of(block).unwrap(), 0)
}

#[test]
fn each_planet_material_rebounds_on_the_server_as_the_secret_says_and_a_client_is_sent_none() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let mut content = CaveContent::new();
    let world = open_world(&mut content, Some(&path), SEED).unwrap();
    let private = world.private_world().expect("a secret was started");
    let wanted: Vec<u16> = (0..)
        .zip(materials(&world))
        .map(|(slot, _)| {
            let (_, draws) = private
                .material(&MaterialOrigin {
                    planet: planet(),
                    slot,
                })
                .unwrap();
            MaterialProperties::drawn(&draws).restitution
        })
        .collect();
    // (Most rebound a little or nothing, and every one is within what the table gives.)
    assert!(wanted.iter().any(|&rebound| rebound != 0), "{wanted:?}");
    assert!(wanted.iter().all(|&rebound| rebound <= 990), "{wanted:?}");
    let package = content.package_data();
    let got: Vec<u16> = materials(&world)
        .iter()
        .map(|material| rebound_in(&package, material))
        .collect();
    assert_eq!(got, wanted);
    // What a client is sent has the default (none) for every one.
    let sent = PackageData::decode(&package.encode()).unwrap();
    for material in materials(&world) {
        assert_eq!(rebound_in(&sent, &material), 0);
    }
    // And a reload keeps them.
    content.reload_packs(&[]).unwrap();
    let again: Vec<u16> = materials(&world)
        .iter()
        .map(|material| rebound_in(&content.package_data(), material))
        .collect();
    assert_eq!(again, wanted);
    fs::remove_dir_all(&directory).unwrap();
}

/// How deep a block gives way, in thousandths of a block, in the table made of a package.
fn squish_depth_in(package: &PackageData, block: &NamespacedId) -> u16 {
    let table = package.block_table().unwrap();
    let depth = table
        .handle::<u16>(&block_models::engine::SQUISH_DEPTH)
        .unwrap();
    table.get_of(depth, package.raw_of(block).unwrap(), 0)
}

#[test]
fn some_planet_materials_give_way_on_the_server_as_the_secret_says_and_a_client_is_sent_none() {
    // About one in twenty gives way and a planet has a few, so seeds are tried (the material seed makes them the same every time) until one has a soft material.
    let (mut content, world, wanted) = (0..400)
        .find_map(|number| {
            let mut content = CaveContent::new();
            let world = open_world_with(
                &mut content,
                None,
                SEED,
                PrivateFileUse::Open,
                Some(&format!("soft {number}")),
            )
            .unwrap();
            let private = world.private_world().expect("a secret was started");
            let wanted: Vec<u16> = (0..)
                .zip(materials(&world))
                .map(|(slot, _)| {
                    let (_, draws) = private
                        .material(&MaterialOrigin {
                            planet: planet(),
                            slot,
                        })
                        .unwrap();
                    MaterialProperties::drawn(&draws).squish.depth
                })
                .collect();
            wanted
                .iter()
                .any(|&depth| depth > 0)
                .then_some((content, world, wanted))
        })
        .expect("a seed in 400 gives a planet a soft material");
    let package = content.package_data();
    let got: Vec<u16> = materials(&world)
        .iter()
        .map(|material| squish_depth_in(&package, material))
        .collect();
    assert_eq!(got, wanted);
    // What a client is sent has the default (none) for every one.
    let sent = PackageData::decode(&package.encode()).unwrap();
    for material in materials(&world) {
        assert_eq!(squish_depth_in(&sent, &material), 0);
    }
    // And a reload keeps them.
    content.reload_packs(&[]).unwrap();
    let again: Vec<u16> = materials(&world)
        .iter()
        .map(|material| squish_depth_in(&content.package_data(), material))
        .collect();
    assert_eq!(again, wanted);
}

/// The replies that say what a material weighs.
fn weights_told(replies: &[String]) -> Vec<&String> {
    replies
        .iter()
        .filter(|reply| reply.contains("density"))
        .collect()
}

fn told_line(material: &NamespacedId, density: u32) -> String {
    format!("{material} has a density of {density} kilograms a cubic metre")
}

#[test]
fn a_player_is_told_what_a_material_weighs_the_first_time_they_place_or_mine_it() {
    let (mut scene, material, number) = scene_with_materials();
    let other = materials(scene.rig.server.world())[0].clone();
    let (density, other_density) = (
        density_of_slot(scene.rig.server.world(), 2),
        density_of_slot(scene.rig.server.world(), 0),
    );
    let channel = CaveContent::new().block_channel();
    // A block of the material that nobody placed, to be mined.
    scene.run(move |world| {
        world
            .grid(GridId::root(LevelIndex::MAIN))
            .unwrap()
            .set(channel, VoxelCoordinate::new(30, 205, 34), number)
            .unwrap();
    });
    let mut first = scene.rig.join([30.5, 205.0, 30.5], 0.0, 0.0);
    let mut second = scene.rig.join([32.5, 205.0, 30.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut first, &mut second]);
    first.take_command_replies();
    second.take_command_replies();

    // A block that is no material says nothing.
    ask_for(
        &mut scene,
        &mut first,
        &named("base_blocks:stone"),
        [30, 205, 36],
    );
    assert!(weights_told(&first.take_command_replies()).is_empty());

    // Mined: told, and once.
    ask_for(
        &mut scene,
        &mut first,
        &named("base_blocks:air"),
        [30, 205, 34],
    );
    assert_eq!(
        weights_told(&first.take_command_replies()),
        [&told_line(&material, density)]
    );
    // Placed after that: nothing more.
    ask_for(&mut scene, &mut first, &material, [30, 205, 35]);
    assert!(weights_told(&first.take_command_replies()).is_empty());
    // Another material is another thing to learn.
    ask_for(&mut scene, &mut first, &other, [30, 205, 37]);
    assert_eq!(
        weights_told(&first.take_command_replies()),
        [&told_line(&other, other_density)]
    );

    // The other player has been told nothing of what the first did, and is told on placing it themselves.
    tick_and_follow(&mut scene, &mut second, 2);
    assert!(weights_told(&second.take_command_replies()).is_empty());
    ask_for(&mut scene, &mut second, &material, [32, 205, 35]);
    assert_eq!(
        weights_told(&second.take_command_replies()),
        [&told_line(&material, density)]
    );
}
