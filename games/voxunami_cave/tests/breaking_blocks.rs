//! Blocks break under impacts and crushing weight, in the game: ships and the ground of the planet, and what broke stays broken. (What breaks and how much it takes is tested in
//! `physics`, `tests/breaking.rs`; the owner, 2026-12-08: a ship that breaks something goes on through it, the ground breaks too, and a broken block leaves nothing.)

mod common;

use grid_bodies::BodiesReport;
use server::GridView;
use voxel_space::{GridId, GridPose, Orientation, VoxelCoordinate, WorldPosition};
use voxunami_cave::content::CaveContent;

use common::{Scene, make_ship, ship_voxels, tick_and_follow, top_of_the_ground};

/// Where the column the ships come down in is, in the planet's own voxels, and how wide it is searched for the ground under them.
const COLUMN: [i128; 2] = [3, 3];

/// A scene with a ship of `size` (the voxels that `solid` says) made `height` voxels over the highest ground under it, and the report of the plugin that moves it. Returns the scene,
/// the report and how high the ground is in the planet's voxels.
fn a_ship_over_the_planet(
    size: [i128; 3],
    height: f64,
    solid: impl Fn([i128; 3]) -> bool + Send + 'static,
) -> (Scene, impl Fn() -> BodiesReport, i128) {
    let (mut scene, report) = Scene::reporting_in_a_new_world();
    scene.ticks(1);
    let planet = ship_voxels(&scene, 0);
    let mut ground = i128::MIN;
    for x in 0..size[0] {
        for z in 0..size[2] {
            ground = ground.max(top_of_the_ground(
                &mut scene,
                0,
                COLUMN[0] + x,
                COLUMN[1] + z,
                63_000..64_600,
            ));
        }
    }
    let over = [
        planet[0] + COLUMN[0] as f64,
        planet[1] + (ground + 1) as f64 + height,
        planet[2] + COLUMN[1] as f64,
    ];
    make_ship(
        &mut scene,
        GridPose::new(WorldPosition::from_voxels(over), Orientation::IDENTITY),
        false,
        size,
        solid,
    );
    for _ in 0..600 {
        if report().ships_being_made == 0 {
            break;
        }
        scene.ticks(1);
    }
    (scene, report, ground)
}

/// The planet's voxels in the 16 by 16 column round the one the ship came down in, from 12 under `ground` to it.
fn ground_round_the_column(scene: &mut Scene, ground: i128) -> Vec<(VoxelCoordinate, u32)> {
    let channel = CaveContent::new().block_channel();
    let found = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let slot = std::sync::Arc::clone(&found);
    scene.run(move |world| {
        let mut planet = world.grid(common::ship_id(0)).unwrap();
        let mut under = Vec::new();
        for x in -4..12 {
            for z in -4..12 {
                for y in ground - 12..=ground {
                    let at = VoxelCoordinate::new(COLUMN[0] + x, y, COLUMN[1] + z);
                    under.push((at, planet.get(channel, at).unwrap()));
                }
            }
        }
        *slot.lock().unwrap() = under;
    });
    found.lock().unwrap().clone()
}

/// How many of the planet's voxels in the 16 by 16 column round the one the ship came down in, from 12 under `ground` to it, are air.
fn air_under(scene: &mut Scene, ground: i128) -> usize {
    let air = CaveContent::new().blocks.air;
    ground_round_the_column(scene, ground)
        .iter()
        .filter(|(_, block)| *block == air)
        .count()
}

#[test]
fn a_ship_that_comes_down_hard_breaks_itself_and_the_ground_and_what_broke_stays_broken() {
    // From 40 up it comes down at 28 voxels a second (the planet pulls at 10).
    let (mut scene, report, ground) = a_ship_over_the_planet([5, 5, 5], 40.0, |_| true);
    let before = air_under(&mut scene, ground);
    scene.ticks(120);
    let broken = report().blocks_broken;
    assert!(broken >= 20, "{broken} broke");
    let after = air_under(&mut scene, ground);
    assert!(
        after > before + 5,
        "{before} air before, {after} after: the ground broke"
    );
    // The world keeps it.
    scene.ticks(20);
    assert_eq!(air_under(&mut scene, ground), after);
}

#[test]
fn a_ship_set_down_gently_breaks_nothing() {
    // A small ship from a voxel up comes down at 4.5 voxels a second.
    let (mut scene, report, _) = a_ship_over_the_planet([3, 1, 3], 1.0, |_| true);
    scene.ticks(80);
    assert_eq!(report().blocks_broken, 0);
}

#[test]
fn a_heavy_ship_on_one_leg_crushes_what_is_under_it() {
    // 512 blocks over a leg of one, set down at once: 5 meganewtons on one face, over what grass (1,000 kilonewtons) and stone (2,000) take.
    let (mut scene, report, _) =
        a_ship_over_the_planet([8, 9, 8], 0.05, |[x, y, z]| y > 0 || (x, z) == (4, 4));
    scene.ticks(60);
    assert!(report().blocks_broken > 0);
}

/// A ship of 40 by 8 by 24 that falls onto the overworld's hills from 110 voxels up breaks its way in, and goes on breaking what it presses on for the seconds that follow. Its
/// voxels are against the boxes of the ground on every side, and a voxel's canonical shape reaches through the solid, so each voxel was tried against every box in a large part of
/// the hill and made a manifold for each, nearly all with no point: 30,000 and more held at once, 230 ms a tick for twenty seconds (the same ship at the same speed over the ground
/// of a planet, which is voxels, was 30). Counted and not timed: how many manifolds the pairs hold at the end of a tick.
#[test]
fn a_big_ship_that_breaks_its_way_into_hills_holds_few_contact_manifolds() {
    let (mut scene, report) = Scene::reporting();
    scene.ticks(2);
    make_ship(
        &mut scene,
        common::pose_at(1936.0, 150.0, 16.0),
        false,
        [40, 8, 24],
        |_| true,
    );
    let mut most = 0;
    for _ in 0..180 {
        scene.ticks(1);
        most = most.max(report().contact_manifolds_last_tick);
    }
    let broken = report().blocks_broken;
    assert!(broken >= 500, "{broken} broke: the ship came down hard");
    // (Measured: 1,546, and 27,998 when each voxel is tried against every box its canonical shape reaches.)
    assert!(most < 5_000, "{most} manifolds held at once");
}

/// Every ship's place and turn, to the bit.
fn poses(scene: &Scene) -> Vec<(GridId, [u64; 3], [u64; 4])> {
    scene
        .rig
        .server
        .world()
        .grids()
        .iter()
        .filter(|(_, grid)| grid.terrain.is_none())
        .map(|(id, grid)| {
            (
                id,
                grid.pose.position.in_voxels().map(f64::to_bits),
                grid.pose.orientation.components().map(f64::to_bits),
            )
        })
        .collect()
}

fn hash(poses: &[(GridId, [u64; 3], [u64; 4])]) -> u64 {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for (id, place, turn) in poses {
        for value in std::iter::once(id.get()).chain(*place).chain(*turn) {
            for byte in value.to_le_bytes() {
                state ^= u64::from(byte);
                state = state.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    state
}

#[test]
fn the_same_crash_breaks_the_same_and_moves_the_same_bits_on_every_machine() {
    let crash = || {
        let (mut scene, report, _) = a_ship_over_the_planet([6, 4, 6], 60.0, |_| true);
        scene.ticks(120);
        (report().blocks_broken, hash(&poses(&scene)))
    };
    let first = crash();
    assert_eq!(first, crash());
    // Written down once; a change in it is a change in the simulation (Windows and Linux must agree on it).
    assert_eq!(first, (273, 10_227_058_031_859_526_295));
}

/// The solid voxels of every ship, piece by piece: the voxels of a ship of 5 keep their places in the pieces it comes apart into.
type Pieces = std::collections::BTreeMap<GridId, Vec<[i128; 3]>>;

fn places_of_a_ship_of_5() -> impl Iterator<Item = [i128; 3]> {
    (0..5).flat_map(|x| (0..5).flat_map(move |y| (0..5).map(move |z| [x, y, z])))
}

#[test]
fn a_player_beside_a_crash_sees_the_ship_and_the_ground_lose_what_broke() {
    let content = CaveContent::new();
    let channel = content.block_channel();
    let air = content.blocks.air;
    let (mut scene, report, ground) = a_ship_over_the_planet([5, 5, 5], 40.0, |_| true);
    // Held where it is until the player is there with it, whole.
    scene.run(|world| world.set_grid_held(common::ship_id(1), true).unwrap());
    let planet = ship_voxels(&scene, 0);
    let mut player = scene.rig.join(
        [
            planet[0] + 20.0,
            planet[1] + (ground + 8) as f64,
            planet[2] + 20.0,
        ],
        0.0,
        0.0,
    );
    scene.rig.settle(&mut [&mut player]);
    let seen_by = |player: &common::Player| -> Pieces {
        player
            .client()
            .world()
            .grids()
            .iter()
            .filter(|(_, grid)| grid.terrain.is_none())
            .map(|(id, grid)| {
                let solid = places_of_a_ship_of_5()
                    .filter(|&[x, y, z]| {
                        grid.voxels.get(channel, VoxelCoordinate::new(x, y, z)) != air
                    })
                    .collect();
                (id, solid)
            })
            .collect()
    };
    tick_and_follow(&mut scene, &mut player, 2);
    let whole = seen_by(&player);
    assert_eq!(
        whole.values().map(Vec::len).sum::<usize>(),
        125,
        "{whole:?}"
    );
    assert_eq!(report().blocks_broken, 0);
    let before = ground_round_the_column(&mut scene, ground);
    scene.run(|world| world.set_grid_held(common::ship_id(1), false).unwrap());
    tick_and_follow(&mut scene, &mut player, 200);
    assert!(report().blocks_broken >= 20);

    // What the server has of the pieces and of the ground under them.
    let after = ground_round_the_column(&mut scene, ground);
    let ids: Vec<GridId> = scene
        .rig
        .server
        .world()
        .grids()
        .iter()
        .filter(|(_, grid)| grid.terrain.is_none())
        .map(|(id, _)| id)
        .collect();
    let found = std::sync::Arc::new(std::sync::Mutex::new(Pieces::new()));
    let slot = std::sync::Arc::clone(&found);
    scene.run(move |world| {
        let mut pieces = Pieces::new();
        for id in ids {
            let mut grid = world.grid(id).unwrap();
            let solid = places_of_a_ship_of_5()
                .filter(|&[x, y, z]| {
                    grid.get(channel, VoxelCoordinate::new(x, y, z)).unwrap() != air
                })
                .collect();
            pieces.insert(id, solid);
        }
        *slot.lock().unwrap() = pieces;
    });
    tick_and_follow(&mut scene, &mut player, 5);
    let pieces = found.lock().unwrap().clone();
    assert!(
        pieces.values().map(Vec::len).sum::<usize>() < 125,
        "{pieces:?}"
    );
    assert_eq!(seen_by(&player), pieces);
    let planet = player
        .client()
        .world()
        .grids()
        .get(common::ship_id(0))
        .expect("the client has the planet");
    // A client holds the bricks of a planet that were changed (the rest it generates): what broke is air in them, and all they hold is what the server holds.
    let held: std::collections::BTreeSet<_> = planet
        .voxels
        .sorted_brick_coordinates()
        .into_iter()
        .collect();
    let broke: Vec<_> = before
        .iter()
        .zip(&after)
        .filter(|((_, was), (_, is))| *was != air && *is == air)
        .map(|(_, (at, _))| *at)
        .collect();
    assert!(broke.len() > 5, "{} of the ground broke", broke.len());
    for at in broke {
        assert!(
            held.contains(&at.split().0),
            "the client was not sent {at:?}"
        );
        assert_eq!(planet.voxels.get(channel, at), air, "{at:?}");
    }
    for (at, block) in after.iter().filter(|(at, _)| held.contains(&at.split().0)) {
        assert_eq!(planet.voxels.get(channel, *at), *block, "{at:?}");
    }
}
