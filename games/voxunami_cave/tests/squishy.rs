//! The squishy dev blocks (`data/blocks/dev_sponge.json` and its two fellows): ships made of them, and ships that rest on them, sink in, in a server that reads the blocks
//! from the package of its rules.

mod common;

use game_shell::GameContent;

use common::docking::{PLAIN, Placed, make};
use common::{FLOOR, Scene, flat_floor, pose_at, ship_id};
use voxunami_cave::content::CaveContent;

fn block(name: &str) -> u32 {
    CaveContent::new().registries()[0]
        .1
        .raw_id_of(&name.parse().unwrap())
        .unwrap_or_else(|| panic!("Cave has no block {name}"))
}

/// A box of one block, 4 across and `high`.
fn crate_of(block: u32, high: i128) -> Vec<Placed> {
    (0..4)
        .flat_map(|x| (0..high).flat_map(move |y| (0..4).map(move |z| ([x, y, z], block, PLAIN))))
        .collect()
}

/// How far into the stone floor the bottom of a ship of `name`, two blocks high, is after ten seconds.
fn sinks(name: &str) -> f64 {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    make(
        &mut scene,
        pose_at(34.0, FLOOR + 0.02, 40.0),
        false,
        crate_of(block(name), 2),
    );
    scene.ticks(200);
    let ship = scene.rig.server.world().grids().get(ship_id(0)).unwrap();
    let speed = ship
        .linear_velocity
        .iter()
        .fold(0.0, |most: f64, part| most.max(part.abs()));
    assert!(speed < 0.05, "{name}: still moving at {speed}");
    FLOOR - ship.pose.position.in_voxels()[1]
}

#[test]
fn a_ship_of_an_ordinary_block_rests_on_the_floor_and_one_of_a_squishy_block_sinks_into_it() {
    let dirt = sinks("base_blocks:dirt");
    assert!(dirt.abs() < 0.02, "dirt: {dirt}");
    let sponge = sinks("voxunami_cave:dev_sponge");
    let rubber = sinks("voxunami_cave:dev_rubber");
    let waterbed = sinks("voxunami_cave:dev_waterbed");
    for (name, sunk) in [
        ("sponge", sponge),
        ("rubber", rubber),
        ("waterbed", waterbed),
    ] {
        assert!((0.05..0.5).contains(&sunk), "{name}: {sunk}");
    }
    // Sponge and rubber are as firm as each other; the waterbed gives half again as much.
    assert!((sponge - rubber).abs() < 0.02, "{sponge} {rubber}");
    assert!(waterbed > rubber * 1.3, "{waterbed} {rubber}");
}
