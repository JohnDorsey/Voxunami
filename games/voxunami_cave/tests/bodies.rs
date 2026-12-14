//! Planets as data (Phase 40c): the planet of a new world is a body from Cave's own data and makes what `base_blocks:small_planet_v1` makes, a pack can put another
//! planet in the world with a file, and `check-pack` and `pack-schema` know the kind of file.

mod common;

use common::{SEED, Scene, player_pose, ship_id, tick_and_follow};
use game_shell::{GameContent, GameDefinition, RawFile, RawPack};
use namespaced_id::NamespacedId;
use voxel_space::{BrickBox, BrickCoordinate, GridPose, LevelIndex};
use voxunami_cave::aboard::in_voxels;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;
use voxunami_cave::generators::PlanetSettings;
use voxunami_cave::generators::{
    planet_with_materials_family_identifier, small_planet_generator_identifier,
};
use world_storage::GeneratorRecipe;

/// The bodies of the level of the solar system (`docs/specs/cosmos-spec.md`), which every new world has after the home planet and the bodies of the packs.
const SOLAR_SYSTEM: usize = 10;

fn id(text: &str) -> NamespacedId {
    text.parse().unwrap()
}

fn file(name: &str, text: &str) -> RawFile {
    RawFile {
        name: name.to_owned(),
        text: text.to_owned(),
    }
}

#[test]
fn the_planet_of_a_new_world_is_a_body_of_the_games_own_data_and_makes_the_small_planet_bit_for_bit()
 {
    let content = CaveContent::new();
    let names = content.body_names();
    assert_eq!(names.len(), 1 + SOLAR_SYSTEM);
    assert_eq!(names[0], id("voxunami_cave:planet"));
    assert!(
        names[1..]
            .iter()
            .all(|name| name.name().starts_with("cosmos_"))
    );
    let world = content.new_world(SEED);

    // A recipe of the family of planets with materials of their own, with the settings of the small planet, made for the seed of the world. (Its ground is the small
    // planet's until it is told which blocks its materials are, which a world made as this one is has not been.)
    assert_eq!(
        &world.generator_recipes()[..1],
        &[GeneratorRecipe {
            instance: id("voxunami_cave:planet"),
            family: planet_with_materials_family_identifier(),
            parameters: PlanetSettings::one_percent_of_earth(SEED).to_bytes(),
        }]
    );
    // And so the bricks of the small planet of the code (which worlds made before have): a few of the top, the side and the inside, and the coarse cells.
    let layout = std::sync::Arc::clone(world.main().overrides.layout());
    let generators = world.main().terrain.generators();
    let by_name = |name: &str| {
        let number = generators.runtime_id(&name.parse().unwrap()).unwrap();
        generators.entry(number).unwrap().content().unwrap()
    };
    let (data, code) = (
        by_name("voxunami_cave:planet"),
        by_name(small_planet_generator_identifier().as_str()),
    );
    for coordinate in [
        BrickCoordinate::new(0, 1990, 0),
        BrickCoordinate::new(1989, 3, -2),
        BrickCoordinate::new(-1147, 1147, 1147),
        BrickCoordinate::new(40, 1000, -40),
    ] {
        assert_eq!(
            data.generate_brick(&layout, coordinate),
            code.generate_brick(&layout, coordinate),
            "at {coordinate:?}"
        );
    }

    // The ship: the first, in space, at the origin, held, as heavy as it must be to pull ten metres a second a second at the surface of 63,710 voxels, with
    // the ground reaching 2,100 bricks every way (the numbers the code had).
    assert_eq!(world.grids().len(), 1 + SOLAR_SYSTEM);
    let planet = world
        .grids()
        .get(ship_id(0))
        .expect("the planet is the first ship");
    assert_eq!(planet.level, LevelIndex::MAIN);
    assert_eq!(planet.pose, GridPose::identity());
    assert!(planet.held && !planet.frozen);
    let pull = Cave::gravity().pull_strength;
    let mass = 10.0 * 63_710.0 * 63_710.0 / pull;
    assert_eq!(planet.mass.to_bits(), mass.to_bits());
    let terrain = planet.terrain.expect("the planet has terrain");
    assert_eq!(terrain.mass.to_bits(), mass.to_bits());
    assert_eq!(
        terrain.extent,
        BrickBox::around(BrickCoordinate::ORIGIN, 2_100)
    );
    assert_eq!(
        generators
            .entry(terrain.generator)
            .unwrap()
            .identifier()
            .as_str(),
        "voxunami_cave:planet"
    );

    // Another seed is another planet, as it was.
    let other = content.new_world(SEED + 1);
    assert_eq!(
        other.generator_recipes()[0].parameters,
        PlanetSettings::one_percent_of_earth(SEED + 1).to_bytes()
    );
}

/// A pack with a moon of 10,000 voxels, 400 kilometres along x from the planet, pulling 8 metres a second a second at its surface (a body that pulls at all
/// weighs at least 10^19 kilograms).
fn moons() -> Vec<RawPack> {
    vec![RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "moons".to_owned(),
        manifest: r#"{ "id": "moons" }"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: vec![file(
            "moon",
            r#"{
                "level": "voxunami_cave:mini_cosmos",
                "position": [400000, 0, 0],
                "terrain": {
                    "family": "voxunami_cave:planet_v1",
                    "parameters": { "seed": 99, "radius": 10000, "hill_height": 20,
                        "largest_hill_wavelength_log2": 7, "hill_octave_count": 4,
                        "cave_wavelength_log2": 5, "cave_half_thickness": 0.05 }
                },
                "extent_bricks": 340,
                "surface_gravity": 8
            }"#,
        )],
    }]
}

fn content_with_the_moons() -> CaveContent {
    let mut content = CaveContent::new();
    content.apply_packs(&moons()).unwrap();
    content
}

#[test]
fn a_pack_puts_a_second_planet_in_a_new_world_after_the_first() {
    let content = content_with_the_moons();
    assert_eq!(
        content.body_names()[..2],
        [id("voxunami_cave:planet"), id("moons:moon")]
    );
    let world = content.new_world(SEED);
    assert_eq!(world.grids().len(), 2 + SOLAR_SYSTEM);
    let moon = world.grids().get(ship_id(1)).unwrap();
    assert_eq!(moon.level, LevelIndex::MAIN);
    assert!(moon.held);
    let pull = Cave::gravity().pull_strength;
    assert_eq!(moon.mass, (8.0 * 10_000.0 * 10_000.0 / pull));
    assert_eq!(
        moon.terrain.unwrap().extent,
        BrickBox::around(BrickCoordinate::ORIGIN, 340)
    );
    // 400,000 voxels along x is brick 12,500.
    assert_eq!(
        moon.pose.position.brick(),
        BrickCoordinate::new(12_500, 0, 0)
    );
    let names: Vec<String> = world
        .generator_recipes()
        .iter()
        .map(|recipe| recipe.instance.to_string())
        .collect();
    assert_eq!(names[..2], ["voxunami_cave:planet", "moons:moon"]);
}

#[test]
fn a_walker_dropped_over_the_moon_of_a_pack_lands_on_it_and_stands_on_its_ground() {
    let content = content_with_the_moons();
    let world = content.new_world(SEED);
    let mut scene = Scene::in_this_world(content, world);
    // Over the top of the moon (10,000 voxels and hills of 20 or so) at its pole.
    let mut player = scene.rig.join_walking([400_000.5, 10_100.0, 0.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(&mut scene, &mut player, 300);

    let pose = player_pose(&scene, 1);
    assert_eq!(pose.grid, ship_id(1), "aboard the moon");
    let [x, y, z] = in_voxels(pose.position);
    let distance = (x * x + y * y + z * z).sqrt();
    assert!(
        (9_950.0..=10_060.0).contains(&distance),
        "the eyes are at the surface of a moon of 10,000 voxels: {distance}"
    );
    let standing = pose;
    tick_and_follow(&mut scene, &mut player, 40);
    assert_eq!(player_pose(&scene, 1), standing);
}

// ---- planets on rails (Phase 40d) ----

/// A pack with a planet of 10,000 voxels that goes round the home planet at 400,000 voxels once in 200,000 seconds (12.6 metres a second, two thirds of a voxel a
/// tick: slow enough that a view of it can settle between the bricks it crosses) and turns once in 116 days (a faster spin sweeps a camera far from it round it in its
/// own coordinates, a brick every tick or two, and a view that is made of bricks round the camera is never quiet).
fn wanderers() -> Vec<RawPack> {
    vec![RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "sky".to_owned(),
        manifest: r#"{ "id": "sky" }"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: vec![file(
            "wanderer",
            r#"{
                "level": "voxunami_cave:mini_cosmos",
                "terrain": {
                    "family": "voxunami_cave:planet_v1",
                    "parameters": { "seed": 99, "radius": 10000, "hill_height": 20,
                        "largest_hill_wavelength_log2": 7, "hill_octave_count": 4 }
                },
                "extent_bricks": 340,
                "surface_gravity": 8,
                "rail": {
                    "spin": { "axis": [0, 1, 0], "period": 10000000 },
                    "orbit": { "around": "voxunami_cave:planet", "radius": 400000, "period": 200000 }
                }
            }"#,
        )],
    }]
}

fn a_scene_with_a_wanderer() -> Scene {
    let mut content = CaveContent::new();
    content.apply_packs(&wanderers()).unwrap();
    let world = content.new_world(SEED);
    let mut scene = Scene::in_this_world(content, world);
    // (These tests read where the wanderer is in a level that nothing is in.)
    scene.place_every_level();
    scene
}

/// Where the wanderer is at the given tick of the world, from nothing but the numbers of its file (the home planet is at the origin and still):
/// 400,000 voxels from it, `tick / (20 * 200,000)` of the way round, from +x toward -z.
fn the_wanderer_at(tick: u64) -> [f64; 3] {
    let turns = tick as f64 / (20.0 * 200_000.0);
    let angle = std::f64::consts::TAU * turns;
    [
        400_000.0 * libm::cos(angle),
        0.0,
        -400_000.0 * libm::sin(angle),
    ]
}

fn wanderer_in_voxels(scene: &Scene) -> [f64; 3] {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(1))
        .expect("the wanderer is the second ship")
        .pose
        .position
        .in_voxels()
}

#[test]
fn a_planet_on_a_rail_is_where_the_clock_says_every_tick_and_a_client_sees_it_go() {
    let mut scene = a_scene_with_a_wanderer();
    let mut player = scene.rig.join([0.5, 70_000.0, 0.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    for _ in 0..4 {
        tick_and_follow(&mut scene, &mut player, 50);
        let tick = scene.rig.server.world().clock();
        let found = wanderer_in_voxels(&scene);
        let expected = the_wanderer_at(tick);
        for axis in 0..3 {
            assert!(
                (found[axis] - expected[axis]).abs() < 1.0e-3,
                "at tick {tick}: {found:?} against {expected:?}"
            );
        }
        // The client was told where it is.
        let seen = player
            .client()
            .world()
            .grids()
            .get(ship_id(1))
            .expect("the client knows the wanderer")
            .pose;
        assert_eq!(
            seen,
            scene
                .rig
                .server
                .world()
                .grids()
                .get(ship_id(1))
                .unwrap()
                .pose
        );
    }
    // How fast it goes: the circumference over the period, 12.57 metres a second.
    let ship = scene.rig.server.world().grids().get(ship_id(1)).unwrap();
    let speed: f64 = ship
        .linear_velocity
        .iter()
        .map(|component| (*component) * (*component))
        .sum::<f64>()
        .sqrt();
    assert!(
        (speed - std::f64::consts::TAU * 400_000.0 / 200_000.0).abs() < 1e-3,
        "{speed}"
    );
    // The home planet stays where it is.
    let home = scene.rig.server.world().grids().get(ship_id(0)).unwrap();
    assert_eq!(home.pose, GridPose::identity());
    assert_eq!(home.linear_velocity, [0.0; 3]);
}

/// **The world is at one instant in each stretch of a tick** (4c-5-4d, 2026-11-22; the rails were put at the start of the tick, a tick ahead of what was free, until then): what runs
/// before the bodies' step sees the planet where the last tick left it, which is where its rail had it at the tick before, and what runs after the step (the settling phase) sees it
/// where the rail has it for this tick.
#[test]
fn what_runs_in_a_tick_sees_the_planet_where_the_last_tick_left_it_before_the_bodies_and_where_the_rail_has_it_after_them()
 {
    let mut scene = a_scene_with_a_wanderer();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let after = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&after);
    scene.watch(move |world| {
        let place = world
            .data()
            .grids()
            .get(ship_id(1))
            .expect("the wanderer")
            .pose
            .position
            .in_voxels();
        sink.lock().unwrap().push((world.world_tick(), place));
    });
    for _ in 0..3 {
        let seen = std::sync::Arc::clone(&seen);
        scene.run(move |world| {
            let tick = world.world_tick();
            let place = world
                .data()
                .grids()
                .get(ship_id(1))
                .expect("the wanderer")
                .pose
                .position
                .in_voxels();
            seen.lock().unwrap().push((tick, place));
        });
    }
    let (seen, after) = (seen.lock().unwrap(), after.lock().unwrap());
    assert_eq!(seen.len(), 3);
    assert_eq!(after.len(), 3);
    for (tick, place) in seen.iter() {
        let expected = the_wanderer_at(*tick - 1);
        for axis in 0..3 {
            assert!(
                (place[axis] - expected[axis]).abs() < 1.0e-3,
                "before the step, in tick {tick}: {place:?} against {expected:?}"
            );
        }
    }
    for (tick, place) in after.iter() {
        let expected = the_wanderer_at(*tick);
        for axis in 0..3 {
            assert!(
                (place[axis] - expected[axis]).abs() < 1.0e-3,
                "after the step, in tick {tick}: {place:?} against {expected:?}"
            );
        }
    }
    // (And the ticks differ, so the places do.)
    assert!(seen[0].1 != seen[1].1 && seen[1].1 != seen[2].1);
}

/// Two bodies whose files sort the wrong way for what goes round what: the moon's file (`moon`) comes before the planet's (`planet`) that it goes round.
fn a_moon_that_sorts_before_its_planet() -> Vec<RawPack> {
    let body = |radius: u32, extent: u32, rail: &str| {
        format!(
            r#"{{
                "level": "voxunami_cave:mini_cosmos",
                "terrain": {{ "family": "voxunami_cave:planet_v1", "parameters": {{ "seed": 3, "radius": {radius} }} }},
                "extent_bricks": {extent},
                "surface_gravity": 8,
                "rail": {rail}
            }}"#
        )
    };
    vec![RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "orderly".to_owned(),
        manifest: r#"{ "id": "orderly" }"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: vec![
            file(
                "moon",
                &body(
                    3000,
                    100,
                    r#"{ "orbit": { "around": "orderly:planet", "radius": 40000, "period": 5000 } }"#,
                ),
            ),
            file(
                "planet",
                &body(
                    10000,
                    340,
                    r#"{ "orbit": { "around": "voxunami_cave:planet", "radius": 400000, "period": 200000 } }"#,
                ),
            ),
        ],
    }]
}

#[test]
fn a_body_may_go_round_one_whose_file_comes_after_its_own_and_is_made_after_it() {
    use world_storage::rail::Centre;
    let mut content = CaveContent::new();
    content
        .apply_packs(&a_moon_that_sorts_before_its_planet())
        .unwrap();
    let world = content.new_world(SEED);
    // The home planet, then the planet, then the moon that goes round it, whatever the files' names: the order of the ships is the order of what goes round what.
    assert_eq!(world.grids().len(), 3 + SOLAR_SYSTEM);
    let moon = world
        .grids()
        .get(ship_id(2))
        .expect("the moon is the third ship");
    assert_eq!(
        moon.terrain.unwrap().extent,
        BrickBox::around(BrickCoordinate::ORIGIN, 100)
    );
    let around = moon.rail.as_ref().unwrap().orbit.as_ref().unwrap().around;
    assert_eq!(around, Centre::Grid(ship_id(1)));
    let planet = world
        .grids()
        .get(ship_id(1))
        .expect("the planet is the second");
    assert_eq!(
        planet.terrain.unwrap().extent,
        BrickBox::around(BrickCoordinate::ORIGIN, 340)
    );
    // And the generators of the world are in that order too.
    let names: Vec<String> = world
        .generator_recipes()
        .iter()
        .map(|recipe| recipe.instance.to_string())
        .collect();
    assert_eq!(
        names[..3],
        ["voxunami_cave:planet", "orderly:planet", "orderly:moon"]
    );
}

#[test]
fn bodies_that_go_round_each_other_are_refused_and_so_is_one_that_goes_round_nothing_there_is() {
    let body = |around: &str| {
        format!(
            r#"{{
                "level": "voxunami_cave:mini_cosmos",
                "terrain": {{ "family": "voxunami_cave:planet_v1", "parameters": {{ "seed": 3, "radius": 3000 }} }},
                "extent_bricks": 100,
                "surface_gravity": 8,
                "rail": {{ "orbit": {{ "around": "{around}", "radius": 40000, "period": 5000 }} }}
            }}"#
        )
    };
    let pack = |bodies: Vec<RawFile>| {
        vec![RawPack {
            screens: Vec::new(),
            styles: Vec::new(),
            screen_additions: Vec::new(),
            languages: Vec::new(),
            textures: Vec::new(),
            folder: "knot".to_owned(),
            manifest: r#"{ "id": "knot" }"#.to_owned(),
            blocks: Vec::new(),
            patches: Vec::new(),
            bodies,
        }]
    };
    for (what, bodies) in [
        (
            "each goes round the other",
            vec![
                file("one", &body("knot:two")),
                file("two", &body("knot:one")),
            ],
        ),
        ("goes round itself", vec![file("one", &body("knot:one"))]),
        (
            "goes round what is not there",
            vec![file("one", &body("knot:ghost"))],
        ),
    ] {
        let mut content = CaveContent::new();
        let why = content.apply_packs(&pack(bodies)).unwrap_err();
        assert!(
            !why.to_string().is_empty(),
            "{what}: refused with no reason"
        );
    }
}

#[test]
fn the_clock_and_so_the_planets_go_on_across_a_restart() {
    let mut scene = a_scene_with_a_wanderer();
    scene.ticks(250);
    let before = scene.rig.server.world().clock();
    assert_eq!(before, 250);
    let mut scene = scene.restarted();
    // The world is at the time it was saved at, and the first tick brings the planet in where its rail has it.
    assert_eq!(scene.rig.server.world().clock(), before);
    scene.ticks(1);
    let tick = scene.rig.server.world().clock();
    assert_eq!(tick, before + 1);
    let found = wanderer_in_voxels(&scene);
    let expected = the_wanderer_at(tick);
    for axis in 0..3 {
        assert!(
            (found[axis] - expected[axis]).abs() < 1.0e-3,
            "{found:?} against {expected:?}"
        );
    }
}

#[test]
fn a_walker_aboard_a_planet_on_a_rail_goes_with_it_and_stands_still_on_it() {
    let mut scene = a_scene_with_a_wanderer();
    let mut player = scene.rig.join_walking([0.5, 70_000.0, 0.5], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    // Put the walker aboard the wanderer, on its pole, a little above the ground: it lands, in the planet's own coordinates, as on any planet.
    scene.run(|world| {
        let entity = world
            .entities()
            .iter()
            .find(|entity| entity.kind == player_presence::player_kind())
            .expect("the player has an entity")
            .id;
        world
            .set_entity_pose(
                entity,
                voxel_space::EntityPose::new(
                    ship_id(1),
                    voxel_space::WorldPosition::from_voxels([0.5, 10_040.0, 0.5]),
                    voxel_space::Orientation::IDENTITY,
                ),
            )
            .unwrap();
    });
    tick_and_follow(&mut scene, &mut player, 200);
    let standing = player_pose(&scene, 1);
    assert_eq!(standing.grid, ship_id(1), "aboard the wanderer");
    let [x, y, z] = in_voxels(standing.position);
    assert!((x - 0.5).abs() < 0.5 && (z - 0.5).abs() < 0.5, "{x} {z}");
    assert!((9_950.0..=10_060.0).contains(&y), "{y}");
    let planet_before = wanderer_in_voxels(&scene);
    // Many ticks on, the planet has moved some sixty voxels and the walker has not moved on it: to the bit.
    tick_and_follow(&mut scene, &mut player, 100);
    let planet_after = wanderer_in_voxels(&scene);
    let apart = [0, 1, 2].map(|axis| planet_after[axis] - planet_before[axis]);
    let moved = (apart[0] * apart[0] + apart[1] * apart[1] + apart[2] * apart[2]).sqrt();
    assert!(
        moved > 50.0,
        "the planet went {moved} voxels in five seconds"
    );
    let later = player_pose(&scene, 1);
    assert_eq!(later.grid, standing.grid);
    // (Not a bit of the place any more, 2026-11-01: with the solver in f64 the walker creeps some 4e-6 of a voxel in the first 80 of these ticks and then rests, measured every ten ticks; with the solver in
    // f32 it did not move at all. A tenth of a millimetre is twenty-five times that, and a walker carried or slid by a fault would be far more. Not traced to its cause.)
    assert_eq!(later.position.brick(), standing.position.brick());
    for axis in 0..3 {
        assert!(
            (later.position.offset()[axis] - standing.position.offset()[axis]).abs() < 1.0e-4,
            "{:?} against {:?}",
            later.position,
            standing.position
        );
    }
    // (The turn of the planet is put into the walker's own turn every tick, and the last digits of that are noise.)
    let (before, after) = (
        standing.orientation.components(),
        later.orientation.components(),
    );
    for component in 0..4 {
        assert!((before[component] - after[component]).abs() < 1.0e-9);
    }
}

// ---- check-pack and pack-schema ----

/// A folder of the tests' own that goes away when dropped.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "voxunami_cave_bodies_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn argument(&self) -> String {
        self.0.display().to_string()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn check_pack_accepts_a_pack_with_a_body_and_says_every_problem_of_one_that_is_wrong() {
    let good = Scratch::new("good");
    good.write("moons/pack.json", r#"{ "id": "moons" }"#);
    good.write("moons/bodies/moon.json", &moons()[0].bodies[0].text);
    voxunami_cave::run_check_packs([good.argument()]).unwrap();

    let bad = Scratch::new("bad");
    bad.write("moons/pack.json", r#"{ "id": "moons" }"#);
    bad.write(
        "moons/bodies/moon.json",
        &moons()[0].bodies[0]
            .text
            .replace("mini_cosmos", "nowhere")
            .replace("\"radius\": 10000", "\"radius\": -4")
            .replace(
                "\"surface_gravity\": 8",
                "\"surface_gravity\": 8, \"mass\": 5",
            ),
    );
    let error = voxunami_cave::run_check_packs([bad.argument()]).unwrap_err();
    assert!(
        error.contains(
            "moons/bodies/moon.json: /level: the game has no level \"voxunami_cave:nowhere\"; its levels are \"voxunami_cave:mini_cosmos\", \"voxunami_cave:overworld\""
        ),
        "{error}"
    );
    assert!(
        error.contains(
            "moons/bodies/moon.json: /terrain/parameters/radius: the radius of a planet is above nothing"
        ),
        "{error}"
    );
    assert!(
        error.contains("moons/bodies/moon.json: give how heavy it is as \"mass\""),
        "{error}"
    );
    assert!(error.contains("3 problems"), "{error}");
}

#[test]
fn pack_schema_writes_the_schema_of_bodies_with_cave_s_families_and_levels() {
    let directory = Scratch::new("schema");
    voxunami_cave::run_pack_schemas([directory.argument()]).unwrap();
    let text = std::fs::read_to_string(directory.0.join("body.schema.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        schema["$defs"]["family"]["enum"],
        serde_json::json!(["voxunami_cave:planet_v1", "voxunami_cave:planet_v2"])
    );
    assert_eq!(
        schema["$defs"]["level"]["enum"],
        serde_json::json!([
            "voxunami_cave:mini_cosmos",
            "voxunami_cave:overworld",
            "voxunami_cave:cosmos"
        ])
    );
    // The planet family's own parameters are in it.
    let allowed = &schema["properties"]["terrain"]["allOf"][0]["then"]["properties"]["parameters"];
    assert_eq!(allowed["required"], serde_json::json!(["seed", "radius"]));
    assert!(allowed["properties"]["hill_height"].is_object());
}
