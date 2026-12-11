//! The private file of a world, in the game: when a world opens, and the search of everything a server sends and writes for the secret
//! (`docs/specs/procedural-materials-spec.md`, section 5).

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::{Rig, SEED, VIEW_RADIUS};
use game_shell::GameContent;
use game_shell::files::{
    PrivateFileUse, open_world, open_world_with, record_connection, save_world,
};
use game_shell::host::{Autosave, HostSettings, ServerThread};
use game_shell::options::ServeOptions;
use game_shell::serve::serve_until;
use namespaced_id::NamespacedId;
use secret_derivation::WorldSecret;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;
use world_storage::{
    DirectoryShipFiles, GeneratorVersion, MaterialGenerator, MaterialOrigin, ShipFiles, WorldData,
    private_file_beside,
};

/// A secret no other bytes of a world would be.
const SECRET: [u8; 32] = *b"canary-secret-canary-secret-0123";
/// A word that only the record of a material holds.
const RECORD_WORD: &str = "canary_record_word";

fn named(text: &str) -> NamespacedId {
    text.parse().expect("a valid identifier")
}

fn scratch_directory() -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_private_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

/// A new Cave world with a secret and one material of its planet recorded.
fn world_with_a_material(content: &CaveContent) -> WorldData {
    let mut world = content.new_world(SEED);
    let planet = named("voxunami_cave:planet");
    let private = world
        .private_world_or_start(|| WorldSecret::from_bytes(SECRET))
        .unwrap();
    private.pin_generator(
        &planet,
        &MaterialGenerator {
            name: named("rocks:granites"),
            version: GeneratorVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
        },
    );
    private
        .record(
            &MaterialOrigin { planet, slot: 0 },
            &BTreeMap::from([(named(&format!("rocks:{RECORD_WORD}")), 7)]),
        )
        .unwrap();
    world
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn open(path: &Path, private_file: PrivateFileUse) -> Result<WorldData, String> {
    open_world_with(
        &mut CaveContent::new(),
        Some(path),
        SEED,
        private_file,
        None,
    )
}

#[test]
fn a_world_with_materials_opens_with_its_private_file_and_not_without_it() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let content = CaveContent::new();
    let mut world = world_with_a_material(&content);
    save_world(&content, &mut world, &path).unwrap();
    let beside = private_file_beside(&path);

    let opened = open_world(&mut CaveContent::new(), Some(&path), SEED).unwrap();
    assert!(opened.private_world().is_some());

    let kept = directory.join("kept");
    fs::rename(&beside, &kept).unwrap();
    let refusal = open_world(&mut CaveContent::new(), Some(&path), SEED).unwrap_err();
    assert!(refusal.contains("cave.vox.private"), "{refusal}");
    assert!(refusal.contains("--without-private-file"), "{refusal}");

    // Told to run without it, the world opens, makes nothing, and is saved with no private file.
    let mut without = open(&path, PrivateFileUse::RunWithout).unwrap();
    assert!(without.private_world().is_none());
    assert!(
        without
            .private_world_or_start(WorldSecret::generate)
            .is_err()
    );
    let before = fs::read(&path).unwrap();
    save_world(&content, &mut without, &path).unwrap();
    assert!(!beside.exists());
    // (Its file still asks for the secret it had.)
    assert!(open_world(&mut CaveContent::new(), Some(&path), SEED).is_err());
    assert_eq!(fs::read(&path).unwrap().len(), before.len());

    // With the file back, it is as it was.
    fs::rename(&kept, &beside).unwrap();
    assert!(
        open_world(&mut CaveContent::new(), Some(&path), SEED)
            .unwrap()
            .private_world()
            .is_some()
    );
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_private_file_left_beside_a_world_that_has_no_materials_is_refused() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    fs::write(private_file_beside(&path), b"left over").unwrap();
    let content = CaveContent::new();

    // A new world at that path, and then a world there that never had materials.
    assert!(open_world(&mut CaveContent::new(), Some(&path), SEED).is_err());
    save_world(&content, &mut content.new_world(SEED), &path).unwrap();
    assert!(open_world(&mut CaveContent::new(), Some(&path), SEED).is_err());

    // Told to run without it, a world that never had materials starts none either: a save could not keep their secret.
    let mut without = open(&path, PrivateFileUse::RunWithout).unwrap();
    assert!(
        without
            .private_world_or_start(WorldSecret::generate)
            .is_err()
    );
    save_world(&content, &mut without, &path).unwrap();
    assert_eq!(fs::read(private_file_beside(&path)).unwrap(), b"left over");
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_dedicated_server_does_not_start_a_world_without_its_private_file() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let content = CaveContent::new();
    save_world(&content, &mut world_with_a_material(&content), &path).unwrap();
    fs::remove_file(private_file_beside(&path)).unwrap();
    let options = ServeOptions {
        listen: "127.0.0.1:0".to_owned(),
        seed: SEED,
        world_file: Some(path.clone()),
        without_private_file: false,
        material_seed: None,
        packs: None,
        watch: false,
        autosave_seconds: 3600.0,
        view_radius: VIEW_RADIUS,
        ships: server::ShipSettings::default(),
        roots_file: None,
        root_keys: Vec::new(),
        ops_file: None,
        rules_file: None,
    };
    let listener = game_shell::host::listen_on(&options.listen).unwrap();

    // (It is told to stop before it starts, so that a server that did start ends the test rather than hanging it.)
    let stop = std::sync::atomic::AtomicBool::new(true);
    let refusal = serve_until::<Cave>(&options, listener, &stop).unwrap_err();

    assert!(refusal.contains("--without-private-file"), "{refusal}");
    assert!(!private_file_beside(&path).exists());
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn an_autosave_writes_the_private_file() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let content = CaveContent::new();
    let world = world_with_a_material(&content);
    let mut settings = HostSettings::local(VIEW_RADIUS);
    settings
        .keep_world_and_lists(Some(path.clone()), None, None)
        .unwrap();
    settings.autosave = Some(Autosave {
        interval: Duration::from_millis(1),
    });

    let host = ServerThread::<Cave>::start(content, world, settings).unwrap();
    // (The world file is written last, so when it is there the save is whole.)
    let deadline = Instant::now() + Duration::from_secs(60);
    while !path.exists() {
        assert!(Instant::now() < deadline, "no autosave was written");
        std::thread::sleep(Duration::from_millis(10));
    }
    host.stop().unwrap();

    let private = fs::read(private_file_beside(&path)).unwrap();
    assert!(contains(&private, &SECRET));
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn nothing_sent_to_a_client_or_written_outside_the_private_file_holds_the_secret_or_a_record() {
    let directory = scratch_directory();
    let path = directory.join("cave.vox");
    let recording = directory.join("session.voxreplay");
    let content = CaveContent::new();
    let world = world_with_a_material(&content);

    // A player joins and is sent everything a join sends.
    let mut rig = Rig::with_world(content, world);
    let connection = record_connection(rig.connector.connect().unwrap(), &recording).unwrap();
    let mut player = rig.join_with(connection, [16.5, 110.0, 16.5], 0.0, -0.5);
    rig.settle(&mut [&mut player]);
    player.say_goodbye();
    rig.step();
    drop(player);
    let Rig {
        content, server, ..
    } = rig;
    let mut world = server.into_world();
    save_world(&content, &mut world, &path).unwrap();

    let private = fs::read(private_file_beside(&path)).unwrap();
    let sent = fs::read(&recording).unwrap();
    let mut written = vec![("the world file".to_owned(), fs::read(&path).unwrap())];
    let ships = DirectoryShipFiles::beside(&path);
    for name in ships.names().unwrap() {
        written.push((name.to_string(), ships.read(&name).unwrap()));
    }

    // The search finds what it is looking for where it is, and reads the recording and the ship files for what they are.
    assert!(contains(&private, &SECRET));
    assert!(contains(&private, RECORD_WORD.as_bytes()));
    assert!(contains(&sent, b"base_blocks:grass"));
    assert!(written.len() > 1, "the planet has a ship file");

    for (name, bytes) in written
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes))
        .chain([("what the client was sent", &sent)])
    {
        assert!(!contains(bytes, &SECRET), "{name} holds the secret");
        assert!(
            !contains(bytes, RECORD_WORD.as_bytes()),
            "{name} holds a record"
        );
    }
    fs::remove_dir_all(&directory).unwrap();
}
