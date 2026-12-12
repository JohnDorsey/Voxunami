//! Ships in the level `voxunami_cave:cosmos` (`docs/specs/cosmos-spec.md`): what a rocket does at the size and speed of the real Earth, which is what the level is for. A ship in a circle about the
//! Earth goes on round it while the Earth goes round the Sun at 30 kilometres a second; a ship at rest on the ground of the Earth, which turns at 465 metres a second at the equator and goes round the
//! Sun, is carried with it and rises from it when its engines push; and one that has left the sphere that the Earth carries goes on in orbit.

mod common;

use common::{Scene, length, minus, ship_id};
use game_shell::GameDefinition;
use server::GridView;
use voxel_space::{GridId, GridPose, Orientation, VoxelCoordinate};
use voxunami_cave::content::{CaveContent, cosmos_id};
use voxunami_cave::game::Cave;

/// A new world, for the level of the solar system.
fn a_scene() -> Scene {
    Scene::in_the_world_of_the_game()
}

/// The ship that is the body of this name (the number of the ship, counted from the first ship made).
fn body(scene: &Scene, name: &str) -> u64 {
    let world = scene.rig.server.world();
    let generator = world
        .main()
        .terrain
        .generators()
        .runtime_id(&format!("voxunami_cave:cosmos_{name}").parse().unwrap())
        .expect("the body has a generator");
    world
        .grids()
        .iter()
        .find(|(_, ship)| {
            ship.terrain
                .is_some_and(|terrain| terrain.generator == generator)
        })
        .map(|(id, _)| id.get() - GridId::FIRST_ALLOCATED)
        .expect("the body is a ship")
}

fn position_of(scene: &Scene, number: u64) -> [f64; 3] {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(number))
        .unwrap()
        .pose
        .position
        .in_voxels()
}

fn velocity_of(scene: &Scene, number: u64) -> [f64; 3] {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(number))
        .unwrap()
        .linear_velocity
        .map(f64::from)
}

/// Makes a cube of stone of this many voxels in the level of the solar system, at `offset` from the middle of the body `from` (the world's axes) and with that body's speed and `extra` more, free.
fn cube_near(scene: &mut Scene, from: u64, offset: [f64; 3], extra: [f64; 3], side: i128) -> u64 {
    let content = CaveContent::new();
    let number = scene.rig.server.world().grids().iter().count() as u64;
    scene.run(move |world| {
        let level = world
            .data()
            .level_index(&cosmos_id())
            .expect("the world has the level");
        let centre = world.data().grids().get(ship_id(from)).unwrap();
        let (place, speed) = (centre.pose.position, centre.linear_velocity);
        let grid = world
            .create_grid(
                level,
                GridPose::new(place.translated(offset), Orientation::IDENTITY),
            )
            .unwrap();
        let mut view = world.grid(grid).unwrap();
        for x in 0..side {
            for y in 0..side {
                for z in 0..side {
                    view.set(
                        content.block_channel(),
                        VoxelCoordinate::new(x, y, z),
                        content.blocks.stone,
                    )
                    .unwrap();
                }
            }
        }
        let velocity = [0, 1, 2].map(|axis| speed[axis] + extra[axis]);
        world.set_grid_velocity(grid, velocity, [0.0; 3]).unwrap();
    });
    number
}

#[test]
fn a_ship_in_a_circle_about_the_earth_goes_on_round_it_while_the_earth_goes_round_the_sun_at_thirty_kilometres_a_second()
 {
    let mut scene = a_scene();
    let earth = body(&scene, "earth");
    scene.ticks(2);
    // 400 kilometres up (a low orbit, outside what the Earth carries, which is 120 kilometres of height) and going at the speed of a circle there: the square root of GM over the distance.
    let distance = 6_371_000.0 + 400_000.0;
    let gm = Cave::gravity().pull_strength
        * scene
            .rig
            .server
            .world()
            .grids()
            .get(ship_id(earth))
            .unwrap()
            .mass;
    let speed = (gm / distance).sqrt();
    assert!((speed - 7_672.0).abs() < 5.0, "{speed}");
    let ship = cube_near(
        &mut scene,
        earth,
        [0.0, distance, 0.0],
        [speed, 0.0, 0.0],
        2,
    );
    let mut worst: f64 = 0.0;
    let mut lowest = f64::MAX;
    let mut highest: f64 = 0.0;
    for tick in 0..1200 {
        scene.ticks(1);
        if tick % 20 == 19 {
            let apart = minus(position_of(&scene, ship), position_of(&scene, earth));
            let here = length(apart);
            lowest = lowest.min(here);
            highest = highest.max(here);
            let relative = length(minus(velocity_of(&scene, ship), velocity_of(&scene, earth)));
            worst = worst.max((relative - speed).abs());
        }
    }
    // A minute of play (a twelfth of an orbit of 92 minutes... a ninth): still 400 kilometres up, within a kilometre, and still going at the speed of the circle against the Earth, within a
    // metre a second (the Sun's pull and the Moon's change a circle by a few metres in a minute at the most).
    println!(
        "distance from the Earth's middle {lowest} to {highest}, speed against the Earth off by {worst}"
    );
    assert!((lowest - distance).abs() < 1_000.0 && (highest - distance).abs() < 1_000.0);
    assert!(worst < 3.0, "{worst} metres a second");
}

/// A deck of stone, 8 by 1 by 8, lying on the Earth's ground at its pole (the planet's own +y axis), turned as the Earth is and going as the ground there does, free. Its number.
fn a_deck_on_the_earth(scene: &mut Scene, earth: u64) -> u64 {
    let heights = 6_371_000 - 12_000..6_371_000 + 12_000;
    let top = [(0, 0), (7, 0), (0, 7), (7, 7)]
        .into_iter()
        .map(|(x, z)| common::top_of_the_ground(scene, earth, x, z, heights.clone()))
        .max()
        .unwrap();
    let content = CaveContent::new();
    let number = scene.rig.server.world().grids().iter().count() as u64;
    scene.run(move |world| {
        let level = world.data().level_index(&cosmos_id()).unwrap();
        let planet = world.data().grids().get(ship_id(earth)).unwrap().clone();
        let place = planet
            .pose
            .local_to_world(voxel_space::WorldPosition::from_voxels([
                0.0,
                top as f64 + 1.0,
                0.0,
            ]))
            .unwrap();
        let grid = world
            .create_grid(level, GridPose::new(place, planet.pose.orientation))
            .unwrap();
        let mut view = world.grid(grid).unwrap();
        for x in 0..8 {
            for z in 0..8 {
                view.set(
                    content.block_channel(),
                    VoxelCoordinate::new(x, 0, z),
                    content.blocks.stone,
                )
                .unwrap();
            }
        }
        world
            .set_grid_velocity(grid, planet.linear_velocity.map(f64::from), [0.0; 3])
            .unwrap();
    });
    number
}

/// Where the Earth's own +y axis is in the world: the way up at the pole.
fn up_at_the_pole(scene: &Scene, earth: u64) -> [f64; 3] {
    let orientation = scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(earth))
        .unwrap()
        .pose
        .orientation
        .components();
    let [x, y, z, w] = orientation;
    // The turn of (0, 1, 0) by the quaternion.
    [
        2.0 * (x * y - w * z),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z + w * x),
    ]
}

#[test]
fn a_ship_pushed_up_from_the_ground_of_the_earth_crosses_the_edge_of_what_the_earth_carries_without_a_jump_and_climbs_as_high_as_the_pull_says()
 {
    let mut scene = a_scene();
    let earth = body(&scene, "earth");
    scene.ticks(2);
    let deck = a_deck_on_the_earth(&mut scene, earth);
    let gm = Cave::gravity().pull_strength
        * scene
            .rig
            .server
            .world()
            .grids()
            .get(ship_id(earth))
            .unwrap()
            .mass;
    let mass = scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(deck))
        .unwrap()
        .mass;
    // At rest on the ground first (a second of ticks), the ground of a planet that turns and goes round.
    scene.ticks(20);
    let from_the_earth = |scene: &Scene| minus(position_of(scene, deck), position_of(scene, earth));
    let rest = length(from_the_earth(&scene));
    assert!(
        (rest - 6_371_000.0).abs() < 12_000.0,
        "at rest on the ground: {rest} from the middle"
    );
    // Pushed with twice its weight straight up for 170 seconds (a net upward pull of about one g: 140 kilometres up and 1.7 kilometres a second by then), and let go.
    let weight = mass * gm / (rest * rest);
    let mut path = Vec::new();
    let mut at_cutoff = None;
    let mut highest: f64 = 0.0;
    for tick in 0..8_000 {
        let up = up_at_the_pole(&scene, earth);
        let pushing = tick < 3_400;
        if pushing {
            let force = up.map(|part| part * 2.0 * weight);
            scene.run(move |world| world.apply_grid_force(ship_id(deck), force, None).unwrap());
        } else {
            scene.ticks(1);
        }
        let apart = from_the_earth(&scene);
        path.push(apart);
        highest = highest.max(length(apart));
        if tick == 3_399 {
            let relative = minus(velocity_of(&scene, deck), velocity_of(&scene, earth));
            at_cutoff = Some((length(apart), length(relative)));
        }
        // At the top: stop when it has begun to fall.
        if tick > 3_500 && length(apart) < highest - 500.0 {
            break;
        }
    }
    let (r, v) = at_cutoff.unwrap();
    println!(
        "cutoff at {:.0} m up going {v:.1} m/s; highest {:.0} m up",
        r - 6_371_000.0,
        highest - 6_371_000.0
    );
    assert!(
        r - 6_371_000.0 > 125_000.0,
        "past the edge of what the Earth carries (120 kilometres): {r}"
    );
    // The highest point of a straight climb: twice the semi-major axis of the radial orbit that the energy says, 2 / (2 / r - v^2 / GM).
    let semi_major_axis = 1.0 / (2.0 / r - v * v / gm);
    let predicted = 2.0 * semi_major_axis;
    println!("predicted {:.0} m up", predicted - 6_371_000.0);
    assert!(
        (highest - predicted).abs() < 500.0,
        "highest {highest} where {predicted} is predicted"
    );
    // No jump on the way: the path from the Earth's middle is smooth, a second difference of a few metres at most (the push is 20 metres a second a second and a tick is 0.05 seconds:
    // a tenth of a metre; a speed that was taken wrong across the edge of the Earth's sphere would be 1,500 metres).
    let kink = common::greatest_kink(&path);
    assert!(
        kink < 2.0,
        "the path from the Earth's middle bends by {kink} metres in a tick"
    );
}
