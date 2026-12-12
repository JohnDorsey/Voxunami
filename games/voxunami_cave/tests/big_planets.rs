//! Planets as large as the real ones (`docs/specs/cosmos-spec.md`): a ship comes to rest on the ground of a planet whatever its size, and what a planet that turns and goes round
//! carries is carried however large it is. The first planet of the game is 63.7 kilometres across; the engine's limits were set for planets of that size (a planet whose middle was more than
//! 4,096 bricks from a frame's origin had no body, and a planet's sphere that carries what is near it was at most 120,000 voxels from its middle, so inside the ground of a larger planet).

mod common;

use common::{
    SEED, Scene, length, minus, player_pose, ship_id, ship_over, ship_pose, tick_and_follow,
    top_of_the_ground,
};
use game_shell::{GameContent, RawFile, RawPack};
use voxunami_cave::aboard::in_voxels;
use voxunami_cave::content::CaveContent;

/// The planet is the second ship of the world.
const BIG: u64 = 1;

/// A pack with one planet of this radius, with hills of 100 voxels on a wavelength of 4 kilometres, in the first level, `motion` being the lines of its body file that put it somewhere (a position or a rail).
fn a_planet_of(radius: f64, extent_bricks: i64, motion: &str) -> Vec<RawPack> {
    vec![RawPack {
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
        textures: Vec::new(),
        folder: "big".to_owned(),
        manifest: r#"{ "id": "big" }"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: vec![RawFile {
            name: "big".to_owned(),
            text: format!(
                r#"{{
                "level": "voxunami_cave:mini_cosmos",
                {motion}
                "terrain": {{
                    "family": "voxunami_cave:planet_v1",
                    "parameters": {{ "seed": 5, "radius": {radius}, "hill_height": 100,
                        "largest_hill_wavelength_log2": 12, "hill_octave_count": 6,
                        "cave_wavelength_log2": 5, "cave_half_thickness": 0.0 }}
                }},
                "extent_bricks": {extent_bricks},
                "surface_gravity": 9.80665
            }}"#
            ),
        }],
    }]
}

fn scene_with(pack: &[RawPack]) -> Scene {
    let mut content = CaveContent::new();
    content.apply_packs(pack).unwrap();
    let world = content.new_world(SEED);
    Scene::in_this_world(content, world)
}

/// The sizes: the first planet's, one that no frame of the old limits could hold, and the Earth's.
const SIZES: [(f64, i64); 3] = [
    (63_710.0, 2_100),
    (500_000.0, 15_800),
    (6_371_000.0, 199_500),
];

#[test]
fn a_free_ship_comes_to_rest_on_the_ground_of_a_planet_of_any_size() {
    for (radius, extent) in SIZES {
        let mut scene = scene_with(&a_planet_of(
            radius,
            extent,
            r#""position": [200000000, 0, 0],"#,
        ));
        // The highest ground under the ship's base (2 by 2 voxels, at the pole).
        let reach = radius as i128;
        let top = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .into_iter()
            .map(|(x, z)| top_of_the_ground(&mut scene, BIG, x, z, reach - 600..reach + 600))
            .max()
            .unwrap();
        let ship = ship_over(
            &mut scene,
            BIG,
            [0.0, (top + 40) as f64, 0.0],
            false,
            [0.0; 3],
            [2, 2, 2],
        );
        scene.ticks(400);
        let from_the_middle = minus(
            ship_pose(&scene, ship).position.in_voxels(),
            ship_pose(&scene, BIG).position.in_voxels(),
        );
        let height = from_the_middle[1];
        println!(
            "radius {radius}: the ground tops at {top}, the ship rests with its base at {height:.3}"
        );
        assert!(
            (height - top as f64).abs() < 0.5,
            "radius {radius}: the ship's base is at {height}, the ground's top at {top}"
        );
        let speed = length(
            scene
                .rig
                .server
                .world()
                .grids()
                .get(ship_id(ship))
                .unwrap()
                .linear_velocity
                .map(f64::from),
        );
        assert!(speed < 0.2, "radius {radius}: still going at {speed} m/s");
    }
}

/// The planet's own coordinates of a place in the world: the turn of the planet undone.
fn on_the_planet(scene: &Scene, ship: u64) -> [f64; 3] {
    let turn = ship_pose(scene, BIG).orientation.inverse().components();
    let [x, y, z, w] = turn;
    let vector = minus(
        ship_pose(scene, ship).position.in_voxels(),
        ship_pose(scene, BIG).position.in_voxels(),
    );
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let t = cross([x, y, z], vector).map(|component| 2.0 * component);
    let u = cross([x, y, z], t);
    [
        vector[0] + w * t[0] + u[0],
        vector[1] + w * t[1] + u[1],
        vector[2] + w * t[2] + u[2],
    ]
}

#[test]
fn a_raft_on_the_ground_of_a_planet_the_size_of_the_earth_that_turns_and_goes_round_is_carried_with_it()
 {
    // The Earth's size and its day (a turn in 86,164 seconds: 465 metres a second at the equator) round the home planet at 100,000 kilometres, once in 31 million seconds (20 metres a second).
    let radius = 6_371_000.0;
    let pack = a_planet_of(
        radius,
        199_500,
        r#""rail": {
            "spin": { "axis": [0, 1, 0], "period": 86164 },
            "orbit": { "around": "voxunami_cave:planet", "radius": 100000000, "period": 31000000 }
        },"#,
    );
    let mut scene = scene_with(&pack);
    scene.ticks(1);
    // Over the equator on the +x side, a little above the hills (they are 100 voxels or so each way).
    let raft = ship_over(
        &mut scene,
        BIG,
        [radius + 300.0, 0.0, 0.0],
        false,
        [0.0; 3],
        [6, 1, 6],
    );
    scene.ticks(400);
    let early = on_the_planet(&scene, raft);
    assert!(
        (radius - 250.0..radius + 250.0).contains(&early[0])
            && early[1].abs() < 40.0
            && early[2].abs() < 400.0,
        "on the ground at the equator: {early:?}"
    );
    scene.ticks(100);
    let late = on_the_planet(&scene, raft);
    println!("early {early:?} late {late:?}");
    // Five seconds later, in the planet's own coordinates, it has not moved: it is carried with the ground (left behind it would be 2,300 metres away).
    assert!(length(minus(late, early)) < 0.6, "{early:?} then {late:?}");
    // And it goes round with the ground: 465 metres a second against the planet's middle, the planet's own 20 apart.
    let world = scene.rig.server.world();
    let velocity = |number: u64| {
        world
            .grids()
            .get(ship_id(number))
            .unwrap()
            .linear_velocity
            .map(f64::from)
    };
    let relative = length(minus(velocity(raft), velocity(BIG)));
    assert!(
        (relative - 464.6).abs() < 3.0,
        "{relative} metres a second round the middle"
    );
}

#[test]
fn a_walker_dropped_over_a_planet_the_size_of_the_earth_that_goes_round_lands_where_it_was_over_it()
{
    // (A planet that goes round, at 100 metres a second: a walker left behind in nine seconds of falling would be nearly a kilometre from it. What a walker that is put in the air has
    // of the planet's turn is nothing, as a thing put there in a world with no air has, so the planet here does not turn.)
    let radius = 6_371_000.0;
    let pack = a_planet_of(
        radius,
        199_500,
        r#""rail": {
            "orbit": { "around": "voxunami_cave:planet", "radius": 100000000, "period": 6283185 }
        },"#,
    );
    let mut scene = scene_with(&pack);
    scene.ticks(1);
    let planet = ship_pose(&scene, BIG).position.in_voxels();
    // Over the equator on the +x side, 400 voxels above the nominal surface (the hills are 100 or so each way): a fall of 9 seconds.
    let mut player = scene.rig.join_walking(
        [planet[0] + radius + 400.0, planet[1], planet[2] + 0.5],
        0.0,
        0.0,
    );
    for _ in 0..200 {
        if scene.rig.server.world().entities().iter().next().is_some() {
            break;
        }
        tick_and_follow(&mut scene, &mut player, 1);
    }
    let spawned_over = minus(
        in_voxels(player_pose(&scene, 1).position),
        ship_pose(&scene, BIG).position.in_voxels(),
    );
    tick_and_follow(&mut scene, &mut player, 400);
    let pose = player_pose(&scene, 1);
    assert_eq!(pose.grid, ship_id(BIG), "aboard the planet");
    let [x, y, z] = in_voxels(pose.position);
    let distance = (x * x + y * y + z * z).sqrt();
    assert!(
        (radius - 250.0..radius + 250.0).contains(&distance),
        "{distance}"
    );
    // It landed where it was over the planet (left behind, it would be nine seconds of the planet's going, nearly a kilometre, from there).
    println!("spawned over {spawned_over:?}, landed at {x} {y} {z}");
    assert!(
        (y - spawned_over[1]).abs() < 50.0
            && (z - spawned_over[2]).abs() < 50.0
            && (x - spawned_over[0]).abs() < 600.0,
        "landed at {x} {y} {z}, spawned over {spawned_over:?}"
    );
}
