//! The proof of `docs/specs/rail-messages-spec.md`, section 3: **a client ends every tick holding the same place for a ship on a rail as it would have been sent.** A real server and
//! real clients run the same scripted world twice, once sending every place in every tick and once telling the clients the rails and the clock; the views the clients have, tick by
//! tick, are equal. The script has a planet and a moon on rails, a client that joins in the middle, a rail that is set, a clock that jumps, and a moon taken off its rail.

use end_to_end_tests::{Fixture, game_id, replay_player};
use protocol::{GridRail, ServerMessage};
use server::test_support::{ScriptedLogic, jump_the_date};
use server::{ServerConfig, ServerWorld};
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LevelIndex, Orientation, WorldPosition,
};
use world_storage::GridTerrain;
use world_storage::rail::{Centre, Orbit, Rail, Spin};
use world_storage::test_support::{ALL_PLUGINS, Game, brick, id};

const TICKS: u64 = 1_000;
const JOINS_AT: u64 = 300;
const RAIL_SET_AT: u64 = 500;
const RATE_SET_AT: u64 = 250;
const RATE_ENDS_AT: u64 = 350;
const A_MILLION: u64 = 1_000_000;
const CLOCK_JUMPS_AT: u64 = 700;
const DATE_SET_BACK_AT: u64 = 800;
const MOON_LEAVES_ITS_RAIL_AT: u64 = 900;

fn planet() -> GridId {
    GridId::new(GridId::FIRST_ALLOCATED)
}

fn moon() -> GridId {
    GridId::new(GridId::FIRST_ALLOCATED + 1)
}

fn planet_rail(radius: f64) -> Rail {
    Rail {
        spin: Some(Spin::new([0.0, 1.0, 0.0], 3600.0, 0.5).unwrap()),
        orbit: Some(
            Orbit::new(
                Centre::Point([1000.0, 0.0, -50.0]),
                [0.0, 1.0, 0.0],
                radius,
                400.0,
                1.0,
            )
            .unwrap(),
        ),
    }
}

fn moon_rail() -> Rail {
    Rail {
        spin: None,
        orbit: Some(Orbit::new(Centre::Grid(planet()), [0.0, 1.0, 0.0], 3.0e5, 90.0, 0.0).unwrap()),
    }
}

fn make_body(world: &mut ServerWorld, rail: Rail) {
    let body = world
        .create_grid(
            LevelIndex::MAIN,
            GridPose::new(
                WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
                Orientation::IDENTITY,
            ),
        )
        .unwrap();
    let generator = world
        .data()
        .main()
        .terrain
        .generators()
        .runtime_id(&id("base_terrain:flat_v1"))
        .unwrap();
    world
        .set_grid_terrain(
            body,
            GridTerrain {
                generator,
                extent: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                mass: 1.0e18,
                atmosphere_radius: 0.0,
            },
        )
        .unwrap();
    world.set_grid_rail(body, Some(rail)).unwrap();
}

fn script() -> ScriptedLogic {
    ScriptedLogic::new().on_tick(|tick, world| match tick.get() {
        3 => {
            world.set_placing_every_level(true);
            // (The players are out in the level, which holds a rate back; this is about what the clients are told.)
            world.set_ignoring_what_holds_the_rate(true);
            make_body(world, planet_rail(2.0e6));
            make_body(world, moon_rail());
        }
        RAIL_SET_AT => world
            .set_grid_rail(planet(), Some(planet_rail(3.0e6)))
            .unwrap(),
        RATE_SET_AT => world.set_time_rate(A_MILLION),
        RATE_ENDS_AT => world.set_time_rate(1),
        CLOCK_JUMPS_AT => jump_the_date(world, 123_456),
        DATE_SET_BACK_AT => world.set_date(-5_000_000),
        MOON_LEAVES_ITS_RAIL_AT => world.set_grid_rail(moon(), None).unwrap(),
        _ => {}
    })
}

struct Run {
    /// The views of the player that was there from the start, after each tick.
    first: Vec<client::ViewSummary>,
    /// The views of the player that joined in the middle.
    second: Vec<client::ViewSummary>,
    /// What the first player's connection carried, as a recording of it.
    recording: Vec<u8>,
    clocks: Vec<i64>,
}

fn run(rails_to_clients: bool) -> Run {
    let game = Game::new(&ALL_PLUGINS);
    let world = game.new_world();
    let mut config = ServerConfig::new(game_id());
    config.rails_to_clients = rails_to_clients;
    let mut fixture = Fixture::with_logic(game, world, config, script());
    let (mut first, recording) = fixture.join_recorded(&ALL_PLUGINS);
    first.watch(BrickBox::around(brick(0, 0, 0), 1));
    let mut second = None;
    let mut clocks = Vec::new();
    for tick in 0..TICKS {
        if tick == JOINS_AT {
            let mut player = fixture.join(&ALL_PLUGINS);
            player.watch(BrickBox::around(brick(0, 0, 0), 1));
            second = Some(player);
        }
        fixture.step();
        first.catch_up().unwrap();
        if let Some(player) = second.as_mut() {
            player.catch_up().unwrap();
        }
        clocks.push(first.client.world().sky_date());
    }
    Run {
        first: first.summaries,
        second: second.expect("it joined").summaries,
        recording: recording.contents(),
        clocks,
    }
}

fn poses(summary: &client::ViewSummary) -> Vec<(GridId, GridPose)> {
    summary
        .grids
        .iter()
        .map(|grid| (grid.id, grid.pose))
        .collect()
}

#[test]
fn clients_told_the_rails_hold_every_tick_the_places_clients_sent_every_place_hold() {
    let sent = run(false);
    let told = run(true);
    assert_eq!(sent.first.len(), told.first.len());
    assert_eq!(sent.second.len(), told.second.len());
    // The planets are there in the views at all (the comparison is no proof of an empty view), and they move.
    assert_eq!(poses(sent.first.last().unwrap()).len(), 2);
    assert!(
        poses(&sent.first[10]) != poses(&sent.first[60]),
        "the planet moves"
    );
    // The date is the same on both, it jumped, and it was set to before the world began.
    assert!(told.clocks.iter().any(|date| *date < -4_000_000));
    assert_eq!(sent.clocks, told.clocks);
    // In the time warp it goes a million ticks a tick (and nothing was said of the date, only of the rate: the clients counted).
    let by = |clocks: &[i64], tick: usize| clocks[tick] - clocks[tick - 1];
    assert_eq!(by(&told.clocks, 200), 1);
    assert_eq!(by(&told.clocks, 260), A_MILLION.cast_signed());
    assert_eq!(by(&told.clocks, 310), A_MILLION.cast_signed());
    assert_eq!(by(&told.clocks, 360), 1);
    assert!(
        told.clocks
            .windows(2)
            .any(|pair| pair[1] > pair[0] + 100_000),
        "the clock jumped"
    );
    for (tick, (a, b)) in sent.first.iter().zip(&told.first).enumerate() {
        assert_eq!(a, b, "the first player, view {tick}");
    }
    for (tick, (a, b)) in sent.second.iter().zip(&told.second).enumerate() {
        assert_eq!(a, b, "the player that joined, view {tick}");
    }
}

#[test]
fn a_replay_of_a_client_that_was_told_the_rails_rebuilds_every_view_it_had() {
    let told = run(true);
    let mut replayed = replay_player(told.recording.clone(), &ALL_PLUGINS).unwrap();
    // A replay signals its end as a closed connection.
    let _ = replayed.catch_up();
    assert_eq!(replayed.summaries, told.first);
}

#[test]
fn telling_the_rails_sends_less_than_sending_every_place() {
    let sent = run(false);
    let told = run(true);
    let (sent_bytes, told_bytes) = (sent.recording.len(), told.recording.len());
    println!(
        "bytes one client was sent in {TICKS} ticks, with two bodies on rails: every place {sent_bytes}, the rails once {told_bytes} ({} fewer)",
        sent_bytes - told_bytes
    );
    assert!(told_bytes < sent_bytes);
    // The messages themselves: rails told by name, no place after them.
    let mut reader = replay::ReplayReader::new(std::io::Cursor::new(told.recording)).unwrap();
    let mut rails: Vec<GridRail> = Vec::new();
    let mut changed_after_the_first_tick = 0;
    let mut tick = 0;
    while let Some(frame) = reader.next_frame().unwrap() {
        match ServerMessage::decode(&frame).unwrap() {
            ServerMessage::GridRails(entries) => rails.extend(entries),
            ServerMessage::GridsChanged(_) if tick > 10 => changed_after_the_first_tick += 1,
            ServerMessage::TickCompleted { .. } => tick += 1,
            _ => {}
        }
    }
    // The planet (first told, then its rail set), the moon (told, then taken off its rail).
    assert_eq!(
        rails.len(),
        4,
        "{:?}",
        rails
            .iter()
            .map(|entry| (entry.id, entry.rail.is_some()))
            .collect::<Vec<_>>()
    );
    assert_eq!(changed_after_the_first_tick, 0);
}
