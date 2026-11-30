//! The private file beside a world: the secrets its materials are made with and the record of those that were taken
//! (`docs/specs/procedural-materials-spec.md`, section 5).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use namespaced_id::NamespacedId;
use secret_derivation::WorldSecret;
use world_storage::container::{read_container, write_container};
use world_storage::test_support::{ALL_PLUGINS, Game};
use world_storage::{
    GeneratorVersion, MaterialGenerator, MaterialOrigin, MemoryShipFiles, PrivateFileError,
    PrivateWorld, SaveError, Section, WorldData, WorldSave, private_file_beside,
};

const FIRST: [u8; 32] = [11; 32];
const SECOND: [u8; 32] = [22; 32];

fn named(text: &str) -> NamespacedId {
    text.parse().expect("a valid identifier")
}

/// A planet whose name appears nowhere else in a world, so that finding it in a file means a record is there.
fn hidden_planet() -> NamespacedId {
    named("canary_cave:hidden_planet")
}

fn generator(patch: u32) -> MaterialGenerator {
    MaterialGenerator {
        name: named("rocks:granites"),
        version: GeneratorVersion {
            major: 1,
            minor: 2,
            patch,
        },
    }
}

fn origin(slot: u32) -> MaterialOrigin {
    MaterialOrigin {
        planet: hidden_planet(),
        slot,
    }
}

fn traits() -> BTreeMap<NamespacedId, i64> {
    BTreeMap::from([
        (named("canary_cave:sedimentary"), 1),
        (named("canary_cave:depth"), -300),
    ])
}

fn game() -> Game {
    Game::new(&ALL_PLUGINS)
}

/// A world with a secret, a pinned planet and the material of slot 3 recorded.
fn world_with_materials(game: &Game) -> WorldData {
    let mut world = game.new_world();
    let private = world
        .private_world_or_start(|| WorldSecret::from_bytes(FIRST))
        .unwrap();
    private.pin_generator(&hidden_planet(), &generator(0));
    private.record(&origin(3), &traits()).unwrap();
    world
}

fn private(world: &WorldData) -> &PrivateWorld {
    world.private_world().expect("the world holds its secrets")
}

fn id_at(world: &WorldData, slot: u32) -> NamespacedId {
    private(world).material(&origin(slot)).unwrap().0
}

fn saved(game: &Game, world: &mut WorldData) -> WorldSave {
    game.save_with_ships(world)
}

fn private_bytes(save: &WorldSave) -> Vec<u8> {
    save.private_file
        .as_ref()
        .expect("a world with materials saves a private file")
        .bytes()
        .to_vec()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn has_fingerprint_section(world_file: &[u8]) -> bool {
    read_container(world_file)
        .unwrap()
        .iter()
        .any(|section| section.identifier == named("engine:secret_fingerprints"))
}

fn scratch_directory() -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let directory = std::env::temp_dir().join(format!(
        "voxunami_private_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn write(save: &WorldSave, world_file: &Path) -> std::io::Result<()> {
    save.write(world_file, &mut MemoryShipFiles::new())
}

#[test]
fn a_planet_whose_generator_was_never_pinned_has_no_materials() {
    let game = game();
    let mut world = game.new_world();
    let private = world
        .private_world_or_start(|| WorldSecret::from_bytes(FIRST))
        .unwrap();

    assert!(private.material(&origin(0)).is_none());
    assert!(private.record(&origin(0), &traits()).is_none());
    assert!(private.generator_of(&hidden_planet()).is_none());
}

#[test]
fn a_planet_keeps_the_generator_version_that_was_pinned_first() {
    let game = game();
    let mut world = game.new_world();
    let private = world
        .private_world_or_start(|| WorldSecret::from_bytes(FIRST))
        .unwrap();

    assert_eq!(
        *private.pin_generator(&hidden_planet(), &generator(0)),
        generator(0)
    );
    assert_eq!(
        *private.pin_generator(&hidden_planet(), &generator(9)),
        generator(0)
    );
    assert_eq!(private.generator_of(&hidden_planet()), Some(&generator(0)));
}

#[test]
fn a_material_is_the_one_its_secret_planet_and_slot_derive() {
    let world = world_with_materials(&game());
    let keys = WorldSecret::from_bytes(FIRST).material_keys();
    let density = named("engine:density");

    for slot in [3, 4] {
        let (id, draws) = private(&world).material(&origin(slot)).unwrap();
        assert_eq!(
            id,
            keys.material_id(&generator(0).name, &hidden_planet(), slot)
        );
        assert_eq!(
            draws.property(&density),
            keys.material_draws(&id).property(&density)
        );
    }
}

#[test]
fn a_record_says_where_a_material_came_from_and_is_not_rewritten() {
    let game = game();
    let mut world = world_with_materials(&game);
    let id = id_at(&world, 3);

    // Recording it again, with other traits, changes nothing.
    let again = world
        .private_world_or_start(|| unreachable!("it has a secret"))
        .unwrap()
        .record(&origin(3), &BTreeMap::new());

    assert_eq!(again, Some(id.clone()));
    let record = private(&world).record_of(&id).unwrap();
    assert_eq!(record.origin, origin(3));
    assert_eq!(record.generator, generator(0));
    assert_eq!(record.terrain_traits, traits());
    assert_eq!(record.secret, 0);
    assert!(private(&world).record_of(&id_at(&world, 4)).is_none());
}

#[test]
fn after_the_secret_changes_what_was_recorded_stays_and_the_rest_changes() {
    let game = game();
    let mut world = world_with_materials(&game);
    let (recorded, unrecorded) = (id_at(&world, 3), id_at(&world, 4));
    let density = named("engine:density");
    let draw = |world: &WorldData, slot| {
        private(world)
            .material(&origin(slot))
            .unwrap()
            .1
            .property(&density)
    };
    let (recorded_draw, unrecorded_draw) = (draw(&world, 3), draw(&world, 4));

    world
        .private_world_or_start(|| unreachable!("it has a secret"))
        .unwrap()
        .change_secret(WorldSecret::from_bytes(SECOND));

    assert_eq!(id_at(&world, 3), recorded);
    assert_eq!(draw(&world, 3), recorded_draw);
    assert_eq!(
        private(&world)
            .draws_of(&recorded)
            .unwrap()
            .property(&density),
        recorded_draw
    );
    assert_ne!(id_at(&world, 4), unrecorded);
    assert_ne!(draw(&world, 4), unrecorded_draw);
    // What is recorded now is made with the new secret.
    let private = world
        .private_world_or_start(|| unreachable!("it has a secret"))
        .unwrap();
    let later = private.record(&origin(4), &traits()).unwrap();
    assert_eq!(private.record_of(&later).unwrap().secret, 1);
}

#[test]
fn a_world_that_never_had_materials_writes_neither_a_fingerprint_nor_a_private_file() {
    let game = game();
    let mut world = game.new_world();

    let save = saved(&game, &mut world);

    assert!(save.private_file.is_none());
    assert!(!has_fingerprint_section(&save.world));
}

#[test]
fn a_world_file_holds_a_fingerprint_and_neither_the_secret_nor_a_record() {
    let game = game();
    let mut world = world_with_materials(&game);

    let save = saved(&game, &mut world);
    let private_file = private_bytes(&save);

    assert!(has_fingerprint_section(&save.world));
    // The search can find them: the private file has both.
    assert!(contains(&private_file, &FIRST));
    assert!(contains(&private_file, b"canary_cave:hidden_planet"));
    assert!(!contains(&save.world, &FIRST));
    assert!(!contains(&save.world, b"canary_cave"));
}

#[test]
fn what_a_client_is_told_of_the_world_has_no_fingerprint_and_nothing_private() {
    let game = game();
    let world = world_with_materials(&game);

    let description = world.describe(&game.registries()).unwrap();

    assert!(!has_fingerprint_section(&description));
    assert!(!contains(&description, &FIRST));
    assert!(!contains(&description, b"canary_cave"));
}

#[test]
fn a_world_with_materials_is_not_saved_as_a_world_file_alone() {
    let game = game();
    let world = world_with_materials(&game);

    assert!(matches!(
        world.save(&game.registries()),
        Err(SaveError::PrivateFileNeeded)
    ));
}

#[test]
fn a_saved_world_and_its_private_file_read_back_to_the_same_materials() {
    let mut game = game();
    let mut world = world_with_materials(&game);
    world
        .private_world_or_start(|| unreachable!("it has a secret"))
        .unwrap()
        .change_secret(WorldSecret::from_bytes(SECOND));
    world
        .private_world_or_start(|| unreachable!("it has a secret"))
        .unwrap()
        .record(&origin(7), &BTreeMap::new())
        .unwrap();
    let save = saved(&game, &mut world);

    let (mut loaded, _) = game.load(&save.world).unwrap();
    loaded
        .open_private_file(Some(&private_bytes(&save)))
        .unwrap();

    for slot in [3, 4, 7] {
        assert_eq!(id_at(&loaded, slot), id_at(&world, slot));
    }
    let recorded = id_at(&world, 3);
    assert_eq!(
        private(&loaded).record_of(&recorded),
        private(&world).record_of(&recorded)
    );
    assert_eq!(
        private(&loaded).generator_of(&hidden_planet()),
        Some(&generator(0))
    );
    let again = saved(&game, &mut loaded);
    assert_eq!(private_bytes(&again), private_bytes(&save));
}

#[test]
fn the_order_things_were_recorded_in_does_not_change_the_private_file() {
    let game = game();
    let bytes = |slots: [u32; 3]| {
        let mut world = game.new_world();
        let private = world
            .private_world_or_start(|| WorldSecret::from_bytes(FIRST))
            .unwrap();
        private.pin_generator(&hidden_planet(), &generator(0));
        for slot in slots {
            private.record(&origin(slot), &traits()).unwrap();
        }
        private_bytes(&saved(&game, &mut world))
    };

    assert_eq!(bytes([1, 2, 3]), bytes([3, 1, 2]));
}

/// A world file with materials, and its private file.
fn files(game: &Game) -> (Vec<u8>, Vec<u8>) {
    let mut world = world_with_materials(game);
    let save = saved(game, &mut world);
    let private = private_bytes(&save);
    (save.world, private)
}

fn another_worlds_private_file(game: &Game) -> Vec<u8> {
    let mut world = game.new_world();
    world
        .private_world_or_start(|| WorldSecret::from_bytes(SECOND))
        .unwrap();
    private_bytes(&saved(game, &mut world))
}

#[test]
fn a_private_file_that_is_missing_is_noticed() {
    let mut game = game();
    let (world_file, _) = files(&game);
    let (mut world, _) = game.load(&world_file).unwrap();

    assert!(matches!(
        world.open_private_file(None),
        Err(PrivateFileError::Missing)
    ));
}

#[test]
fn a_private_file_of_another_world_is_noticed() {
    let mut game = game();
    let (world_file, _) = files(&game);
    let other = another_worlds_private_file(&game);
    let (mut world, _) = game.load(&world_file).unwrap();

    assert!(matches!(
        world.open_private_file(Some(&other)),
        Err(PrivateFileError::OfAnotherWorld)
    ));
    assert!(world.private_world().is_none());
}

#[test]
fn a_private_file_beside_a_world_that_never_had_materials_is_not_taken() {
    let mut game = game();
    let (_, private_file) = files(&game);
    let plain = saved(&game, &mut game.new_world()).world;
    let (mut world, _) = game.load(&plain).unwrap();

    assert!(matches!(
        world.open_private_file(Some(&private_file)),
        Err(PrivateFileError::OfAnotherWorld)
    ));
    assert!(world.open_private_file(None).is_ok());
}

#[test]
fn a_private_file_older_than_its_world_is_noticed_and_a_newer_one_is_taken() {
    let mut game = game();
    let mut world = world_with_materials(&game);
    let before = saved(&game, &mut world);
    world
        .private_world_or_start(|| unreachable!("it has a secret"))
        .unwrap()
        .change_secret(WorldSecret::from_bytes(SECOND));
    let after = saved(&game, &mut world);

    // The world file after the change, with the private file from before it: a secret is missing.
    let (mut loaded, _) = game.load(&after.world).unwrap();
    assert!(matches!(
        loaded.open_private_file(Some(&private_bytes(&before))),
        Err(PrivateFileError::OlderThanTheWorld)
    ));
    // The other way round is what a save that stopped between the two files leaves.
    let (mut loaded, _) = game.load(&before.world).unwrap();
    loaded
        .open_private_file(Some(&private_bytes(&after)))
        .unwrap();
    assert_eq!(id_at(&loaded, 3), id_at(&world, 3));
}

#[test]
fn a_world_whose_private_file_was_not_opened_keeps_its_fingerprint_and_makes_nothing() {
    let mut game = game();
    let (world_file, _) = files(&game);

    for told_to_run_without in [false, true] {
        let (mut world, _) = game.load(&world_file).unwrap();
        if told_to_run_without {
            world.run_without_private_file();
        }
        assert!(world.private_world().is_none());
        assert!(
            world
                .private_world_or_start(|| unreachable!("no secret takes the old one's place"))
                .is_err()
        );
        let save = saved(&game, &mut world);
        assert!(save.private_file.is_none());
        assert_eq!(save.world, world_file);
    }
}

#[test]
fn a_world_told_to_run_without_makes_no_secret_even_if_it_never_had_one() {
    let game = game();
    let mut world = game.new_world();

    world.run_without_private_file();

    assert!(
        world
            .private_world_or_start(|| unreachable!("it was told to run without"))
            .is_err()
    );
    let save = saved(&game, &mut world);
    assert!(save.private_file.is_none() && !has_fingerprint_section(&save.world));
}

/// Opens the private file with one section's payload changed (and its checksum right).
fn open_changed(
    game: &mut Game,
    section: &str,
    change: impl FnOnce(&mut Vec<u8>),
) -> Result<(), PrivateFileError> {
    let (world_file, private_file) = files(game);
    let mut sections = read_container(&private_file).unwrap();
    let found = sections
        .iter_mut()
        .find(|found| found.identifier == named(section))
        .unwrap_or_else(|| panic!("the private file has {section}"));
    change(&mut found.payload);
    let (mut world, _) = game.load(&world_file).unwrap();
    world.open_private_file(Some(&write_container(&sections)))
}

#[test]
fn a_private_file_that_does_not_agree_with_itself_is_refused() {
    let mut game = game();
    let unreadable = |result: Result<(), PrivateFileError>| {
        assert!(
            matches!(result, Err(PrivateFileError::Unreadable(_))),
            "{result:?}"
        );
    };

    // A record whose id is not what its secret, planet and slot give: the last digit of the id is another.
    unreadable(open_changed(
        &mut game,
        "engine:material_records",
        |payload| {
            let name = payload
                .windows(7)
                .position(|window| window == b"rocks:m")
                .unwrap();
            let last_digit = name + 7 + 31;
            payload[last_digit] = if payload[last_digit] == b'0' {
                b'1'
            } else {
                b'0'
            };
        },
    ));
    // A secret that is not there: the number of the record's secret, which comes just before its traits.
    unreadable(open_changed(
        &mut game,
        "engine:material_records",
        |payload| {
            let first_trait = payload
                .windows(17)
                .position(|window| window == b"canary_cave:depth")
                .unwrap();
            // Before the first trait's name: the secret's number, the count of traits, the name's length.
            assert_eq!(payload[first_trait - 3..first_trait], [0, 2, 17]);
            payload[first_trait - 3] = 5;
        },
    ));
    // No secret at all.
    unreadable(open_changed(&mut game, "engine:secrets", |payload| {
        *payload = vec![0];
    }));
}

#[test]
fn a_damaged_or_cut_private_file_is_refused() {
    let mut game = game();
    let (world_file, private_file) = files(&game);
    let (mut world, _) = game.load(&world_file).unwrap();

    for position in 0..private_file.len() {
        let mut damaged = private_file.clone();
        damaged[position] ^= 0x41;
        assert!(
            world.open_private_file(Some(&damaged)).is_err(),
            "byte {position}"
        );
        assert!(
            world
                .open_private_file(Some(&private_file[..position]))
                .is_err(),
            "cut at {position}"
        );
    }
}

#[test]
fn a_private_file_with_a_section_nobody_knows_is_refused() {
    let mut game = game();
    let (world_file, private_file) = files(&game);
    let mut sections = read_container(&private_file).unwrap();
    sections.push(Section {
        identifier: named("engine:from_a_later_program"),
        version: 1,
        payload: vec![1],
    });
    let (mut world, _) = game.load(&world_file).unwrap();

    assert!(matches!(
        world.open_private_file(Some(&write_container(&sections))),
        Err(PrivateFileError::Unreadable(_))
    ));
}

#[test]
fn the_private_file_is_written_beside_the_world_file_and_before_it() {
    let game = game();
    let mut world = world_with_materials(&game);
    let save = saved(&game, &mut world);
    let directory = scratch_directory();
    let world_file = directory.join("cave.vox");
    assert_eq!(
        private_file_beside(&world_file),
        directory.join("cave.vox.private")
    );

    // The world file cannot be written (a folder is in its place): the private file is there all the same.
    fs::create_dir(&world_file).unwrap();
    assert!(write(&save, &world_file).is_err());
    assert_eq!(
        fs::read(private_file_beside(&world_file)).unwrap(),
        private_bytes(&save)
    );

    fs::remove_dir(&world_file).unwrap();
    write(&save, &world_file).unwrap();
    assert_eq!(fs::read(&world_file).unwrap(), save.world);

    // The private file cannot be written: no world file names materials that nothing records.
    let other = directory.join("other.vox");
    fs::create_dir(private_file_beside(&other)).unwrap();
    assert!(write(&save, &other).is_err());
    assert!(!other.exists());
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_private_file_that_is_not_this_worlds_is_never_written_over() {
    let game = game();
    let mut world = world_with_materials(&game);
    let save = saved(&game, &mut world);
    let directory = scratch_directory();
    for (name, there) in [
        ("another", another_worlds_private_file(&game)),
        ("damaged", b"not a private file".to_vec()),
    ] {
        let world_file = directory.join(name);
        fs::write(private_file_beside(&world_file), &there).unwrap();

        assert!(write(&save, &world_file).is_err(), "{name}");

        assert_eq!(
            fs::read(private_file_beside(&world_file)).unwrap(),
            there,
            "{name}"
        );
        assert!(!world_file.exists(), "{name}");
    }
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_save_with_a_private_part_cannot_be_written_without_it() {
    let game = game();
    let mut world = world_with_materials(&game);
    let save = saved(&game, &mut world);

    let mut wrote = false;
    let result = save.write_with(&mut MemoryShipFiles::new(), |_| {
        wrote = true;
        Ok(())
    });

    assert!(result.is_err() && !wrote);
}

#[cfg(unix)]
#[test]
fn only_its_owner_may_read_the_private_file() {
    use std::os::unix::fs::PermissionsExt;

    let game = game();
    let mut world = world_with_materials(&game);
    let save = saved(&game, &mut world);
    let directory = scratch_directory();
    let world_file = directory.join("cave.vox");
    // A scrap of an earlier save that stopped, which anyone could read, does not lend its mode.
    let scrap = directory.join("cave.vox.private.saving");
    fs::write(&scrap, b"scrap").unwrap();
    fs::set_permissions(&scrap, fs::Permissions::from_mode(0o644)).unwrap();

    write(&save, &world_file).unwrap();

    let mode = fs::metadata(private_file_beside(&world_file))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn nothing_private_is_shown_by_printing_a_world_or_its_save() {
    let game = game();
    let mut world = world_with_materials(&game);
    let save = saved(&game, &mut world);

    let shown = format!("{:?} {save:?} {:?}", private(&world), save.private_file);

    assert!(!shown.contains("canary_cave"), "{shown}");
    assert!(!shown.contains("11, 11, 11"), "{shown}");
}
