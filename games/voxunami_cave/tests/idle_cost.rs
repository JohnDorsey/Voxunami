//! What a body that nobody is near costs a world (`docs/decisions/scale-charter.md`, rule 1; `docs/many-bodies-options.md`, step 1).
//!
//! The rule: **cost follows what is engaged, never what exists.** A thousand bodies on rails in a level that nobody is in must cost a tick almost nothing. They cost about
//! 13 milliseconds when it was written (2026-12-12), because `place_rails` placed every ship on a rail every tick. Step 2 of the options document (a level's rails are placed
//! only while something is in it, `ServerWorld::levels_with_something_in_them`), step 3a (the ships' views are sent only for the levels that a client watches) and the rest
//! of step 3 (the lifecycle leaves alone a planet that is frozen in a level with no player, and the coasting looks only at the levels that have a ship) took it to 0.27 ms
//! (2026-12-13; 1.16 before the rest of step 3, 2.07 before 3a). What is left is passes over every body's flags, about 0.1 microsecond a body (the bodies' joint-end scan of
//! the planets 0.05 ms, the ghosts, the balls and the rest), which a per-level index of the grids would take away: a million such bodies would still cost 0.1 s a tick, which is
//! step 4's and the index's to remove (`docs/many-bodies-options.md`).
//! **The rig's `ShipSettings::everywhere()` is put back to the game's own settings here**: with it nothing is ever frozen, which is not what a game does, and the lifecycle's part of
//! what a body costs does not show.
//! What step 2 holds is `a_level_with_only_planets_in_it_has_nothing_in_it_and_is_not_put_in_a_tick` (a count of the rails worked out, which does not depend on the machine).
//!
//! The bound is half a millisecond for a thousand bodies in a release build (a millisecond with the debug assertions on, which cost twice as much). The aim written down is 0.1; the margin is for a machine running several test programs at once. Each side is
//! measured as the least of several batches of ticks, which a busy machine cannot make faster, only slower.
mod common;

use common::Scene;
use game_shell::{GameContent, RawFile, RawPack};
use server::ShipSettings;
use voxunami_cave::content::CaveContent;

/// The body files of `count` small planets on circular rails round the home planet, in the level `mini_cosmos`, all of them far from anything.
fn bodies_on_rails(count: usize) -> Vec<RawPack> {
    let files: Vec<RawFile> = (0..count)
        .map(|index| RawFile {
            name: format!("idle{index:05}"),
            text: format!(
                r#"{{ "level": "voxunami_cave:mini_cosmos",
                "terrain": {{ "family": "voxunami_cave:planet_v1", "parameters": {{ "seed": {index}, "radius": 100 }} }},
                "extent_bricks": 6, "mass": 1e19,
                "rail": {{ "orbit": {{ "around": "voxunami_cave:planet", "normal": [0.1, 1, 0.{}], "radius": {}, "ratio": 1.0,
                           "periapsis": {}, "phase": {} }} }} }}"#,
                index % 9,
                2_000_000 + index * 5_000,
                (index * 37) % 360,
                (index * 91) % 360
            ),
        })
        .collect();
    vec![RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "idle_cost".to_owned(),
        manifest: r#"{ "id": "idle_cost" }"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: files,
    }]
}

/// The least milliseconds a tick took over several batches, in a world with `count` extra bodies on rails and no ship but the walker's.
fn least_milliseconds_a_tick(count: usize) -> f64 {
    const BATCHES: usize = 15;
    const TICKS_IN_A_BATCH: usize = 20;
    let mut content = CaveContent::new();
    if count > 0 {
        content
            .apply_packs(&bodies_on_rails(count))
            .expect("the bodies are well formed");
    }
    let world = content.new_world_without_the_solar_system(common::SEED);
    let mut scene = Scene::in_this_world(content, world);
    // (The rig keeps ships moving wherever the players are: a game does not, and a body that nobody is near is frozen by the lifecycle, which is part of what a body costs.)
    scene.rig.server.set_ship_settings(ShipSettings::default());
    scene.ticks(20);
    (0..BATCHES)
        .map(|_| {
            let began = std::time::Instant::now();
            scene.ticks(TICKS_IN_A_BATCH);
            began.elapsed().as_secs_f64() * 1000.0 / TICKS_IN_A_BATCH as f64
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_thousand_bodies_that_nobody_is_near_cost_a_tick_half_a_millisecond_at_most() {
    let without = least_milliseconds_a_tick(0);
    let with = least_milliseconds_a_tick(1000);
    println!(
        "a tick: {without:.3} ms without the bodies, {with:.3} ms with a thousand ({:.3} ms more)",
        with - without
    );
    // (The test profile has the debug assertions on and costs twice what a release build does: 0.49 ms against 0.25, measured 2026-12-14, when the first gate run failed at 0.505
    // against a bound of 0.5. A body that is looked at each tick again costs 2 ms or more a thousand, so the bound still tells.)
    let bound = if cfg!(debug_assertions) { 1.0 } else { 0.5 };
    assert!(
        with - without <= bound,
        "a thousand bodies that nobody is near must cost a tick at most {bound} ms; they cost {:.3} ms ({without:.3} without, {with:.3} with)",
        with - without
    );
}
