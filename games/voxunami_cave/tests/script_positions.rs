//! What a script of Cave reads of its player: where they are in the level, in a ship and on or near a planet, as the server
//! holds it (`player_presence`'s declarations and the engine's own).

mod common;

use common::{
    FLOOR, Scene, eyes_in_the_world, player_pose, say, scene_with_a_deck, ship_id, tick_and_follow,
    walker_on_the_deck,
};
use voxel_space::{GridId, LevelIndex};
use voxunami_cave::aboard::in_voxels;

/// Three numbers a script printed as a tuple.
fn three(said: &str) -> [f64; 3] {
    let numbers: Vec<f64> = said
        .trim_matches(['(', ')'])
        .split(", ")
        .map(|number| number.parse().unwrap_or_else(|_| panic!("{said}")))
        .collect();
    numbers.try_into().unwrap_or_else(|_| panic!("{said}"))
}

fn close(first: [f64; 3], second: [f64; 3]) -> bool {
    (0..3).all(|axis| (first[axis] - second[axis]).abs() < 0.05)
}

const PLACE: &str = ">p = get_calling_player().position_in_level\n(p.x, p.y, p.z)";

#[test]
fn a_player_on_the_ground_is_in_their_level_and_in_no_ship_or_planet() {
    let mut scene = Scene::new();
    common::flat_floor(&mut scene);
    let mut player = scene
        .rig
        .join_walking([20.0, FLOOR + 8.0, 24.0], 0.5, -0.25);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(&mut scene, &mut player, 60);
    let read = three(&say(&mut scene, &mut player, PLACE));
    assert!(close(read, eyes_in_the_world(&scene, 1)), "{read:?}");
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">(get_calling_player().ship, get_calling_player().position_in_ship, get_calling_player().planet, get_calling_player().position_in_planet)"
        ),
        "(None, None, None, None)"
    );
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().level.name"),
        "'voxunami_cave:overworld'"
    );
    // (the rig is told the angles in degrees; a script reads radians)
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">(get_calling_player().yaw, get_calling_player().pitch)"
        ),
        format!(
            "({:?}, {:?})",
            0.5_f64.to_radians(),
            (-0.25_f64).to_radians()
        )
    );
    let voxel = three(&say(
        &mut scene,
        &mut player,
        ">get_calling_player().voxel_in_level",
    ));
    assert_eq!(voxel, read.map(f64::floor));
}

#[test]
fn a_player_aboard_a_ship_reads_their_place_in_it_and_in_the_level() {
    let mut scene = scene_with_a_deck();
    let mut player = walker_on_the_deck(&mut scene);
    assert_eq!(player_pose(&scene, 1).grid, ship_id(0), "aboard the deck");
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().ship.number"),
        "0"
    );
    let aboard = three(&say(
        &mut scene,
        &mut player,
        ">p = get_calling_player().position_in_ship\n(p.x, p.y, p.z)",
    ));
    assert!(
        close(aboard, in_voxels(player_pose(&scene, 1).position)),
        "{aboard:?}"
    );
    let level = three(&say(&mut scene, &mut player, PLACE));
    assert!(close(level, eyes_in_the_world(&scene, 1)), "{level:?}");
    assert!((level[1] - aboard[1]).abs() > 1.0, "the two differ");
    // their own ship needs no permission, and says who is aboard
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().ship.players == [get_calling_player()]"
        ),
        "True"
    );
    assert_eq!(
        say(&mut scene, &mut player, ">get_calling_player().ship.held"),
        "True"
    );
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().ship == server.ships.get_by_number(0)"
        ),
        "True"
    );
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">get_calling_player().planet is None"
        ),
        "True"
    );
}

#[test]
fn a_player_reads_what_they_carry_as_item_and_count() {
    let mut scene = Scene::new();
    common::flat_floor(&mut scene);
    let mut player = scene.rig.join_walking([20.0, FLOOR + 8.0, 24.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(&mut scene, &mut player, 20);
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">all(count > 0 and ':' in item for item, count in get_calling_player().inventory)"
        ),
        "True"
    );
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">type(get_calling_player().inventory).__name__"
        ),
        "'list'"
    );
}

#[test]
fn a_player_flying_near_the_planet_of_a_new_world_is_near_it() {
    // the world a new game starts in: space, with a planet (on no rail in this world)
    let (mut scene, _report) = Scene::reporting_in_a_new_world();
    scene.rig.step();
    let (planet, centre, extent) = {
        let (id, grid) = scene
            .rig
            .server
            .world()
            .grids()
            .iter()
            .find(|(_, grid)| grid.terrain.is_some() && grid.level == LevelIndex::MAIN)
            .expect("the new world has a planet");
        let extent = grid.terrain.expect("it has terrain").extent;
        (id, in_voxels(grid.pose.position), extent)
    };
    // above the farthest ground the planet makes, and inside one and a half times that
    let above = (extent.max().x() * 16) as f64 * 1.2;
    let mut player = scene
        .rig
        .join([centre[0], centre[1] + above, centre[2]], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(&mut scene, &mut player, 3);
    assert_eq!(
        player_pose(&scene, 1).grid,
        GridId::root(LevelIndex::MAIN),
        "aboard nothing"
    );
    // (what the game told them on arriving in space is not an answer to anything here)
    player.take_command_replies();
    let number = planet.get() - GridId::FIRST_ALLOCATED;
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">(get_calling_player().planet.number, get_calling_player().ship)"
        ),
        format!("({number}, None)")
    );
    let said = say(
        &mut scene,
        &mut player,
        ">get_calling_player().position_in_planet.y",
    );
    let on_it: f64 = said.parse().unwrap_or_else(|_| panic!("{said}"));
    assert!((on_it - above).abs() < 1.0, "{on_it} against {above}");
}

#[test]
fn a_ship_a_level_and_a_planet_are_kept_by_a_shared_variable_as_references_and_read_as_handles() {
    let mut scene = scene_with_a_deck();
    let mut player = walker_on_the_deck(&mut scene);
    // (one holding of each kind of thing a handle can stand for)
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">kept = server.shared_variables.create('things', {'ship': get_calling_player().ship, 'level': get_calling_player().level, 'me': get_calling_player()})"
        ),
        ""
    );
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">v = kept.get()\n(v['ship'] == server.ships.get_by_number(0), v['ship'].number, v['level'].name, v['me'] == get_calling_player())"
        ),
        "(True, 0, 'voxunami_cave:overworld', True)"
    );
    // what a reference names it asks the game about now, as any handle does
    assert_eq!(
        say(
            &mut scene,
            &mut player,
            ">v['ship'].players == [get_calling_player()]"
        ),
        "True"
    );
    // and a place in the world is still no reference
    let said = say(
        &mut scene,
        &mut player,
        ">server.shared_variables.create('spot', get_calling_player().position_in_level)",
    );
    assert_eq!(
        said,
        "TypeError: a value of type 'Position' cannot be given to the game"
    );
}
