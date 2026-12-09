//! Materials, the prototype (`docs/specs/procedural-materials-spec.md`, section 10), played through a server and sessions:
//! `/dev_discover_material`, the block it makes while the world runs, the picture each client draws for it, and that a saved world and a
//! recording have it.

mod common;

use std::collections::BTreeMap;

use common::{
    Player, PlayerExt, Rig, SEED, Scene, VIEW_RADIUS, above_ground, above_the_ground,
    faces_drawn_with_the_picture_of, ground_height, host_between_ticks,
    pictures_made_or_taken_down, raw_in, say, updates_of_settling,
};
use entities::Inventory;
use game_shell::files::{open_recording, open_world, record_connection, save_world};
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use game_shell::{GameContent, GameDefinition, Identity, PackCheck, PackageData, RawFile, RawPack};
use namespaced_id::NamespacedId;
use player_presence::player_kind;
use transport::Connection;
use voxel_meshing::PackedBrickMesh;
use voxel_space::{BrickCoordinate, VoxelCoordinate};
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::{Cave, request_block};
use voxunami_cave::items::PLACEABLE;
use voxunami_cave::materials::{EXAMPLE, look};
use world_view::MeshUpdate;

const FIRST: &str = "voxunami_cave:m000000000000000000000000000000a1";
const SECOND: &str = "voxunami_cave:m000000000000000000000000000000b2";

fn id(text: &str) -> NamespacedId {
    text.parse().expect("an identifier")
}

/// The first of the players types `/dev_discover_material WHAT`; returns what they are told and how many blocks were made.
fn discover(scene: &mut Scene, players: &mut [&mut Player], what: &str) -> (String, usize) {
    players[0].take_command_replies();
    players[0].send_command(&format!("/dev_discover_material {what}"));
    scene.rig.settle(players);
    let made = host_between_ticks(scene);
    scene.rig.settle(players);
    (players[0].take_command_replies().join(" | "), made)
}

/// That a client draws this material: its block has the picture its id gives on every face, and the average of it for its flat colour.
fn assert_drawn(package: &PackageData, material: &str) {
    let number = package
        .raw_of(&id(material))
        .unwrap_or_else(|| panic!("no block {material}")) as usize;
    let block = package.blocks[number].1.as_ref().expect("it is defined");
    let pictures = block.pictures().expect("it has pictures");
    let tile = look::Look::of(&id(material)).picture();
    for place in [pictures.top, pictures.side, pictures.bottom] {
        assert_eq!(package.tile_classes[place.class()][place.layer()], tile);
    }
    assert_eq!(Some(block.color), data_packs::average_color(&[(&tile, 1)]));
}

/// How many of a block the first player in the world carries.
fn carried(rig: &Rig, what: &str) -> u64 {
    rig.server
        .world()
        .entities()
        .iter()
        .find(|entity| entity.kind == player_kind())
        .expect("a player has an entity")
        .components
        .get::<Inventory>()
        .unwrap()
        .unwrap()
        .count_of(&id(what))
}

#[test]
fn a_material_that_is_discovered_is_in_every_players_hotbar_drawn_from_its_id() {
    let mut scene = Scene::new();
    let (mut player, _) = above_the_ground(&mut scene.rig, None);
    let mut onlooker = scene.rig.join([20.5, 110.0, 20.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player, &mut onlooker]);
    let before = scene.rig.content.package_data().blocks.len();

    let (reply, made) = discover(&mut scene, &mut [&mut player, &mut onlooker], FIRST);
    assert!(
        reply.starts_with(&format!("you discovered {FIRST}")),
        "{reply}"
    );
    assert_eq!(made, 1);

    let number = raw_in(&scene.rig.content, FIRST);
    assert_eq!(number as usize, before, "it takes the next number");
    let mut late = scene.rig.join([24.5, 110.0, 24.5], 0.0, 0.0);
    for _ in 0..3 {
        scene
            .rig
            .settle(&mut [&mut player, &mut onlooker, &mut late]);
    }
    // The server draws nothing: its block has no picture and a colour that is not the material's.
    let served = scene.rig.content.package_data();
    let block = served.blocks[number as usize].1.as_ref().unwrap();
    assert_eq!((block.texture(), block.pictures()), (None, None));
    assert_eq!(block.color, [0.5; 3]);
    for client in [&player, &onlooker, &late] {
        let package = client.package();
        assert_drawn(package, FIRST);
        assert_eq!(package.blocks_with(&PLACEABLE).last(), Some(&id(FIRST)));
        assert_eq!(
            client.block_table().color(number),
            package.blocks[number as usize].1.as_ref().unwrap().color
        );
        assert_eq!(
            client.pack_check(),
            &PackCheck::Agrees,
            "a material is not a thing the packs fail to make"
        );
    }
}

#[test]
fn a_material_is_put_down_and_seen_by_everyone_and_discovering_it_again_makes_no_second_one() {
    let mut scene = Scene::new();
    let (mut player, at) = above_the_ground(&mut scene.rig, None);
    let mut onlooker = scene.rig.join([20.5, 110.0, 20.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player, &mut onlooker]);
    discover(&mut scene, &mut [&mut player, &mut onlooker], FIRST);
    discover(&mut scene, &mut [&mut player, &mut onlooker], SECOND);

    request_block(&mut player, at, FIRST);
    scene.rig.settle(&mut [&mut player, &mut onlooker]);
    let number = raw_in(&scene.rig.content, FIRST);
    for client in [&player, &onlooker] {
        assert_eq!(client.mesher().material_at(at), Some(number));
        assert_drawn(client.package(), FIRST);
        assert_drawn(client.package(), SECOND);
    }

    let before = scene.rig.content.package_data();
    let version = scene.package.version();
    let (reply, made) = discover(&mut scene, &mut [&mut player, &mut onlooker], FIRST);
    assert_eq!(made, 0);
    // It was made after the server's list of items, so it cannot be carried yet.
    assert!(reply.contains("is in your hotbar already"), "{reply}");
    assert_eq!(scene.rig.content.package_data(), before);
    assert_eq!(scene.package.version(), version);
}

#[test]
fn what_is_not_an_id_is_answered_with_what_one_looks_like_and_nothing_is_made() {
    let mut scene = Scene::new();
    let (mut player, _) = above_the_ground(&mut scene.rig, None);
    let before = scene.rig.content.package_data();
    for (typed, said) in [
        ("", "no id was given"),
        ("stone", "stone has no namespace"),
        (
            "voxunami_cave:m12",
            "2 hexadecimal digits follow the m, not 32",
        ),
        ("one two", "an id is one word"),
        (
            "other_pack:m000000000000000000000000000000a1",
            "no material generator",
        ),
    ] {
        let (reply, made) = discover(&mut scene, &mut [&mut player], typed);
        assert!(reply.contains(said), "{typed:?}: {reply}");
        assert!(reply.contains(EXAMPLE), "{typed:?}: {reply}");
        assert_eq!(made, 0);
    }
    for (typed, said) in [
        ("base_blocks:air", "is not a block that can be held"),
        ("voxunami_cave:dev_command_seat", "of creative mode only"),
    ] {
        let (reply, made) = discover(&mut scene, &mut [&mut player], typed);
        assert!(reply.contains(said), "{typed:?}: {reply}");
        assert_eq!(made, 0);
    }
    assert_eq!(scene.rig.content.package_data(), before);
    // The example of the hint works as it says.
    let (reply, made) = discover(&mut scene, &mut [&mut player], EXAMPLE);
    assert_eq!(made, 1, "{reply}");
}

#[test]
fn a_block_that_is_there_is_mined_which_in_survival_gives_it_and_in_creative_gives_nothing() {
    let mut scene = Scene::new();
    let (mut player, _) = above_the_ground(&mut scene.rig, None);
    let (reply, _) = discover(&mut scene, &mut [&mut player], "base_blocks:stone");
    assert!(reply.starts_with("you mined base_blocks:stone"), "{reply}");
    assert_eq!(carried(&scene.rig, "base_blocks:stone"), 0);

    player.send_command("/gamemode survival");
    scene.rig.settle(&mut [&mut player]);
    discover(&mut scene, &mut [&mut player], "base_blocks:stone");
    assert_eq!(carried(&scene.rig, "base_blocks:stone"), 1);
    discover(&mut scene, &mut [&mut player], "base_blocks:stone");
    assert_eq!(carried(&scene.rig, "base_blocks:stone"), 2);
}

#[test]
fn a_world_that_is_saved_has_its_materials_when_opened_again_and_then_they_can_be_carried() {
    let directory =
        std::env::temp_dir().join(format!("voxunami_cave_materials_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("world.vox");
    let mut scene = Scene::new();
    let (mut player, at) = above_the_ground(&mut scene.rig, None);
    discover(&mut scene, &mut [&mut player], FIRST);
    request_block(&mut player, at, FIRST);
    scene.rig.settle(&mut [&mut player]);
    let number = raw_in(&scene.rig.content, FIRST);
    drop(player);
    let Scene { rig, .. } = scene;
    let Rig {
        content, server, ..
    } = rig;
    let mut world = server.into_world();
    save_world(&content, &mut world, &path).unwrap();
    // A material made by the command has no origin, so there is nothing secret to keep.
    assert!(!world_storage::private_file_beside(&path).exists());

    let mut content = CaveContent::new();
    let world = open_world(&mut content, Some(&path), SEED).unwrap();
    let data = content.package_data();
    assert_eq!(raw_in(&content, FIRST), number);
    assert!(
        data.blocks[number as usize].1.is_some(),
        "it is defined again"
    );
    let mut rig = Rig::with_world(content, world);
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.camera = camera_at([16.5, f64::from(at.y() as i32) + 2.0, 16.5], 0.0, 0.0);
    common::PlayerExt::teleport_to_camera(&mut player);
    rig.settle(&mut [&mut player]);
    assert_eq!(player.mesher().material_at(at), Some(number));
    assert_drawn(player.package(), FIRST);
    // The server's list of items was made with it, so in survival it is picked up.
    player.send_command("/gamemode survival");
    player.take_command_replies();
    player.send_command(&format!("/dev_discover_material {FIRST}"));
    rig.settle(&mut [&mut player]);
    let reply = player.take_command_replies().join(" | ");
    assert!(reply.contains(&format!("you mined {FIRST}")), "{reply}");
    assert_eq!(carried(&rig, FIRST), 1);
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn reading_the_packs_again_leaves_the_materials_there_are() {
    let mut scene = Scene::new();
    let (mut player, at) = above_the_ground(&mut scene.rig, None);
    discover(&mut scene, &mut [&mut player], FIRST);
    request_block(&mut player, at, FIRST);
    scene.rig.settle(&mut [&mut player]);
    let number = raw_in(&scene.rig.content, FIRST);

    let marble = RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "my_pack".to_owned(),
        manifest: r#"{ "id": "my_pack", "depends_on": ["base_blocks"] }"#.to_owned(),
        blocks: vec![RawFile {
            name: "marble".to_owned(),
            text: r#"{ "color": [0.9, 0.9, 0.95] }"#.to_owned(),
        }],
        patches: Vec::new(),
        bodies: Vec::new(),
    };
    for packs in [vec![marble], Vec::new()] {
        let Scene { rig, package, .. } = &mut scene;
        game_shell::reload_packs(
            &mut rig.content,
            &packs,
            Vec::new(),
            package,
            &mut rig.server,
        )
        .unwrap();
        scene.rig.settle(&mut [&mut player]);
        assert_eq!(raw_in(&scene.rig.content, FIRST), number);
        assert!(
            scene.rig.content.package_data().blocks[number as usize]
                .1
                .is_some()
        );
        assert_drawn(player.package(), FIRST);
        assert_eq!(player.mesher().material_at(at), Some(number));
    }
}

#[test]
fn a_recording_of_a_discovery_replays_with_the_same_picture() {
    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_materials_replay_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("session.voxreplay");
    let mut scene = Scene::new();
    let recorded: Box<dyn Connection> =
        record_connection(scene.rig.connector.connect().unwrap(), &path).unwrap();
    let (mut player, at) = above_the_ground(&mut scene.rig, Some(recorded));
    discover(&mut scene, &mut [&mut player], FIRST);
    request_block(&mut player, at, FIRST);
    scene.rig.settle(&mut [&mut player]);
    let live = player.package().clone();
    drop(player);

    let connection: Box<dyn Connection> = Box::new(open_recording(&path).unwrap());
    let mut replay = Session::<_, Cave>::connect(
        connection,
        &Identity::generate(),
        "player",
        Mode::Replaying,
        VIEW_RADIUS,
        camera_at([0.0; 3], 0.0, 0.0),
        || {},
    )
    .unwrap();
    while replay.advance_one_tick().is_ok() {}
    replay.settle(|| {}).unwrap();
    assert_eq!(replay.package(), &live);
    assert_drawn(replay.package(), FIRST);
    assert_eq!(
        replay.mesher().material_at(at),
        Some(raw_in(&scene.rig.content, FIRST))
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn the_host_of_a_running_server_makes_a_discovered_material() {
    use std::time::{Duration, Instant};

    use game_shell::host::{HostSettings, ServerThread};

    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let host =
        ServerThread::<Cave>::start(content, world, HostSettings::local(VIEW_RADIUS)).unwrap();
    let connection = host.connect().unwrap();
    let mut player = Session::<_, Cave>::connect(
        Box::new(connection) as Box<dyn Connection>,
        &Identity::from_secret([63; 32]),
        "player",
        Mode::Playing,
        VIEW_RADIUS,
        camera_at([16.5, 110.0, 16.5], 0.0, 0.0),
        || std::thread::sleep(Duration::from_millis(1)),
    )
    .unwrap();
    player.send_command(&format!("/dev_discover_material {FIRST}"));
    let deadline = Instant::now() + Duration::from_secs(30);
    while player.package().raw_of(&id(FIRST)).is_none() {
        player.advance().unwrap();
        assert!(
            Instant::now() < deadline,
            "gave up waiting for the material"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_drawn(player.package(), FIRST);
    player.say_goodbye();
    drop(player);
    let (_world, content) = host.stop().unwrap();
    assert!(
        content
            .registries()
            .iter()
            .any(|(_, registry)| registry.raw_id_of(&id(FIRST)).is_some())
    );
}

/// Asks for a material and has the host make it, then returns what the renderer was told when the player took the new package in.
fn updates_of_discovering(
    scene: &mut Scene,
    player: &mut Player,
    material: &str,
) -> Vec<MeshUpdate> {
    player.send_command(&format!("/dev_discover_material {material}"));
    scene.rig.settle(&mut [player]);
    assert!(!player.take_package_replaced(), "nothing is made yet");
    assert_eq!(host_between_ticks(scene), 1);
    let updates = updates_of_settling(scene, player);
    assert!(
        player.take_package_replaced(),
        "the palette is to be made again"
    );
    updates
}

/// The meshes of the bricks of the terrain a renderer holds, as the updates said.
#[derive(Debug, Default, PartialEq)]
struct Bricks(BTreeMap<BrickCoordinate, PackedBrickMesh>);

impl Bricks {
    fn apply(&mut self, updates: &[MeshUpdate]) {
        for update in updates {
            match update {
                MeshUpdate::Upload { coordinate, mesh } if !mesh.is_empty() => {
                    self.0.insert(*coordinate, mesh.clone());
                }
                MeshUpdate::Upload { coordinate, .. } | MeshUpdate::Remove(coordinate) => {
                    self.0.remove(coordinate);
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_discovery_leaves_the_meshes_there_are_and_a_block_of_the_material_is_drawn_with_its_picture() {
    let mut scene = Scene::new();
    let (mut player, at) = above_the_ground(&mut scene.rig, None);

    for material in [FIRST, SECOND] {
        let updates = updates_of_discovering(&mut scene, &mut player, material);
        assert_eq!(
            pictures_made_or_taken_down(&updates),
            Vec::<&MeshUpdate>::new(),
            "{material}: every mesh stays as it is"
        );
    }

    // A block of each on the ground, two apart: the brick is meshed again, with the picture of each on its faces.
    request_block(&mut player, at, FIRST);
    let beside = VoxelCoordinate::new(at.x() + 2, ground_height(&player, 18, 16) + 1, at.z());
    assert_eq!(beside.split().0, at.split().0, "in the same brick");
    request_block(&mut player, beside, SECOND);
    let updates = updates_of_settling(&mut scene, &mut player);
    let mut held = Bricks::default();
    held.apply(&updates);
    let brick = at.split().0;
    for material in [FIRST, SECOND] {
        let number = raw_in(&scene.rig.content, material);
        let faces = faces_drawn_with_the_picture_of(&player, &held.0[&brick], number);
        assert!(faces > 0, "{material}");
    }

    // A player who comes after has the same mesh of it, material numbers and all: the numbers do not depend on when a block came.
    let mut late = scene
        .rig
        .join([16.5, f64::from(at.y() as i32) + 2.0, 16.5], 0.0, 0.0);
    let mut joined = Bricks::default();
    let updates = updates_of_settling(&mut scene, &mut late);
    joined.apply(&updates);
    assert_eq!(joined.0[&brick], held.0[&brick]);
    assert_eq!(late.block_table().palette(), player.block_table().palette());
    assert_eq!(
        late.block_table().palette_pictures(),
        player.block_table().palette_pictures()
    );
}

#[test]
fn a_reload_that_changes_how_a_block_is_drawn_makes_the_meshes_again() {
    let mut scene = Scene::new();
    let (mut player, _) = above_the_ground(&mut scene.rig, None);
    let glassy = RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "my_pack".to_owned(),
        manifest: r#"{ "id": "my_pack", "depends_on": ["base_blocks"] }"#.to_owned(),
        blocks: Vec::new(),
        patches: vec![RawFile {
            name: "dirt".to_owned(),
            text: r#"{ "target": "base_blocks:dirt", "operations": [
                { "op": "set", "path": "sight_through", "value": true } ] }"#
                .to_owned(),
        }],
        bodies: Vec::new(),
    };
    let Scene { rig, package, .. } = &mut scene;
    game_shell::reload_packs(
        &mut rig.content,
        &[glassy],
        Vec::new(),
        package,
        &mut rig.server,
    )
    .unwrap();
    let updates = updates_of_settling(&mut scene, &mut player);
    let removed = updates
        .iter()
        .filter(|update| matches!(update, MeshUpdate::Remove(_)))
        .count();
    assert!(removed > 0, "{updates:?}");
}

#[test]
fn a_discovery_in_space_leaves_the_coarse_nodes_and_they_draw_the_material_in_the_average_of_its_picture()
 {
    let mut scene = Scene::in_a_new_world();
    let mut player = scene
        .rig
        .join_walking(Cave::default_camera().position, 0.0, 0.0);
    player.enable_level_detail();
    scene.rig.settle(&mut [&mut player]);
    // At the narrowest part of the river: the thread is in nodes of the finest levels, and nothing moves there.
    say(
        &mut scene,
        &mut player,
        "/tp base_blocks:great_river_narrowest",
    );
    let updates = common::view_after(&mut scene, &mut player);
    assert!(player.draws_coarse_terrain());
    assert!(
        updates.iter().any(
            |update| matches!(update, MeshUpdate::UploadCoarse { mesh, .. } if !mesh.is_empty())
        )
    );
    // (A player who flies stays where they are while the material is made.)
    say(&mut scene, &mut player, "/fly");
    updates_of_settling(&mut scene, &mut player);

    let updates = updates_of_discovering(&mut scene, &mut player, FIRST);
    assert_eq!(
        pictures_made_or_taken_down(&updates),
        Vec::<&MeshUpdate>::new()
    );
    assert!(player.draws_coarse_terrain());
    // A coarse node draws a cell in the colour at its block's number.
    let number = raw_in(&scene.rig.content, FIRST);
    let tile = look::Look::of(&id(FIRST)).picture();
    assert_eq!(
        Some(player.block_table().palette()[number as usize]),
        data_packs::average_color(&[(&tile, 1)])
    );
}

#[test]
fn a_recording_across_a_discovery_replays_the_meshes_that_were_live() {
    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_materials_meshes_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("session.voxreplay");
    let mut scene = Scene::new();
    let recorded: Box<dyn Connection> =
        record_connection(scene.rig.connector.connect().unwrap(), &path).unwrap();
    let mut player = scene.rig.join_with(recorded, [16.5, 110.0, 16.5], 0.0, 0.0);
    let mut live = Bricks::default();
    live.apply(&updates_of_settling(&mut scene, &mut player));
    player.camera = above_ground(&player, 16, 16, 2.0);
    player.teleport_to_camera();
    live.apply(&updates_of_settling(&mut scene, &mut player));
    let at = VoxelCoordinate::new(16, ground_height(&player, 16, 16) + 1, 16);
    live.apply(&updates_of_discovering(&mut scene, &mut player, FIRST));
    request_block(&mut player, at, FIRST);
    live.apply(&updates_of_settling(&mut scene, &mut player));
    let number = raw_in(&scene.rig.content, FIRST);
    let brick = at.split().0;
    assert!(faces_drawn_with_the_picture_of(&player, &live.0[&brick], number) > 0);
    let table = (
        player.block_table().palette(),
        player.block_table().palette_pictures(),
    );
    drop(player);

    // The replay draws after every tick, so that it has meshes when the package is replaced.
    let connection: Box<dyn Connection> = Box::new(open_recording(&path).unwrap());
    let mut replay = Session::<_, Cave>::connect(
        connection,
        &Identity::generate(),
        "player",
        Mode::Replaying,
        VIEW_RADIUS,
        camera_at([0.0; 3], 0.0, 0.0),
        || {},
    )
    .unwrap();
    let mut replayed = Bricks::default();
    let mut replaced = 0;
    while replay.advance_one_tick().is_ok() {
        let had = replayed.0.len();
        let updates = replay.settle(|| {}).unwrap();
        if replay.take_package_replaced() {
            replaced += 1;
            assert!(had > 0, "there were meshes to keep");
            assert!(
                !updates
                    .iter()
                    .any(|update| matches!(update, MeshUpdate::Remove(_))),
                "none is taken down"
            );
        }
        replayed.apply(&updates);
    }
    assert_eq!(replaced, 1);
    assert_eq!(
        (
            replay.block_table().palette(),
            replay.block_table().palette_pictures()
        ),
        table
    );
    assert_eq!(replayed.0[&brick], live.0[&brick]);
    for (coordinate, mesh) in &replayed.0 {
        assert_eq!(live.0.get(coordinate), Some(mesh), "{coordinate:?}");
    }
    std::fs::remove_dir_all(&directory).unwrap();
}
