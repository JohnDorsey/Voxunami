//! A planet that goes round the home planet fast (125 metres a second): the `wanderer` of a data pack, for the tests of what happens near a planet on a rail.

use game_shell::{GameContent, RawFile, RawPack};
use voxunami_cave::content::CaveContent;

use super::{SEED, Scene};

/// The wanderer is the second ship of the world.
pub const WANDERER: u64 = 1;

/// What the pack of a test says of the planet it adds: where it is and how it moves (lines of the body file), how far its ground reaches in bricks and how hard it
/// pulls at the surface. It is a planet of 10,000 voxels.
pub fn wanderer_pack(motion: &str, extent_bricks: u32, surface_gravity: f64) -> Vec<RawPack> {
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
        bodies: vec![RawFile {
            name: "wanderer".to_owned(),
            text: format!(
                r#"{{
                "level": "voxunami_cave:mini_cosmos",
                "terrain": {{
                    "family": "voxunami_cave:planet_v1",
                    "parameters": {{ "seed": 99, "radius": 10000, "hill_height": 20,
                        "largest_hill_wavelength_log2": 7, "hill_octave_count": 4 }}
                }},
                "extent_bricks": {extent_bricks},
                "surface_gravity": {surface_gravity},
                {motion}
            }}"#
            ),
        }],
    }]
}

/// Lines of a body file after those of its motion that give the planet air out to what it carries: nothing there is put on a rail, so a test of what the physics does
/// with a ship or a chain that falls or hangs there sees it do it.
pub fn in_air(motion: &str) -> String {
    format!(r#"{motion}, "atmosphere_radius": 16320"#)
}

/// The motion of the usual wanderer: it goes round the home planet at 400,000 voxels once in 20,000 seconds (125.7 metres a second, 6.3 voxels a tick), and turns
/// once in `spin` seconds if it is given one (about its own y axis).
pub fn orbit_of_the_home_planet(spin: Option<f64>) -> String {
    rail_round_the_home_planet(20_000.0, spin)
}

/// The same orbit with another period: 1,257 voxels a second at 2,000 seconds, 125.7 at 20,000, and at 10^15 (thirty million years) so slow that the planet stands still.
pub fn orbit_with_period(period: f64) -> String {
    rail_round_the_home_planet(period, None)
}

fn rail_round_the_home_planet(period: f64, spin: Option<f64>) -> String {
    let spin = spin.map_or(String::new(), |period| {
        format!(r#""spin": {{ "axis": [0, 1, 0], "period": {period} }},"#)
    });
    format!(
        r#""rail": {{ {spin} "orbit": {{ "around": "voxunami_cave:planet", "radius": 400000, "period": {period} }} }}"#
    )
}

pub fn scene_with(pack: &[RawPack]) -> Scene {
    let mut content = CaveContent::new();
    content.apply_packs(pack).unwrap();
    let world = content.new_world_without_the_solar_system(SEED);
    let mut scene = Scene::in_this_world(content, world);
    // (These tests read where the wanderer is in a level that nothing is in, before anything is made in it.)
    scene.place_every_level();
    scene
}

/// The same, with a way to ask what the plugin that moves ships has done (`BodiesReport`).
pub fn reporting_scene_with(
    pack: &[RawPack],
) -> (Scene, impl Fn() -> grid_bodies::BodiesReport + use<>) {
    let mut content = CaveContent::new();
    content.apply_packs(pack).unwrap();
    let world = content.new_world_without_the_solar_system(SEED);
    let (mut scene, report) = Scene::reporting_in(content, world);
    // (These tests read where the wanderer is in a level that nothing is in, before anything is made in it.)
    scene.place_every_level();
    (scene, report)
}

/// A new world with the usual wanderer in it.
pub fn a_scene(spin: Option<f64>) -> Scene {
    scene_with(&wanderer_pack(&orbit_of_the_home_planet(spin), 340, 8.0))
}

/// A new world with the wanderer on the same rail, so slow that it stands still (it goes round once in 10^15 seconds, thirty million years, at a billionth of a voxel
/// a second): the same planet in the same place and with the same sphere that carries what is near it, and what a test finds near the usual one is the speed alone.
/// (It is on a rail, and not a planet that has none: what a ship on a rail round it feels of the pull of the home planet is the same, which a ship round a planet that has no
/// rail does not take off, and a walker aboard it is turned by.)
pub fn a_barely_moving_scene() -> Scene {
    scene_with(&wanderer_pack(
        r#""rail": { "orbit": { "around": "voxunami_cave:planet", "radius": 400000, "period": 1e15 } }"#,
        340,
        8.0,
    ))
}
