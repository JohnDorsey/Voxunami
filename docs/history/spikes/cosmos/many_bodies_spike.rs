// A throwaway spike of 2026-12-11 (docs/many-bodies-options.md): what a tick costs as the number of bodies on rails grows, and as the number of ships does.
// Not compiled with the workspace. To run it, copy it to games/voxunami_cave/tests/ and use: cargo test --release -p voxunami_cave --test many_bodies_spike -- --ignored --nocapture

//! THROWAWAY spike (2026-12-11): what a tick costs as the number of bodies on rails grows, and where it goes.
mod common;

use common::Scene;
use game_shell::{GameContent, RawFile, RawPack};
use voxunami_cave::content::CaveContent;

fn bodies(n: usize, elliptical: bool) -> Vec<RawPack> {
    let files: Vec<RawFile> = (0..n)
        .map(|i| {
            let ratio = if elliptical { 0.7 + (i % 20) as f64 * 0.01 } else { 1.0 };
            RawFile {
                name: format!("b{i:05}"),
                text: format!(
                    r#"{{ "level": "voxunami_cave:mini_cosmos",
                    "terrain": {{ "family": "voxunami_cave:planet_v1", "parameters": {{ "seed": {i}, "radius": 100 }} }},
                    "extent_bricks": 6, "mass": 1e19,
                    "rail": {{ "orbit": {{ "around": "voxunami_cave:planet", "normal": [0.1, 1, 0.{}], "radius": {}, "ratio": {ratio},
                               "periapsis": {}, "phase": {} }} }} }}"#,
                    i % 9,
                    2_000_000 + i * 5_000,
                    (i * 37) % 360,
                    (i * 91) % 360
                ),
            }
        })
        .collect();
    vec![RawPack {
        screens: Vec::new(), styles: Vec::new(), screen_additions: Vec::new(), languages: Vec::new(), textures: Vec::new(),
        folder: "many".to_owned(), manifest: r#"{ "id": "many" }"#.to_owned(), blocks: Vec::new(), patches: Vec::new(),
        bodies: files,
    }]
}

#[test]
#[ignore]
fn cost_by_number_of_bodies() {
    for elliptical in [false, true] {
        for n in [0usize, 10, 100, 1000, 4000] {
            let mut content = CaveContent::new();
            if n > 0 {
                content.apply_packs(&bodies(n, elliptical)).unwrap();
            }
            let world = content.new_world_without_the_solar_system(common::SEED);
            let mut scene = Scene::in_this_world(content, world);
            scene.ticks(20);
            let began = std::time::Instant::now();
            for _ in 0..100 {
                scene.ticks(1);
            }
            let per = began.elapsed().as_secs_f64() * 1000.0 / 100.0;
            println!("{} orbits, {n:>5} bodies: {per:.3} ms a tick ({:.2} microseconds a body)", if elliptical { "elliptical" } else { "circular  " }, per * 1000.0 / (n.max(1) as f64));
        }
    }
}

#[test]
#[ignore]
fn where_the_microseconds_go() {
    use world_storage::rail::RailTime;
    for elliptical in [false, true] {
        let mut content = CaveContent::new();
        content.apply_packs(&bodies(50, elliptical)).unwrap();
        let world = content.new_world_without_the_solar_system(common::SEED);
        let rails: Vec<_> = world.grids().iter().filter_map(|(_, s)| s.rail.clone()).collect();
        let began = std::time::Instant::now();
        let mut sink = 0.0;
        let rounds = 400;
        for tick in 0..rounds {
            for rail in &rails {
                let state = rail.state(RailTime::of_tick(1000 + tick, 20), [0.0; 3], [0.0; 3]);
                sink += state.velocity[0];
            }
        }
        let per = began.elapsed().as_secs_f64() * 1e6 / (rounds as f64 * rails.len() as f64);
        println!("{} orbits: Rail::state alone {per:.2} microseconds each (checksum {sink:e})", if elliptical { "elliptical" } else { "circular  " });
    }
}

#[test]
#[ignore]
fn cost_with_ships_and_a_walker_by_number_of_bodies() {
    use common::{make_ship, pose_at, tick_and_follow};
    use voxunami_cave::Cave;
    use game_shell::GameDefinition;
    for n in [0usize, 100, 1000, 2000] {
        let mut content = CaveContent::new();
        if n > 0 {
            content.apply_packs(&bodies(n, false)).unwrap();
        }
        let world = content.new_world_without_the_solar_system(common::SEED);
        let mut scene = Scene::in_this_world(content, world);
        let mut player = scene.rig.join_walking(Cave::default_camera().position, 0.0, 0.0);
        // Thirty free cubes over the home planet.
        for i in 0..30 {
            make_ship(&mut scene, pose_at(70_000.0 + i as f64 * 20.0, 100.0, 0.0), false, [3, 3, 3], |_| true);
        }
        tick_and_follow(&mut scene, &mut player, 40);
        let began = std::time::Instant::now();
        tick_and_follow(&mut scene, &mut player, 100);
        let per = began.elapsed().as_secs_f64() * 10.0;
        println!("{n:>5} bodies, 30 ships and a walker: {per:.3} ms a tick");
    }
}

#[test]
#[ignore]
fn cost_by_number_of_ships_with_five_hundred_bodies() {
    use common::{make_ship, pose_at, tick_and_follow};
    use voxunami_cave::Cave;
    use game_shell::GameDefinition;
    for ships in [0usize, 30, 90, 180] {
        let mut content = CaveContent::new();
        content.apply_packs(&bodies(500, false)).unwrap();
        let world = content.new_world_without_the_solar_system(common::SEED);
        let mut scene = Scene::in_this_world(content, world);
        let mut player = scene.rig.join_walking(Cave::default_camera().position, 0.0, 0.0);
        for i in 0..ships {
            make_ship(&mut scene, pose_at(70_000.0 + i as f64 * 20.0, 100.0, 0.0), false, [3, 3, 3], |_| true);
        }
        tick_and_follow(&mut scene, &mut player, 40);
        let began = std::time::Instant::now();
        tick_and_follow(&mut scene, &mut player, 100);
        let per = began.elapsed().as_secs_f64() * 10.0;
        println!("500 bodies, {ships:>3} ships and a walker: {per:.3} ms a tick");
    }
}
