//! How a client follows a stream of server messages, checked against a hand-made server so each
//! rule and each failure can be provoked exactly.

use std::sync::Arc;

use client::{Client, ClientError, ClientEvent, Handshake, HandshakeProgress};
use identity::Identity;
use protocol::{
    ClientId, ClientMessage, GeneratorAssignment, Nickname, PROTOCOL_VERSION, PlayerKey,
    ServerMessage, Speaker, Tick, VoxelChange, Welcome,
};
use region_octree::BrickCube;
use transport::Connection;
use transport::loopback::{LoopbackConnection, loopback_pair};
use voxel_grid::Brick;
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LevelIndex, LocalVoxelIndex, Orientation,
    VoxelCoordinate, WorldPosition,
};
use world_storage::TranslationError;
use world_storage::test_support::{ALL_PLUGINS, Game, Plugin, brick, id};

fn game_id() -> namespaced_id::NamespacedId {
    id("test_game:game")
}

fn identity() -> Identity {
    Identity::from_secret([3; 32])
}

fn welcome(game: &Game, tick: u64) -> ServerMessage {
    ServerMessage::Welcome(Welcome {
        protocol_version: PROTOCOL_VERSION,
        game: game_id(),
        client: ClientId::new(7),
        nickname: Nickname::parse("Alex_Smith").unwrap(),
        ticks_per_second: 20,
        tick: Tick::new(tick),
        sky_date: (1_000 + tick).cast_signed(),
        sky_calendar: None,
        world_description: game
            .new_world()
            .describe(&game.registries())
            .expect("the fixture world can be described"),
        package: Vec::new(),
    })
}

/// A client connected to a server the test plays by hand.
struct Rig {
    /// The game the pretend server runs: all plugins.
    game: Game,
    /// The game the client runs, whose registries show how the client names what it was sent.
    client_game: Game,
    server: LoopbackConnection,
    client: Client<LoopbackConnection>,
}

impl Rig {
    fn new() -> Self {
        Self::with_plugins(&ALL_PLUGINS)
    }

    fn with_plugins(plugins: &[Plugin]) -> Self {
        // The server side always runs the full game; the client may have fewer plugins.
        Self::with_games(&ALL_PLUGINS, plugins)
    }

    /// A client of plugins `client_plugins` joined to a pretend server of plugins `server_plugins`.
    fn with_games(server_plugins: &[Plugin], client_plugins: &[Plugin]) -> Self {
        let plugins = client_plugins;
        let server_game = Game::new(server_plugins);
        let (client_end, mut server) = loopback_pair();
        let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
        let hello = ClientMessage::decode(&server.receive().unwrap().unwrap()).unwrap();
        assert_eq!(
            hello,
            ClientMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
                game: game_id(),
                player_key: identity().player_key(),
                nickname: "Alex Smith".to_owned(),
            }
        );
        server.send(welcome(&server_game, 4).encode()).unwrap();
        let HandshakeProgress::Welcomed(welcomed) = handshake.poll().unwrap() else {
            panic!("the welcome was sent");
        };
        let mut client_game = Game::new(plugins);
        let (client, _) = welcomed.finish(client_game.load_context()).unwrap();
        Self {
            game: server_game,
            client_game,
            server,
            client,
        }
    }

    fn send(&mut self, message: ServerMessage) {
        self.server.send(message.encode()).unwrap();
    }

    fn tick(&mut self, number: u64) {
        self.send(ServerMessage::TickCompleted {
            tick: Tick::new(number),
        });
    }

    /// Watches the region around the origin, as the first tick after the welcome (tick 5).
    fn watch_origin(&mut self, radius: u32) {
        self.send(ServerMessage::InterestChanged {
            level: LevelIndex::MAIN,
            region: BrickBox::around(BrickCoordinate::ORIGIN, radius),
            free: Vec::new(),
            assignments: vec![assignment_everywhere(0)],
        });
        self.tick(5);
        self.client.poll_tick().unwrap().unwrap();
    }

    fn edited_brick(&self, at: [i128; 3], block: &str) -> Arc<Brick> {
        let mut world = self.game.new_world();
        self.game.set_block(&mut world, at, block);
        let coordinate = VoxelCoordinate::new(at[0], at[1], at[2]).split().0;
        Arc::clone(world.main().overrides.brick(coordinate).unwrap())
    }
}

fn assignment_everywhere(generator: u32) -> GeneratorAssignment {
    GeneratorAssignment {
        cube: BrickCube::new(BrickCoordinate::new(0, 0, 0), 3).unwrap(),
        generator: Some(generator),
    }
}

#[test]
fn the_client_knows_the_clock_of_the_world_from_the_welcome_and_counts_it_a_tick_at_a_time() {
    let mut rig = Rig::new();
    // (The welcome of the rig is at tick 4, when the world's clock was 1,004.)
    assert_eq!(rig.client.world().sky_date(), 1_004);
    assert_eq!(rig.client.world().tick(), Tick::new(4));
    rig.tick(5);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().sky_date(), 1_005);
    for number in 6..=9 {
        rig.tick(number);
        rig.client.poll_tick().unwrap().unwrap();
    }
    assert_eq!(rig.client.world().sky_date(), 1_009);
    // A tick out of order is refused and does not move the clock.
    rig.tick(12);
    assert!(rig.client.poll_tick().is_err());
    assert_eq!(rig.client.world().sky_date(), 1_009);
}

#[test]
fn the_client_counts_the_sky_date_by_the_rate_the_server_set_and_takes_a_date_that_is_set() {
    let mut rig = Rig::new();
    assert_eq!(rig.client.world().sky_rate(), 1);
    // A rate takes hold at the end of the tick it is told in.
    rig.send(ServerMessage::TimeRateSet { rate: 1_000 });
    rig.tick(5);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().sky_rate(), 1_000);
    assert_eq!(rig.client.world().sky_date(), 1_004 + 1_000);
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().sky_date(), 1_004 + 2_000);
    // A date that is set in a tick is the date of the end of it, and the rate goes on from there.
    rig.send(ServerMessage::SkyDateSet { sky_date: -50 });
    rig.tick(7);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().sky_date(), -50);
    rig.tick(8);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().sky_date(), 950);
    // Nothing: the sky stands.
    rig.send(ServerMessage::TimeRateSet { rate: 0 });
    rig.tick(9);
    rig.client.poll_tick().unwrap().unwrap();
    rig.tick(10);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().sky_date(), 950);
    assert_eq!(rig.client.world().sky_rate(), 0);
}

#[test]
fn connecting_sends_hello_waits_for_the_welcome_and_loads_the_world() {
    let game = Game::new(&ALL_PLUGINS);
    let (client_end, mut server) = loopback_pair();
    let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
    // Nothing from the server yet: still waiting.
    let handshake = match handshake.poll().unwrap() {
        HandshakeProgress::Waiting(handshake) => handshake,
        HandshakeProgress::Welcomed(_) => panic!("no welcome was sent"),
    };
    server.send(welcome(&game, 41).encode()).unwrap();
    let HandshakeProgress::Welcomed(welcomed) = handshake.poll().unwrap() else {
        panic!("the welcome arrived");
    };
    assert_eq!(welcomed.world_seed().unwrap(), 0xFEED_FACE);
    assert_eq!(welcomed.welcome().client, ClientId::new(7));

    let mut client_game = Game::new(&ALL_PLUGINS);
    let (client, report) = welcomed.finish(client_game.load_context()).unwrap();
    assert!(report.missing_content.is_empty());
    let world = client.world();
    assert_eq!(world.tick(), Tick::new(41));
    assert_eq!(world.watched(), None);
    assert_eq!(world.server_info().game, game_id());
    assert_eq!(world.server_info().client, ClientId::new(7));
    assert_eq!(
        world.server_info().nickname.as_str(),
        "Alex_Smith",
        "what the server made of the name asked for, not what was asked for"
    );
    assert_eq!(world.server_info().ticks_per_second, 20);
    assert!(world.verifies_edit_digests());
    assert_eq!(world.world().world_seed, 0xFEED_FACE);
}

#[test]
fn a_refusal_a_wrong_first_message_and_a_wrong_version_fail_the_handshake() {
    let game = Game::new(&ALL_PLUGINS);
    let outcome = |frame: Vec<u8>| {
        let (client_end, mut server) = loopback_pair();
        let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
        server.send(frame).unwrap();
        handshake.poll().expect_err("the handshake fails")
    };
    assert!(matches!(
        outcome(ServerMessage::Disconnected { reason: "full".to_owned() }.encode()),
        ClientError::DisconnectedByServer(reason) if reason == "full"
    ));
    assert!(matches!(
        outcome(ServerMessage::TickCompleted { tick: Tick::new(1) }.encode()),
        ClientError::UnexpectedMessage(_)
    ));
    assert!(matches!(outcome(vec![250]), ClientError::Protocol(_)));

    // A welcome in a protocol version this program does not speak is refused at `finish`.
    let ServerMessage::Welcome(mut stale) = welcome(&game, 0) else {
        unreachable!()
    };
    stale.protocol_version = PROTOCOL_VERSION + 1;
    let (client_end, mut server) = loopback_pair();
    let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
    server.send(ServerMessage::Welcome(stale).encode()).unwrap();
    let HandshakeProgress::Welcomed(welcomed) = handshake.poll().unwrap() else {
        panic!("welcomed")
    };
    let error = welcomed
        .finish(Game::new(&ALL_PLUGINS).load_context())
        .err()
        .unwrap();
    assert!(
        matches!(error, ClientError::UnsupportedProtocolVersion(v) if v == PROTOCOL_VERSION + 1)
    );

    // A garbage description is a failure to load, not a panic.
    let ServerMessage::Welcome(mut broken) = welcome(&game, 0) else {
        unreachable!()
    };
    broken.world_description = vec![1, 2, 3];
    let (client_end, mut server) = loopback_pair();
    let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
    server
        .send(ServerMessage::Welcome(broken).encode())
        .unwrap();
    let HandshakeProgress::Welcomed(welcomed) = handshake.poll().unwrap() else {
        panic!("welcomed")
    };
    assert!(welcomed.world_seed().is_err());

    // The server vanishing mid-handshake.
    let (client_end, server) = loopback_pair();
    let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
    drop(server);
    assert!(matches!(
        handshake.poll().err().unwrap(),
        ClientError::ConnectionClosed
    ));
}

#[test]
fn a_tick_is_applied_only_when_all_of_it_has_arrived() {
    let mut rig = Rig::new();
    rig.send(ServerMessage::InterestChanged {
        level: LevelIndex::MAIN,
        region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
        free: Vec::new(),
        assignments: vec![assignment_everywhere(0)],
    });
    // Half a tick: the message is held back, the view unchanged.
    assert_eq!(rig.client.poll_tick().unwrap(), None);
    assert_eq!(rig.client.world().watched(), None);
    rig.tick(5);
    let update = rig.client.poll_tick().unwrap().expect("the tick completed");
    assert_eq!(update.tick, Tick::new(5));
    assert_eq!(
        update.events,
        [ClientEvent::WatchedRegionChanged {
            level: LevelIndex::MAIN,
            region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
            free: Vec::new(),
        }]
    );
    assert_eq!(rig.client.world().tick(), Tick::new(5));
    assert_eq!(rig.client.poll_tick().unwrap(), None);
    // Several ticks arrive together and are applied one poll at a time.
    rig.tick(6);
    rig.tick(7);
    assert_eq!(rig.client.poll_tick().unwrap().unwrap().tick, Tick::new(6));
    assert_eq!(rig.client.poll_tick().unwrap().unwrap().tick, Tick::new(7));
}

#[test]
fn the_client_generates_terrain_where_the_server_named_a_generator() {
    let mut rig = Rig::new();
    let before = rig
        .client
        .world()
        .world()
        .main()
        .effective_brick(brick(0, 0, 0));
    assert!(matches!(before, world_storage::BrickSource::Unassigned));
    rig.watch_origin(1);
    let after = rig
        .client
        .world()
        .world()
        .main()
        .effective_brick(brick(0, 0, 0));
    let world_storage::BrickSource::Generated(generated) = after else {
        panic!("{after:?}");
    };
    // Flat terrain at height 10: stone at the bottom of brick (0, 0, 0), air above the surface.
    let block = rig
        .client
        .world()
        .world()
        .main()
        .overrides
        .layout()
        .channel_index(&id("core:block"))
        .unwrap();
    assert_eq!(
        generated.get(block, LocalVoxelIndex::new(3, 0, 3)),
        rig.game.raw_block("base_blocks:stone")
    );
    assert_eq!(
        generated.get(block, LocalVoxelIndex::new(3, 20, 3)),
        rig.game.raw_block("base_blocks:air")
    );
}

/// A watch of the region around `at`, as the server answers one: the default generator (0) for every cube of level 3 that covers it, or `other` for the first.
fn watch_around(rig: &mut Rig, at: BrickCoordinate, other: Option<u32>) {
    let region = BrickBox::around(at, 2);
    let assignments = BrickCube::covering(region, 3)
        .enumerate()
        .map(|(index, cube)| GeneratorAssignment {
            cube,
            generator: Some(match other {
                Some(generator) if index == 0 => generator,
                _ => 0,
            }),
        })
        .collect();
    rig.send(ServerMessage::InterestChanged {
        level: LevelIndex::MAIN,
        region,
        free: Vec::new(),
        assignments,
    });
}

#[test]
fn what_the_view_kept_for_the_terrain_is_kept_when_a_watch_tells_the_default_and_not_when_it_tells_another_generator()
 {
    // A view keeps what it worked out for one version of the terrain ([`WorldTerrain::version`]): the answers of `may_show`, for a hundred thousand cubes. The server
    // answers every watch with the generator of every cube that covers the region, and nearly all of them are the default, so a flight that watches somewhere new at
    // every brick must not make a new version of the terrain at every brick, or the view is worked out from nothing each time.
    let mut rig = Rig::new();
    let version = |rig: &Rig| rig.client.world().world().main().terrain.version();
    watch_around(&mut rig, BrickCoordinate::ORIGIN, None);
    rig.tick(5);
    rig.client.poll_tick().unwrap().unwrap();
    let kept = version(&rig);
    // Somewhere new, which is cubes it has no word of, and some that it has.
    for step in 1..=6 {
        watch_around(&mut rig, BrickCoordinate::new(0, 4 * step, 0), None);
        rig.tick(5 + step as u64);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(version(&rig), kept, "after {step} watches");
    }
    // A cube of the other generator (1: the one of the fancy terrain) is another matter, and one that is told once more is not.
    watch_around(&mut rig, BrickCoordinate::new(0, 40, 0), Some(1));
    rig.tick(12);
    rig.client.poll_tick().unwrap().unwrap();
    let after_another = version(&rig);
    assert!(after_another > kept);
    watch_around(&mut rig, BrickCoordinate::new(0, 40, 0), Some(1));
    rig.tick(13);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(version(&rig), after_another);
}

#[test]
fn edited_bricks_replace_generated_terrain_and_edits_change_them() {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    let marble = rig.game.raw_block("fancy_blocks:marble");
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        contents: Arc::clone(&contents),
    });
    rig.tick(6);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [ClientEvent::BrickChanged {
            grid: GridId::MAIN,
            brick: brick(0, 0, 0)
        }]
    );
    let layout = Arc::clone(rig.client.world().world().main().overrides.layout());
    let block_channel = layout.channel_index(&id("core:block")).unwrap();
    let held = rig
        .client
        .world()
        .world()
        .main()
        .overrides
        .brick(brick(0, 0, 0))
        .unwrap();
    assert_eq!(**held, *contents);
    assert_eq!(
        held.get(block_channel, VoxelCoordinate::new(1, 2, 3).split().1),
        marble
    );

    // An edit on top, with the server's digest of the result.
    let mut edited = (*contents).clone();
    let dirt = rig.game.raw_block("base_blocks:dirt");
    let voxel = VoxelCoordinate::new(9, 9, 9).split().1;
    edited.set(block_channel, voxel, dirt);
    rig.send(ServerMessage::VoxelEdits {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        changes: vec![VoxelChange {
            voxel,
            channel: block_channel.get() as u16,
            value: dirt,
        }],
        resulting_digest: edited.content_digest(),
    });
    rig.tick(7);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        **rig
            .client
            .world()
            .world()
            .main()
            .overrides
            .brick(brick(0, 0, 0))
            .unwrap(),
        edited
    );
}

#[test]
fn moving_the_watched_region_forgets_bricks_left_behind_and_keeps_the_rest() {
    let mut rig = Rig::new();
    rig.watch_origin(2);
    for at in [[1, 2, 3], [40, 2, 3], [-60, 2, 3]] {
        let coordinate = VoxelCoordinate::new(at[0], at[1], at[2]).split().0;
        let contents = rig.edited_brick(at, "fancy_blocks:marble");
        rig.send(ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: coordinate,
            contents,
        });
    }
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().world().main().overrides.brick_count(), 3);

    // Bricks (0), (1) and (-2) were edited; the new region spans x = 0..=4, so (-2) is left behind.
    rig.send(ServerMessage::InterestChanged {
        level: LevelIndex::MAIN,
        region: BrickBox::new(brick(0, -2, -2), brick(4, 2, 2)).unwrap(),
        free: Vec::new(),
        assignments: vec![],
    });
    rig.tick(7);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        rig.client
            .world()
            .world()
            .main()
            .overrides
            .sorted_brick_coordinates(),
        [brick(0, 0, 0), brick(1, 0, 0)]
    );
}

/// Tells the client that it now watches `region` of the main level and the free regions, and sends the edited bricks (given by a voxel in each) and completes the tick.
fn watch_with_free(
    rig: &mut Rig,
    region: BrickBox,
    free: &[BrickBox],
    edited: &[[i128; 3]],
    tick: u64,
) {
    rig.send(ServerMessage::InterestChanged {
        level: LevelIndex::MAIN,
        region,
        free: free.to_vec(),
        assignments: vec![],
    });
    for &at in edited {
        rig.send(ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: VoxelCoordinate::new(at[0], at[1], at[2]).split().0,
            contents: rig.edited_brick(at, "fancy_blocks:marble"),
        });
    }
    rig.tick(tick);
    rig.client.poll_tick().unwrap().unwrap();
}

fn held_bricks(rig: &Rig) -> Vec<BrickCoordinate> {
    rig.client
        .world()
        .world()
        .main()
        .overrides
        .sorted_brick_coordinates()
}

#[test]
fn a_free_region_is_watched_with_the_region_of_the_body_and_its_bricks_are_kept_as_long_as_either_has_them()
 {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    let body = BrickBox::around(brick(0, 0, 0), 1);
    let far = BrickBox::around(brick(40, 0, 0), 1);
    // Bricks 0 (in the body's region) and 40 (in the free one) were edited.
    watch_with_free(&mut rig, body, &[far], &[[1, 2, 3], [1300, 2, 3]], 6);
    assert_eq!(rig.client.world().watched(), Some((LevelIndex::MAIN, body)));
    assert_eq!(rig.client.world().watched_free(), [far]);
    assert_eq!(held_bricks(&rig), [brick(0, 0, 0), brick(40, 0, 0)]);

    // The body moves a little and the free region stays: the server does not send the brick of the free region again, and the client does not forget it.
    let body_moved = BrickBox::around(brick(1, 0, 0), 1);
    watch_with_free(&mut rig, body_moved, &[far], &[], 7);
    assert_eq!(held_bricks(&rig), [brick(0, 0, 0), brick(40, 0, 0)]);

    // The body goes where the free region was, which is not told again: the brick it holds there is the body's now, and brick 0 is forgotten.
    watch_with_free(&mut rig, far, &[], &[], 8);
    assert_eq!(rig.client.world().watched(), Some((LevelIndex::MAIN, far)));
    assert!(rig.client.world().watched_free().is_empty());
    assert_eq!(held_bricks(&rig), [brick(40, 0, 0)]);
}

#[test]
fn a_free_region_that_moves_on_takes_the_bricks_it_leaves_with_it() {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    let body = BrickBox::around(brick(0, 0, 0), 1);
    let far = BrickBox::around(brick(40, 0, 0), 1);
    watch_with_free(&mut rig, body, &[far], &[[1, 2, 3], [1300, 2, 3]], 6);
    let elsewhere = BrickBox::around(brick(-40, 0, 0), 1);
    watch_with_free(&mut rig, body, &[elsewhere], &[], 7);
    assert_eq!(rig.client.world().watched_free(), [elsewhere]);
    assert_eq!(held_bricks(&rig), [brick(0, 0, 0)]);
}

#[test]
fn a_brick_in_a_free_region_that_has_gone_is_an_error_like_any_brick_outside_what_is_watched() {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    let body = BrickBox::around(brick(0, 0, 0), 1);
    let far = BrickBox::around(brick(40, 0, 0), 1);
    watch_with_free(&mut rig, body, &[far], &[], 6);
    // (A brick in the free region is accepted, and one beside it is not.)
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(42, 0, 0),
        contents: rig.edited_brick([1, 2, 3], "fancy_blocks:marble"),
    });
    rig.tick(7);
    assert!(matches!(
        rig.client.poll_tick(),
        Err(ClientError::BrickOutsideWatchedRegion(_, brick_outside)) if brick_outside == brick(42, 0, 0)
    ));
    let mut rig = Rig::new();
    rig.watch_origin(1);
    watch_with_free(&mut rig, body, &[far], &[], 6);
    watch_with_free(&mut rig, body, &[], &[], 7);
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(40, 0, 0),
        contents: rig.edited_brick([1, 2, 3], "fancy_blocks:marble"),
    });
    rig.tick(8);
    assert!(matches!(
        rig.client.poll_tick(),
        Err(ClientError::BrickOutsideWatchedRegion(_, _))
    ));
}

#[test]
fn what_a_client_asks_to_watch_it_says_with_its_free_regions() {
    let mut rig = Rig::new();
    let body = BrickBox::around(brick(3, 3, 3), 1);
    let free = [
        BrickBox::around(brick(-500, 0, 20), 2),
        BrickBox::around(brick(9, 9, 9), 0),
    ];
    rig.client
        .watch_with_free(LevelIndex::MAIN, body, free.to_vec())
        .unwrap();
    let sent: Vec<ClientMessage> = std::iter::from_fn(|| rig.server.receive().unwrap())
        .map(|frame| ClientMessage::decode(&frame).unwrap())
        .collect();
    assert_eq!(
        sent,
        [ClientMessage::SetInterest {
            level: LevelIndex::MAIN,
            region: body,
            free: free.to_vec(),
        }]
    );
}

#[test]
fn a_stream_that_breaks_the_rules_is_an_error_not_a_wrong_picture() {
    // Each case sends one bad message after watching a small region, then completes the tick.
    let contents_of = |rig: &Rig| rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    type Case = (&'static str, Box<dyn Fn(&Rig) -> Vec<ServerMessage>>);
    let cases: Vec<Case> = vec![
        (
            "a brick outside the watched region",
            Box::new(move |rig| {
                vec![ServerMessage::BrickContents {
                    grid: GridId::MAIN,
                    brick: brick(30, 0, 0),
                    contents: contents_of(rig),
                }]
            }),
        ),
        (
            "an edit to a brick never sent",
            Box::new(|_| {
                vec![ServerMessage::VoxelEdits {
                    grid: GridId::MAIN,
                    brick: brick(0, 0, 0),
                    changes: vec![],
                    resulting_digest: 0,
                }]
            }),
        ),
        (
            "a second welcome",
            Box::new(|rig| vec![welcome(&rig.game, 9)]),
        ),
        (
            "the server disconnecting",
            Box::new(|_| {
                vec![ServerMessage::Disconnected {
                    reason: "bye".to_owned(),
                }]
            }),
        ),
        (
            "a generator the description never listed",
            Box::new(|_| {
                vec![ServerMessage::InterestChanged {
                    level: LevelIndex::MAIN,
                    region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                    free: Vec::new(),
                    assignments: vec![assignment_everywhere(99)],
                }]
            }),
        ),
        (
            "a brick with the wrong number of channels",
            Box::new(|_| {
                vec![ServerMessage::BrickContents {
                    grid: GridId::MAIN,
                    brick: brick(0, 0, 0),
                    contents: Arc::new(Brick::from_channels(vec![
                        voxel_grid::ChannelStorage::uniform(0),
                    ])),
                }]
            }),
        ),
    ];
    for (name, make) in cases {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        for message in make(&rig) {
            rig.send(message);
        }
        rig.tick(6);
        let error = rig.client.poll_tick().expect_err(name);
        let recognised = match (name, &error) {
            (
                "a brick outside the watched region",
                ClientError::BrickOutsideWatchedRegion(_, _),
            ) => true,
            ("an edit to a brick never sent", ClientError::EditToUnknownBrick(_, _)) => true,
            ("a second welcome", ClientError::UnexpectedMessage(_)) => true,
            ("the server disconnecting", ClientError::DisconnectedByServer(reason)) => {
                reason == "bye"
            }
            (
                "a generator the description never listed",
                ClientError::Translation(TranslationError::GeneratorOutsideTable(99)),
            ) => true,
            (
                "a brick with the wrong number of channels",
                ClientError::Translation(TranslationError::BrickChannelCountMismatch { .. }),
            ) => true,
            _ => false,
        };
        assert!(recognised, "{name}: {error}");
    }
}

#[test]
fn ticks_must_be_consecutive_and_edits_must_match_the_servers_digest() {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    rig.tick(7); // 6 was due
    assert!(matches!(
        rig.client.poll_tick().unwrap_err(),
        ClientError::TickOutOfOrder { expected, found } if expected == Tick::new(6) && found == Tick::new(7)
    ));

    let mut rig = Rig::new();
    rig.watch_origin(1);
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        contents: Arc::clone(&contents),
    });
    rig.send(ServerMessage::VoxelEdits {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        changes: vec![],
        resulting_digest: contents.content_digest() ^ 1,
    });
    rig.tick(6);
    assert!(matches!(
        rig.client.poll_tick().unwrap_err(),
        ClientError::OutOfSync(GridId::MAIN, coordinate) if coordinate == BrickCoordinate::ORIGIN
    ));
}

#[test]
fn edits_to_channels_or_values_the_server_has_no_table_for_are_refused() {
    let voxel = LocalVoxelIndex::new(0, 0, 0);
    let bad_edits = [
        // No such channel in the server's table.
        (50, 0),
        // Channel 0 is the block channel; this block id is not in the server's block table.
        (0, 5000),
    ];
    for (channel, value) in bad_edits {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
        rig.send(ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: brick(0, 0, 0),
            contents,
        });
        rig.send(ServerMessage::VoxelEdits {
            grid: GridId::MAIN,
            brick: brick(0, 0, 0),
            changes: vec![VoxelChange {
                voxel,
                channel,
                value,
            }],
            resulting_digest: 0,
        });
        rig.tick(6);
        assert!(matches!(
            rig.client.poll_tick().unwrap_err(),
            ClientError::Translation(_)
        ));
    }
}

#[test]
fn game_messages_arrive_as_events_in_order_and_requests_reach_the_server() {
    let mut rig = Rig::new();
    for payload in [1u8, 2] {
        rig.send(ServerMessage::GameMessage {
            kind: id("test_game:note"),
            payload: vec![payload],
        });
    }
    rig.tick(5);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [
            ClientEvent::GameMessage {
                kind: id("test_game:note"),
                payload: vec![1]
            },
            ClientEvent::GameMessage {
                kind: id("test_game:note"),
                payload: vec![2]
            }
        ]
    );

    let region = BrickBox::around(brick(3, 3, 3), 1);
    rig.client.watch(LevelIndex::MAIN, region).unwrap();
    rig.client
        .send_game_message(id("test_game:chat"), vec![9])
        .unwrap();
    rig.client.say_goodbye().unwrap();
    let mut sent = Vec::new();
    while let Some(frame) = rig.server.receive().unwrap() {
        sent.push(ClientMessage::decode(&frame).unwrap());
    }
    assert_eq!(
        sent,
        [
            ClientMessage::SetInterest {
                level: LevelIndex::MAIN,
                region,
                free: Vec::new(),
            },
            ClientMessage::GameMessage {
                kind: id("test_game:chat"),
                payload: vec![9]
            },
            ClientMessage::Goodbye
        ]
    );
    drop(rig.server);
    assert!(matches!(
        rig.client.say_goodbye().unwrap_err(),
        ClientError::ConnectionClosed
    ));
    assert!(matches!(
        rig.client.poll_tick().unwrap_err(),
        ClientError::ConnectionClosed
    ));
}

#[test]
fn a_garbage_frame_is_a_protocol_error() {
    let mut rig = Rig::new();
    rig.server.send(vec![0xEE, 1, 2, 3]).unwrap();
    assert!(matches!(
        rig.client.poll_tick().unwrap_err(),
        ClientError::Protocol(_)
    ));
}

#[test]
fn views_built_from_the_same_messages_are_equal_and_different_messages_differ() {
    let play = |extra_edit: bool| {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
        rig.send(ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: brick(0, 0, 0),
            contents,
        });
        if extra_edit {
            let contents = rig.edited_brick([40, 2, 3], "fancy_blocks:glass");
            rig.send(ServerMessage::BrickContents {
                grid: GridId::MAIN,
                brick: brick(1, 0, 0),
                contents,
            });
        }
        rig.tick(6);
        rig.client.poll_tick().unwrap().unwrap();
        rig.client.world().summary()
    };
    assert_eq!(play(false), play(false));
    assert_ne!(play(false), play(true));
    let summary = play(false);
    assert_eq!(summary.tick, Tick::new(6));
    assert_eq!(
        summary.watched,
        Some((
            LevelIndex::MAIN,
            BrickBox::around(BrickCoordinate::ORIGIN, 1)
        ))
    );
    // The cube at the origin has the flat generator; the rest of space is unassigned.
    assert!(
        summary.levels[0]
            .generator_assignments
            .iter()
            .any(|(cube, name)| cube.origin() == BrickCoordinate::ORIGIN
                && *name == Some(id("base_terrain:flat_v1")))
    );
}

#[test]
fn a_client_with_different_plugins_follows_the_stream_and_sees_the_same_meaning() {
    // The server has every plugin; this client has only base blocks, so its numbering of content
    // differs and the content it lacks is held as placeholders that keep their names.
    let mut rig = Rig::with_plugins(&[Plugin::BaseBlocks]);
    assert!(
        !rig.client.world().verifies_edit_digests(),
        "numbering differs, so the server's digests cannot be compared"
    );
    rig.watch_origin(1);
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        contents: Arc::clone(&contents),
    });
    // An edit, with a digest that could not match in the client's numbering.
    let server_layout = Arc::clone(rig.game.new_world().main().overrides.layout());
    let block_channel = server_layout.channel_index(&id("core:block")).unwrap();
    let voxel = VoxelCoordinate::new(9, 9, 9).split().1;
    let dirt = rig.game.raw_block("base_blocks:dirt");
    rig.send(ServerMessage::VoxelEdits {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        changes: vec![VoxelChange {
            voxel,
            channel: block_channel.get() as u16,
            value: dirt,
        }],
        resulting_digest: 0,
    });
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();

    let mut expected = (*contents).clone();
    expected.set(block_channel, voxel, dirt);
    let client_layout = Arc::clone(rig.client.world().world().main().overrides.layout());
    let held = rig
        .client
        .world()
        .world()
        .main()
        .overrides
        .brick(brick(0, 0, 0))
        .unwrap();
    let client_meaning = rig.client_game.brick_meaning(&client_layout, held);
    let server_meaning = rig.game.brick_meaning(&server_layout, &expected);
    for channel in ["core:block", "core:temperature"] {
        assert_eq!(
            client_meaning[channel], server_meaning[channel],
            "{channel}"
        );
    }
    // The placeholder for marble is the client's own entry, named as the server named it.
    let client_block = client_layout.channel_index(&id("core:block")).unwrap();
    let raw = held.get(client_block, VoxelCoordinate::new(1, 2, 3).split().1);
    assert_eq!(
        rig.client_game
            .value_name(client_layout.definition(client_block), raw),
        "fancy_blocks:marble"
    );
}

// ---------------------------------------------------------------------------------------------
// Levels and commands
// ---------------------------------------------------------------------------------------------

impl Rig {
    /// A client of a server whose world has a second level, `test_content:second`.
    fn with_two_levels() -> Self {
        let server_game = Game::new(&ALL_PLUGINS);
        let mut world = server_game.new_world();
        world
            .add_level(
                id("test_content:second"),
                server_game.new_level("fancy_terrain:cliffs_v1"),
            )
            .unwrap();
        let (client_end, mut server) = loopback_pair();
        let handshake = Handshake::start(client_end, game_id(), &identity(), "Alex Smith").unwrap();
        server.receive().unwrap().unwrap();
        server
            .send(
                ServerMessage::Welcome(Welcome {
                    protocol_version: PROTOCOL_VERSION,
                    game: game_id(),
                    client: ClientId::new(7),
                    nickname: Nickname::parse("Alex_Smith").unwrap(),
                    ticks_per_second: 20,
                    tick: Tick::new(4),
                    sky_date: 1_004,
                    sky_calendar: None,
                    world_description: world.describe(&server_game.registries()).unwrap(),
                    package: Vec::new(),
                })
                .encode(),
            )
            .unwrap();
        let HandshakeProgress::Welcomed(welcomed) = handshake.poll().unwrap() else {
            panic!("the welcome was sent");
        };
        let mut client_game = Game::new(&ALL_PLUGINS);
        let (client, _) = welcomed.finish(client_game.load_context()).unwrap();
        Self {
            game: server_game,
            client_game,
            server,
            client,
        }
    }

    /// Watches the region around the origin of a level, as the next tick after `after`.
    fn watch_level_origin(&mut self, level: LevelIndex, radius: u32, tick: u64) {
        self.send(ServerMessage::InterestChanged {
            level,
            region: BrickBox::around(BrickCoordinate::ORIGIN, radius),
            free: Vec::new(),
            assignments: vec![assignment_everywhere(0)],
        });
        self.tick(tick);
        self.client.poll_tick().unwrap().unwrap();
    }
}

const SECOND: LevelIndex = LevelIndex::new(1);

#[test]
fn the_client_knows_every_level_the_server_described() {
    let rig = Rig::with_two_levels();
    let world = rig.client.world().world();
    assert_eq!(world.level_count(), 2);
    assert_eq!(world.level_id(SECOND), Some(&id("test_content:second")));
    assert_eq!(rig.client.world().watched(), None);
    assert!(rig.client.world().watched_level().is_none());
}

#[test]
fn following_the_server_into_another_level_forgets_what_was_held_of_the_first() {
    let mut rig = Rig::with_two_levels();
    rig.watch_level_origin(LevelIndex::MAIN, 1, 5);
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        contents: rig.edited_brick([1, 2, 3], "fancy_blocks:marble"),
    });
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(rig.client.world().world().main().overrides.brick_count(), 1);

    // The same region of the second level: the first level's bricks are not the second's.
    rig.send(ServerMessage::InterestChanged {
        level: SECOND,
        region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
        free: Vec::new(),
        assignments: vec![assignment_everywhere(1)],
    });
    rig.send(ServerMessage::BrickContents {
        grid: GridId::root(SECOND),
        brick: brick(1, 0, 0),
        contents: rig.edited_brick([33, 2, 3], "base_blocks:dirt"),
    });
    rig.tick(7);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [
            ClientEvent::WatchedRegionChanged {
                level: SECOND,
                region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                free: Vec::new(),
            },
            ClientEvent::BrickChanged {
                grid: GridId::root(SECOND),
                brick: brick(1, 0, 0)
            }
        ]
    );
    let world = rig.client.world().world();
    assert_eq!(
        world.main().overrides.brick_count(),
        0,
        "the main level was forgotten"
    );
    assert_eq!(world.level(SECOND).unwrap().overrides.brick_count(), 1);
    assert_eq!(
        rig.client.world().watched(),
        Some((SECOND, BrickBox::around(BrickCoordinate::ORIGIN, 1)))
    );
    let (level, data) = rig.client.world().watched_level().unwrap();
    assert_eq!(level, SECOND);
    assert!(std::ptr::eq(data, world.level(SECOND).unwrap()));
    // The second level uses the generator the server assigned it: entry 1 of the shared table.
    let second = world.level(SECOND).unwrap();
    let assigned = second.terrain.assigned_generator(brick(0, 0, 0)).unwrap();
    assert_eq!(
        second
            .terrain
            .generators()
            .entry(assigned)
            .unwrap()
            .identifier(),
        &id("fancy_terrain:cliffs_v1")
    );
    assert!(
        world
            .main()
            .terrain
            .assigned_generator(brick(0, 0, 0))
            .is_some()
    );
}

#[test]
fn the_summary_tells_the_levels_apart() {
    let mut rig = Rig::with_two_levels();
    rig.watch_level_origin(SECOND, 1, 5);
    let before = rig.client.world().summary();
    assert_eq!(before.levels.len(), 2);
    assert_eq!(
        before.watched,
        Some((SECOND, BrickBox::around(BrickCoordinate::ORIGIN, 1)))
    );
    rig.send(ServerMessage::BrickContents {
        grid: GridId::root(SECOND),
        brick: brick(0, 0, 0),
        contents: rig.edited_brick([1, 2, 3], "fancy_blocks:marble"),
    });
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    let after = rig.client.world().summary();
    assert_eq!(
        after.levels[0], before.levels[0],
        "the main level did not change"
    );
    assert_ne!(
        after.levels[1].edited_bricks,
        before.levels[1].edited_bricks
    );
}

#[test]
fn what_names_a_level_the_world_does_not_have_or_one_that_is_not_watched_is_an_error() {
    type Case = (&'static str, ServerMessage, fn(&ClientError) -> bool);
    let cases: Vec<Case> = vec![
        (
            "interest in a level that does not exist",
            ServerMessage::InterestChanged {
                level: LevelIndex::new(5),
                region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                free: Vec::new(),
                assignments: vec![],
            },
            |error| matches!(error, ClientError::UnknownLevel(level) if level.get() == 5),
        ),
        (
            "an edit in a level that does not exist",
            ServerMessage::VoxelEdits {
                grid: GridId::root(LevelIndex::new(5)),
                brick: brick(0, 0, 0),
                changes: vec![],
                resulting_digest: 0,
            },
            |error| matches!(error, ClientError::UnknownLevel(level) if level.get() == 5),
        ),
        (
            "contents of a level that is not the watched one",
            ServerMessage::BrickContents {
                grid: GridId::root(SECOND),
                brick: brick(0, 0, 0),
                contents: Arc::new(Brick::from_channels(vec![])),
            },
            |error| matches!(error, ClientError::BrickOutsideWatchedRegion(grid, _) if *grid == GridId::root(SECOND)),
        ),
        (
            "an edit to a brick held in another level",
            ServerMessage::VoxelEdits {
                grid: GridId::root(SECOND),
                brick: brick(0, 0, 0),
                changes: vec![],
                resulting_digest: 0,
            },
            |error| matches!(error, ClientError::EditToUnknownBrick(grid, _) if *grid == GridId::root(SECOND)),
        ),
    ];
    for (name, message, recognised) in cases {
        let mut rig = Rig::with_two_levels();
        rig.watch_level_origin(LevelIndex::MAIN, 1, 5);
        // A brick held in the main level, so an edit to the same brick of the second is the mistake.
        rig.send(ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: brick(0, 0, 0),
            contents: rig.edited_brick([1, 2, 3], "fancy_blocks:marble"),
        });
        rig.tick(6);
        rig.client.poll_tick().unwrap().unwrap();
        rig.send(message);
        rig.tick(7);
        let error = rig.client.poll_tick().expect_err(name);
        assert!(recognised(&error), "{name}: {error}");
    }
}

#[test]
fn watching_names_the_level_and_commands_go_out_as_text_and_replies_come_in_as_events() {
    let mut rig = Rig::with_two_levels();
    rig.client
        .watch(SECOND, BrickBox::around(brick(2, 2, 2), 1))
        .unwrap();
    rig.client.send_command("/level go second").unwrap();
    let sent: Vec<ClientMessage> = std::iter::from_fn(|| rig.server.receive().unwrap())
        .map(|frame| ClientMessage::decode(&frame).unwrap())
        .collect();
    assert_eq!(
        sent,
        [
            ClientMessage::SetInterest {
                level: SECOND,
                region: BrickBox::around(brick(2, 2, 2), 1),
                free: Vec::new(),
            },
            ClientMessage::Command {
                text: "/level go second".to_owned()
            }
        ]
    );

    rig.send(ServerMessage::CommandReply {
        text: "you are now in the second level".to_owned(),
    });
    rig.send(ServerMessage::CommandReply {
        text: "have fun".to_owned(),
    });
    rig.tick(5);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [
            ClientEvent::CommandReply {
                text: "you are now in the second level".to_owned()
            },
            ClientEvent::CommandReply {
                text: "have fun".to_owned()
            }
        ]
    );
}

#[test]
fn lines_of_chat_arrive_as_events_in_order_from_players_and_from_the_server() {
    let mut rig = Rig::new();
    let speaker = Speaker {
        key: PlayerKey::new([4; 32]),
        nickname: Nickname::parse("Bo").unwrap(),
    };
    rig.send(ServerMessage::Chat {
        speaker: Some(speaker.clone()),
        text: "hello {>1+1}".to_owned(),
    });
    rig.send(ServerMessage::Chat {
        speaker: None,
        text: "you are chatting too fast".to_owned(),
    });
    rig.tick(5);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [
            ClientEvent::Chat {
                speaker: Some(speaker),
                text: "hello {>1+1}".to_owned()
            },
            ClientEvent::Chat {
                speaker: None,
                text: "you are chatting too fast".to_owned()
            }
        ]
    );
}

#[test]
fn a_line_of_chat_the_player_types_goes_to_the_server_as_chat_and_not_as_a_command() {
    let mut rig = Rig::new();
    rig.client.send_chat("good morning").unwrap();
    let sent = ClientMessage::decode(&rig.server.receive().unwrap().unwrap()).unwrap();
    assert_eq!(
        sent,
        ClientMessage::Chat {
            text: "good morning".to_owned()
        }
    );
}

// ---- ships ----

fn a_ship() -> GridId {
    GridId::new(GridId::FIRST_ALLOCATED + 3)
}

fn pose_at(brick_x: i128) -> GridPose {
    GridPose::new(
        WorldPosition::new(BrickCoordinate::new(brick_x, 0, 0), [1.0, 2.0, 3.0]),
        Orientation::IDENTITY,
    )
}

fn spawn_a_ship(rig: &mut Rig) {
    rig.send(ServerMessage::GridsSpawned(vec![protocol::GridState {
        id: a_ship(),
        level: LevelIndex::MAIN,
        pose: pose_at(0),
        content: protocol::GridContent::Bricks,
    }]));
}

#[test]
fn a_ship_with_terrain_is_known_by_its_generator_in_this_clients_numbering_and_has_only_the_bricks_it_is_sent()
 {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    let generator = rig
        .client
        .world()
        .world()
        .main()
        .terrain
        .generators()
        .runtime_id(&id("base_terrain:flat_v1"))
        .unwrap();
    let extent = BrickBox::around(BrickCoordinate::new(0, 0, 0), 40);
    rig.send(ServerMessage::GridsSpawned(vec![protocol::GridState {
        id: a_ship(),
        level: LevelIndex::MAIN,
        pose: pose_at(0),
        content: protocol::GridContent::Generated(protocol::GridTerrainState {
            generator: generator.raw(),
            extent,
        }),
    }]));
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: a_ship(),
        brick: brick(2, 0, 1),
        contents,
    });
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    let ship = rig.client.world().grids().get(a_ship()).unwrap();
    assert_eq!(
        ship.terrain,
        Some(client::ClientGridTerrain { generator, extent })
    );
    // Only the brick it was sent is held; the others are the generator's to make.
    assert_eq!(ship.voxels.brick_count(), 1);
    // The summary of the view, which a replay is compared with, names the generator.
    let summary = rig.client.world().summary();
    assert_eq!(
        summary.grids[0].terrain,
        Some((id("base_terrain:flat_v1"), extent))
    );
}

#[test]
fn a_far_ship_is_known_by_its_box_moves_with_changes_refuses_bricks_and_is_replaced_by_a_near_one_when_told_of_again()
 {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    let bounds = BrickBox::around(BrickCoordinate::new(30, 0, 0), 4);
    rig.send(ServerMessage::GridsSpawned(vec![protocol::GridState {
        id: a_ship(),
        level: LevelIndex::MAIN,
        pose: pose_at(0),
        content: protocol::GridContent::Far { bounds },
    }]));
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    let ship = rig.client.world().grids().get(a_ship()).unwrap();
    assert_eq!(ship.far, Some(bounds));
    assert_eq!(ship.voxels.brick_count(), 0);
    // The replay's summary says it is far, and says which box.
    assert_eq!(rig.client.world().summary().grids[0].far, Some(bounds));

    // It moves like any other.
    rig.send(ServerMessage::GridsChanged(vec![protocol::GridChange {
        id: a_ship(),
        pose: pose_at(5),
    }]));
    rig.tick(7);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        rig.client.world().grids().get(a_ship()).unwrap().pose,
        pose_at(5)
    );

    // Near, it is told of again: taken back, then told of with its bricks, in one tick.
    rig.send(ServerMessage::GridsDespawned(vec![a_ship()]));
    rig.send(ServerMessage::GridsSpawned(vec![protocol::GridState {
        id: a_ship(),
        level: LevelIndex::MAIN,
        pose: pose_at(5),
        content: protocol::GridContent::Bricks,
    }]));
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: a_ship(),
        brick: brick(30, 0, 0),
        contents,
    });
    rig.tick(8);
    rig.client.poll_tick().unwrap().unwrap();
    let ship = rig.client.world().grids().get(a_ship()).unwrap();
    assert_eq!((ship.far, ship.voxels.brick_count()), (None, 1));
}

#[test]
fn a_brick_for_a_ship_that_was_told_of_as_far_away_is_a_mistake() {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    rig.send(ServerMessage::GridsSpawned(vec![protocol::GridState {
        id: a_ship(),
        level: LevelIndex::MAIN,
        pose: pose_at(0),
        content: protocol::GridContent::Far {
            bounds: BrickBox::around(BrickCoordinate::ORIGIN, 3),
        },
    }]));
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: a_ship(),
        brick: brick(0, 0, 0),
        contents,
    });
    rig.tick(6);
    let error = rig.client.poll_tick().unwrap_err();
    assert!(matches!(error, ClientError::BrickOfAFarGrid(grid) if grid == a_ship()));
}

#[test]
fn a_ship_is_built_from_its_bricks_moved_by_changes_checked_by_digests_and_forgotten_when_gone() {
    let mut rig = Rig::new();
    rig.watch_origin(1);
    spawn_a_ship(&mut rig);
    // A brick far from the watched region is fine for a ship: its bricks are in its own coordinates.
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: a_ship(),
        brick: brick(30, -4, 7),
        contents: Arc::clone(&contents),
    });
    rig.tick(6);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [
            ClientEvent::GridsChanged,
            ClientEvent::BrickChanged {
                grid: a_ship(),
                brick: brick(30, -4, 7)
            }
        ]
    );
    let world = rig.client.world();
    let ship = world.grids().get(a_ship()).unwrap();
    assert_eq!((ship.level, ship.pose), (LevelIndex::MAIN, pose_at(0)));
    assert_eq!(ship.voxels.brick_count(), 1);
    // The terrain did not get the brick.
    assert_eq!(world.world().main().overrides.brick_count(), 0);

    // It moves.
    rig.send(ServerMessage::GridsChanged(vec![protocol::GridChange {
        id: a_ship(),
        pose: pose_at(5),
    }]));
    rig.tick(7);
    rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        rig.client.world().grids().get(a_ship()).unwrap().pose,
        pose_at(5)
    );

    // An edit that the client reaches the same result from is applied; one that it does not is a mistake.
    let layout = Arc::clone(rig.client.world().world().main().overrides.layout());
    let block = layout.channel_index(&id("core:block")).unwrap();
    let marble = rig.game.raw_block("fancy_blocks:marble");
    let mut expected = Brick::clone(&contents);
    expected.set(block, LocalVoxelIndex::new(4, 5, 6), marble);
    let edit = |digest: u64| ServerMessage::VoxelEdits {
        grid: a_ship(),
        brick: brick(30, -4, 7),
        changes: vec![VoxelChange {
            voxel: LocalVoxelIndex::new(4, 5, 6),
            channel: block.get() as u16,
            value: marble,
        }],
        resulting_digest: digest,
    };
    rig.send(edit(expected.content_digest()));
    rig.tick(8);
    rig.client.poll_tick().unwrap().unwrap();
    let held = rig
        .client
        .world()
        .grids()
        .get(a_ship())
        .unwrap()
        .voxels
        .brick(brick(30, -4, 7))
        .unwrap();
    assert_eq!(held.content_digest(), expected.content_digest());
    // Its summary says where it is and what it holds, so that a replay can be compared with the live view.
    let summary = rig.client.world().summary();
    assert_eq!(summary.grids.len(), 1);
    assert_eq!(
        (
            summary.grids[0].id,
            summary.grids[0].pose,
            summary.grids[0].bricks
        ),
        (
            a_ship(),
            pose_at(5),
            rig.client
                .world()
                .grids()
                .get(a_ship())
                .unwrap()
                .voxels
                .content_digest()
        )
    );
    rig.send(edit(expected.content_digest() ^ 1));
    rig.tick(9);
    assert!(matches!(
        rig.client.poll_tick().unwrap_err(),
        ClientError::OutOfSync(grid, _) if grid == a_ship()
    ));

    // Gone, it is forgotten with its bricks.
    let mut rig = Rig::new();
    rig.watch_origin(1);
    spawn_a_ship(&mut rig);
    rig.tick(6);
    rig.client.poll_tick().unwrap().unwrap();
    rig.send(ServerMessage::GridsDespawned(vec![a_ship()]));
    rig.tick(7);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(update.events, [ClientEvent::GridsChanged]);
    assert!(rig.client.world().grids().is_empty());
    assert!(rig.client.world().summary().grids.is_empty());
}

#[test]
fn what_the_server_says_of_a_ship_it_never_described_or_described_twice_is_a_mistake() {
    type Recognise = fn(&ClientError) -> bool;
    let cases: Vec<(&str, bool, ServerMessage, Recognise)> = vec![
        (
            "a ship told of twice",
            true,
            ServerMessage::GridsSpawned(vec![protocol::GridState {
                id: a_ship(),
                level: LevelIndex::MAIN,
                pose: pose_at(0),
                content: protocol::GridContent::Bricks,
            }]),
            |error| matches!(error, ClientError::GridAlreadyKnown(grid) if *grid == a_ship()),
        ),
        (
            "a ship with a generator the world description has no number for",
            false,
            ServerMessage::GridsSpawned(vec![protocol::GridState {
                id: a_ship(),
                level: LevelIndex::MAIN,
                pose: pose_at(0),
                content: protocol::GridContent::Generated(protocol::GridTerrainState {
                    generator: 99,
                    extent: BrickBox::around(BrickCoordinate::ORIGIN, 3),
                }),
            }]),
            |error| {
                matches!(
                    error,
                    ClientError::Translation(TranslationError::GeneratorOutsideTable(99))
                )
            },
        ),
        (
            "a move of a ship never told of",
            false,
            ServerMessage::GridsChanged(vec![protocol::GridChange {
                id: a_ship(),
                pose: pose_at(1),
            }]),
            |error| matches!(error, ClientError::UnknownGrid(grid) if *grid == a_ship()),
        ),
        (
            "the removal of a ship never told of",
            false,
            ServerMessage::GridsDespawned(vec![a_ship()]),
            |error| matches!(error, ClientError::UnknownGrid(grid) if *grid == a_ship()),
        ),
        (
            "a brick of a ship never told of",
            false,
            ServerMessage::BrickContents {
                grid: a_ship(),
                brick: brick(0, 0, 0),
                contents: Arc::new(Brick::from_channels(vec![])),
            },
            |error| matches!(error, ClientError::UnknownGrid(grid) if *grid == a_ship()),
        ),
        (
            "an edit to a ship never told of",
            false,
            ServerMessage::VoxelEdits {
                grid: a_ship(),
                brick: brick(0, 0, 0),
                changes: vec![],
                resulting_digest: 0,
            },
            |error| matches!(error, ClientError::UnknownGrid(grid) if *grid == a_ship()),
        ),
        (
            "an edit to a brick of a ship that was never sent",
            true,
            ServerMessage::VoxelEdits {
                grid: a_ship(),
                brick: brick(0, 0, 0),
                changes: vec![],
                resulting_digest: 0,
            },
            |error| matches!(error, ClientError::EditToUnknownBrick(grid, _) if *grid == a_ship()),
        ),
    ];
    for (name, ship_is_known, message, recognised) in cases {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        if ship_is_known {
            spawn_a_ship(&mut rig);
        }
        rig.send(message);
        rig.tick(6);
        let error = rig.client.poll_tick().expect_err(name);
        assert!(recognised(&error), "{name}: {error}");
    }
}

// ---------------------------------------------------------------------------------------------
// A package replaced while the world runs (`docs/specs/package-replacement-spec.md`)
// ---------------------------------------------------------------------------------------------

use protocol::RegistryAdditions;
use world_storage::test_support::block_kind;

/// Gives a game's block registry an entry for `identifier` (a placeholder if it has none) and says its number.
fn register_block(game: &mut Game, identifier: &str) -> u32 {
    let mut context = game.load_context();
    let (_, registry) = context
        .registries
        .iter_mut()
        .find(|(kind, _)| *kind == block_kind())
        .unwrap();
    registry.register_missing_raw(id(identifier))
}

fn appended_blocks(identifiers: &[&str]) -> RegistryAdditions {
    RegistryAdditions {
        registry: block_kind(),
        identifiers: identifiers.iter().map(|text| id(text)).collect(),
    }
}

impl Rig {
    /// The client of a world that has only the base blocks, on both sides, and watches the origin.
    fn with_only_base_blocks() -> Self {
        let mut rig = Self::with_games(&[Plugin::BaseBlocks], &[Plugin::BaseBlocks]);
        rig.watch_origin(1);
        rig
    }

    /// Polls a tick, growing the client game's block registry as the client asks.
    fn poll_growing(&mut self) -> Result<Option<client::TickUpdate>, ClientError> {
        let game = &mut self.client_game;
        self.client.poll_tick_with(&mut |registry, identifiers| {
            if *registry != block_kind() {
                return Err("only blocks are registered".to_owned());
            }
            Ok(identifiers
                .iter()
                .map(|identifier| register_block(game, &identifier.to_string()))
                .collect())
        })
    }
}

#[test]
fn a_replaced_package_is_the_first_event_of_its_tick_and_the_bricks_of_that_tick_use_the_new_entry()
{
    let mut rig = Rig::with_only_base_blocks();
    // The server gains a block, which is its next number (4).
    let marble = register_block(&mut rig.game, "fancy_blocks:marble");
    assert_eq!(marble, 4);
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["fancy_blocks:marble"])],
        package: vec![9, 9],
    });
    let contents = rig.edited_brick([1, 2, 3], "fancy_blocks:marble");
    rig.send(ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        contents: Arc::clone(&contents),
    });
    rig.tick(6);
    let update = rig.poll_growing().unwrap().unwrap();
    assert_eq!(
        update.events[0],
        ClientEvent::PackageReplaced {
            appended: vec![appended_blocks(&["fancy_blocks:marble"])],
            package: vec![9, 9],
        },
        "first, so that what follows is read with the new tables"
    );
    // The brick of the same tick holds the client's own number for marble.
    let local = rig.client_game.raw_block("fancy_blocks:marble");
    let layout = Arc::clone(rig.client.world().world().main().overrides.layout());
    let block_channel = layout.channel_index(&id("core:block")).unwrap();
    let held = rig
        .client
        .world()
        .world()
        .main()
        .overrides
        .brick(brick(0, 0, 0))
        .unwrap();
    assert_eq!(
        held.get(block_channel, VoxelCoordinate::new(1, 2, 3).split().1),
        local
    );
    // And an edit of a later tick that uses it is understood too.
    let voxel = VoxelCoordinate::new(9, 9, 9).split().1;
    // (The numbering agrees on both sides, so the client checks the server's digest of the result: it is worked out as the server has it.)
    let server_layout = Arc::clone(rig.game.new_world().main().overrides.layout());
    let server_block_channel = server_layout.channel_index(&id("core:block")).unwrap();
    let mut expected = (*contents).clone();
    expected.set(server_block_channel, voxel, marble);
    rig.send(ServerMessage::VoxelEdits {
        grid: GridId::MAIN,
        brick: brick(0, 0, 0),
        changes: vec![VoxelChange {
            voxel,
            channel: server_block_channel.get() as u16,
            value: marble,
        }],
        resulting_digest: expected.content_digest(),
    });
    rig.tick(7);
    rig.poll_growing().unwrap().unwrap();
    let held = rig
        .client
        .world()
        .world()
        .main()
        .overrides
        .brick(brick(0, 0, 0))
        .unwrap();
    assert_eq!(held.get(block_channel, voxel), local);
}

#[test]
fn a_replacement_that_appends_nothing_needs_no_registry_and_is_an_event() {
    let mut rig = Rig::with_only_base_blocks();
    rig.send(ServerMessage::PackageReplaced {
        appended: Vec::new(),
        package: vec![1],
    });
    rig.tick(6);
    let update = rig.client.poll_tick().unwrap().unwrap();
    assert_eq!(
        update.events,
        [ClientEvent::PackageReplaced {
            appended: Vec::new(),
            package: vec![1]
        }]
    );
}

#[test]
fn a_replacement_that_appends_entries_to_a_client_that_cannot_grow_its_registries_is_an_error() {
    let mut rig = Rig::with_only_base_blocks();
    register_block(&mut rig.game, "fancy_blocks:marble");
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["fancy_blocks:marble"])],
        package: Vec::new(),
    });
    rig.tick(6);
    assert!(matches!(
        rig.client.poll_tick(),
        Err(ClientError::PackageReplacement(_))
    ));
}

#[test]
fn a_replacement_that_does_not_follow_the_rules_stops_the_client_with_the_reason() {
    let refused = |appended: Vec<RegistryAdditions>| {
        let mut rig = Rig::with_only_base_blocks();
        rig.send(ServerMessage::PackageReplaced {
            appended,
            package: Vec::new(),
        });
        rig.tick(6);
        rig.poll_growing().expect_err("refused")
    };
    // An entry the registry already has (stone is number 1).
    assert!(matches!(
        refused(vec![appended_blocks(&["base_blocks:stone"])]),
        ClientError::Translation(TranslationError::AppendedEntryAlreadyListed { .. })
    ));
    // A registry the world has no table for.
    assert!(matches!(
        refused(vec![RegistryAdditions {
            registry: id("nowhere:registry"),
            identifiers: vec![id("a:b")],
        }]),
        ClientError::Translation(TranslationError::RegistryNotInSource(_))
    ));
}

#[test]
fn a_client_whose_registry_refuses_to_grow_stops_with_the_reason_and_so_does_one_that_answers_wrongly()
 {
    let mut rig = Rig::with_only_base_blocks();
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["fancy_blocks:marble"])],
        package: Vec::new(),
    });
    rig.tick(6);
    let error = rig
        .client
        .poll_tick_with(&mut |_, _| Err("no room".to_owned()))
        .expect_err("refused");
    assert!(
        matches!(&error, ClientError::PackageReplacement(reason) if reason.contains("no room")),
        "{error}"
    );

    let mut rig = Rig::with_only_base_blocks();
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["fancy_blocks:marble"])],
        package: Vec::new(),
    });
    rig.tick(6);
    let error = rig
        .client
        .poll_tick_with(&mut |_, _| Ok(vec![1, 2]))
        .expect_err("two numbers for one entry");
    assert!(
        matches!(
            error,
            ClientError::Translation(TranslationError::AppendedEntryCountsDiffer { .. })
        ),
        "{error}"
    );
}

#[test]
fn a_tick_that_is_not_whole_changes_nothing_a_replacement_waits_for_its_tick_completed() {
    let mut rig = Rig::with_only_base_blocks();
    register_block(&mut rig.game, "fancy_blocks:marble");
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["fancy_blocks:marble"])],
        package: Vec::new(),
    });
    // The tick is not finished: nothing is applied and the client's registry has not grown.
    assert!(rig.poll_growing().unwrap().is_none());
    assert!(
        rig.client_game
            .raw_block_if("fancy_blocks:marble")
            .is_none()
    );
    rig.tick(6);
    rig.poll_growing().unwrap().unwrap();
    assert!(
        rig.client_game
            .raw_block_if("fancy_blocks:marble")
            .is_some()
    );
}

#[test]
fn a_client_whose_numbering_stops_agreeing_with_the_servers_when_it_grows_stops_checking_digests() {
    let mut rig = Rig::with_only_base_blocks();
    assert!(
        rig.client.world().verifies_edit_digests(),
        "the numbering agrees at the start"
    );
    // The program gives an entry to something else first (a block of its own that the server does not have), so the server's next number is not the client's.
    register_block(&mut rig.client_game, "own_blocks:extra");
    register_block(&mut rig.game, "fancy_blocks:marble");
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["fancy_blocks:marble"])],
        package: Vec::new(),
    });
    rig.tick(6);
    rig.poll_growing().unwrap().unwrap();
    assert!(
        !rig.client.world().verifies_edit_digests(),
        "the marble is the server's 4 and the client's 5: a digest of the server's numbering means nothing here"
    );
}

#[test]
fn a_replacement_that_is_refused_grows_nothing_the_program_is_not_asked_before_the_message_is_known_good()
 {
    let mut rig = Rig::with_only_base_blocks();
    let asked = std::cell::Cell::new(0);
    // Stone is already the server's number 1: the message is refused before the program is asked for anything.
    rig.send(ServerMessage::PackageReplaced {
        appended: vec![appended_blocks(&["base_blocks:stone"])],
        package: Vec::new(),
    });
    rig.tick(6);
    let error = rig
        .client
        .poll_tick_with(&mut |_, _| {
            asked.set(asked.get() + 1);
            Ok(vec![9])
        })
        .expect_err("refused");
    assert!(matches!(error, ClientError::Translation(_)), "{error}");
    assert_eq!(
        asked.get(),
        0,
        "the program was not asked to grow its registry for a message that is refused"
    );
}

// ---- Ships the client places itself from their rails (`docs/specs/rail-messages-spec.md`) ----

mod rails {
    use super::*;
    use protocol::{GridContent, GridRail, GridState};
    use world_storage::rail::{Centre, Orbit, Rail, RailTime, Spin, encode_rail};
    use world_storage::{MovingGrid, WorldData};

    /// The clock of the rig's world at a tick, while it goes a tick at a time (the welcome has tick 4 at clock 1,004).
    fn clock_at(tick: u64) -> u64 {
        1_000 + tick
    }

    /// Bodies on rails in a world made for the purpose, which is what a server's world does with them: the places a client must find for itself.
    struct Reference {
        world: WorldData,
        ids: Vec<GridId>,
    }

    impl Reference {
        /// `count` bodies; `rails` makes their rails from their numbers (a body that goes round another needs the other's).
        fn new(count: usize, rails: impl Fn(&[GridId]) -> Vec<Rail>) -> Self {
            let game = Game::new(&ALL_PLUGINS);
            let mut world = game.new_world();
            let ids: Vec<GridId> = (0..count)
                .map(|_| {
                    // (The server tells a client to place only ships whose centre of mass is their origin, as a planet's is.)
                    let ship = MovingGrid {
                        centre_of_mass: [0.0; 3],
                        ..game.sample_ship(&world, 0)
                    };
                    world.grids_mut().create(ship)
                })
                .collect();
            for (id, rail) in ids.iter().zip(rails(&ids)) {
                world.grids_mut().get_mut(*id).unwrap().rail = Some(rail);
            }
            Self { world, ids }
        }

        fn rail(&self, index: usize) -> Rail {
            self.world
                .grids()
                .get(self.ids[index])
                .unwrap()
                .rail
                .clone()
                .unwrap()
        }

        /// Where the world puts body `index` at the time of the world `clock`.
        fn pose_at(&mut self, index: usize, clock: u64) -> GridPose {
            let wrong = self
                .world
                .put_ships_on_their_rails(RailTime::of_tick(clock, 20));
            assert!(wrong.is_empty());
            self.world.grids().get(self.ids[index]).unwrap().pose
        }
    }

    fn planet_and_moon(ids: &[GridId]) -> Vec<Rail> {
        vec![
            Rail {
                spin: Some(Spin::new([0.0, 1.0, 0.0], 3600.0, 0.5).unwrap()),
                orbit: Some(
                    Orbit::new(
                        Centre::Point([1000.0, 0.0, -50.0]),
                        [0.0, 1.0, 0.0],
                        2.0e6,
                        40_000.0,
                        1.0,
                    )
                    .unwrap(),
                ),
            },
            Rail {
                spin: None,
                orbit: Some(
                    Orbit::new(Centre::Grid(ids[0]), [0.0, 1.0, 0.0], 3.0e5, 900.0, 0.0).unwrap(),
                ),
            },
        ]
    }

    fn spawn(rig: &mut Rig, id: GridId, pose: GridPose) {
        rig.send(ServerMessage::GridsSpawned(vec![GridState {
            id,
            level: LevelIndex::MAIN,
            pose,
            content: GridContent::Bricks,
        }]));
    }

    fn rail_entry(id: GridId, rail: Option<&Rail>, pose: GridPose) -> GridRail {
        GridRail {
            id,
            rail: rail.map(encode_rail),
            pose,
        }
    }

    /// Spawns the planet and the moon of `reference` where the server has them at `clock_at(tick)` and tells the client their rails, in the tick `tick`.
    fn told_of_both(rig: &mut Rig, reference: &mut Reference, tick: u64) {
        let ids = reference.ids.clone();
        let poses = [
            reference.pose_at(0, clock_at(tick)),
            reference.pose_at(1, clock_at(tick)),
        ];
        for index in 0..2 {
            spawn(rig, ids[index], poses[index]);
        }
        rig.send(ServerMessage::GridRails(
            (0..2)
                .map(|index| rail_entry(ids[index], Some(&reference.rail(index)), poses[index]))
                .collect(),
        ));
        rig.tick(tick);
    }

    fn pose_of(rig: &Rig, id: GridId) -> GridPose {
        rig.client.world().grids().get(id).unwrap().pose
    }

    #[test]
    fn a_planet_and_its_moon_are_where_the_world_puts_them_at_the_end_of_every_tick_with_no_pose_sent()
     {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let mut reference = Reference::new(2, planet_and_moon);
        told_of_both(&mut rig, &mut reference, 6);
        rig.client.poll_tick().unwrap().unwrap();
        for tick in 7..=40 {
            rig.tick(tick);
            rig.client.poll_tick().unwrap().unwrap();
            for index in 0..2 {
                assert_eq!(
                    pose_of(&rig, reference.ids[index]),
                    reference.pose_at(index, clock_at(tick)),
                    "tick {tick}, body {index}"
                );
            }
        }
        // The planet moved (the check is no proof if nothing did).
        assert!(pose_of(&rig, reference.ids[0]) != reference.pose_at(0, clock_at(6) - 1000));
        assert_eq!(rig.client.world().sky_date(), clock_at(40).cast_signed());
    }

    #[test]
    fn a_server_that_poses_a_ship_it_told_the_client_to_place_is_refused() {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let mut reference = Reference::new(2, planet_and_moon);
        told_of_both(&mut rig, &mut reference, 6);
        rig.client.poll_tick().unwrap().unwrap();
        rig.send(ServerMessage::GridsChanged(vec![protocol::GridChange {
            id: reference.ids[0],
            pose: pose_at(5),
        }]));
        rig.tick(7);
        assert!(matches!(
            rig.client.poll_tick(),
            Err(ClientError::PosedARailedGrid(id)) if id == reference.ids[0]
        ));
    }

    #[test]
    fn a_place_that_is_not_the_one_the_client_works_out_is_refused_at_the_end_of_the_tick() {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let mut reference = Reference::new(2, planet_and_moon);
        let right = reference.pose_at(0, clock_at(6));
        // The server's place a tick late, which is a client with a clock that is a tick wrong, or a server whose rule has changed.
        let late = reference.pose_at(0, clock_at(6) - 1);
        assert!(right != late);
        spawn(&mut rig, reference.ids[0], late);
        rig.send(ServerMessage::GridRails(vec![rail_entry(
            reference.ids[0],
            Some(&reference.rail(0)),
            late,
        )]));
        rig.tick(6);
        assert!(matches!(
            rig.client.poll_tick(),
            Err(ClientError::RailDisagrees(id)) if id == reference.ids[0]
        ));
    }

    #[test]
    fn rails_that_cannot_be_followed_are_refused() {
        let reference = Reference::new(2, planet_and_moon);
        let pose = pose_at(0);
        let refused = |entries: Vec<GridRail>, spawned: &[GridId]| {
            let mut rig = Rig::new();
            rig.watch_origin(1);
            for id in spawned {
                spawn(&mut rig, *id, pose);
            }
            rig.send(ServerMessage::GridRails(entries));
            rig.tick(6);
            rig.client.poll_tick().expect_err("refused")
        };
        // Bytes that are no rail.
        let nonsense = GridRail {
            id: reference.ids[0],
            rail: Some(vec![1, 2, 3]),
            pose,
        };
        assert!(matches!(
            refused(vec![nonsense], &reference.ids[..1]),
            ClientError::BadRail(_)
        ));
        // A ship the client was not told of.
        assert!(matches!(
            refused(
                vec![rail_entry(reference.ids[0], Some(&reference.rail(0)), pose)],
                &[]
            ),
            ClientError::UnknownGrid(_)
        ));
        // A moon whose planet has no rail (not told in this message or before it) and a moon told before its planet.
        let moon = rail_entry(reference.ids[1], Some(&reference.rail(1)), pose);
        assert!(matches!(
            refused(vec![moon.clone()], &reference.ids),
            ClientError::RailParent { .. }
        ));
        let planet = rail_entry(reference.ids[0], Some(&reference.rail(0)), pose);
        assert!(matches!(
            refused(vec![moon, planet], &reference.ids),
            ClientError::RailParent { .. }
        ));
    }

    #[test]
    fn a_body_that_goes_round_a_ship_with_a_higher_number_is_refused_though_that_ship_has_a_rail() {
        // The world makes a body that goes round another after it, so that the other is placed first: the client places in the order of the numbers and relies on it.
        let mut reference = Reference::new(2, |ids: &[GridId]| {
            vec![
                Rail {
                    spin: None,
                    orbit: Some(
                        Orbit::new(Centre::Grid(ids[1]), [0.0, 1.0, 0.0], 3.0e5, 900.0, 0.0)
                            .unwrap(),
                    ),
                },
                Rail {
                    spin: Some(Spin::new([0.0, 1.0, 0.0], 3600.0, 0.5).unwrap()),
                    orbit: None,
                },
            ]
        });
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let held = reference.pose_at(1, clock_at(6));
        spawn(&mut rig, reference.ids[0], pose_at(0));
        spawn(&mut rig, reference.ids[1], held);
        // The one with the higher number has its rail, and a place of the turn alone: all well.
        rig.send(ServerMessage::GridRails(vec![rail_entry(
            reference.ids[1],
            Some(&reference.rail(1)),
            held,
        )]));
        rig.tick(6);
        rig.client.poll_tick().unwrap().unwrap();
        // The one with the lower number goes round it: refused, though what it goes round has a rail.
        rig.send(ServerMessage::GridRails(vec![rail_entry(
            reference.ids[0],
            Some(&reference.rail(0)),
            pose_at(0),
        )]));
        rig.tick(7);
        assert!(matches!(
            rig.client.poll_tick(),
            Err(ClientError::RailParent { .. })
        ));
    }

    #[test]
    fn a_body_that_only_turns_keeps_the_place_it_was_sent_and_turns() {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let rails = |_: &[GridId]| {
            vec![Rail {
                spin: Some(Spin::new([0.0, 1.0, 0.0], 3600.0, 0.5).unwrap()),
                orbit: None,
            }]
        };
        let mut reference = Reference::new(1, rails);
        let id = reference.ids[0];
        let base = reference.pose_at(0, clock_at(6));
        spawn(&mut rig, id, base);
        rig.send(ServerMessage::GridRails(vec![rail_entry(
            id,
            Some(&reference.rail(0)),
            base,
        )]));
        rig.tick(6);
        rig.client.poll_tick().unwrap().unwrap();
        for tick in 7..=12 {
            rig.tick(tick);
            rig.client.poll_tick().unwrap().unwrap();
            let held = pose_of(&rig, id);
            assert_eq!(held.position, base.position);
            assert_eq!(
                held.orientation,
                reference.pose_at(0, clock_at(tick)).orientation
            );
        }
        assert!(pose_of(&rig, id).orientation != base.orientation);
    }

    #[test]
    fn a_ship_told_to_be_posed_again_is_the_servers_again() {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let mut reference = Reference::new(2, planet_and_moon);
        told_of_both(&mut rig, &mut reference, 6);
        rig.client.poll_tick().unwrap().unwrap();
        let moon = reference.ids[1];
        let here = pose_at(9);
        rig.send(ServerMessage::GridRails(vec![rail_entry(moon, None, here)]));
        rig.tick(7);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(pose_of(&rig, moon), here);
        // It stays where the server put it, and a pose is the server's to send.
        rig.tick(8);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(pose_of(&rig, moon), here);
        rig.send(ServerMessage::GridsChanged(vec![protocol::GridChange {
            id: moon,
            pose: pose_at(10),
        }]));
        rig.tick(9);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(pose_of(&rig, moon), pose_at(10));
        assert!(rig.client.world().grids().get(moon).unwrap().rail.is_none());
    }

    #[test]
    fn a_clock_the_server_sets_is_the_clock_of_the_end_of_the_tick_and_the_rails_go_by_it() {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let mut reference = Reference::new(2, planet_and_moon);
        told_of_both(&mut rig, &mut reference, 6);
        rig.client.poll_tick().unwrap().unwrap();
        // A jump of a year, in tick 7: the clock is told first, and what follows is of the new clock.
        let jumped = clock_at(6) + 630_720_000;
        rig.send(ServerMessage::SkyDateSet {
            sky_date: jumped.cast_signed(),
        });
        rig.tick(7);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(rig.client.world().sky_date(), jumped.cast_signed());
        for index in 0..2 {
            assert_eq!(
                pose_of(&rig, reference.ids[index]),
                reference.pose_at(index, jumped)
            );
        }
        // And the next tick goes on from it.
        rig.tick(8);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(rig.client.world().sky_date(), (jumped + 1).cast_signed());
        assert_eq!(
            pose_of(&rig, reference.ids[1]),
            reference.pose_at(1, jumped + 1)
        );
        // A clock set in the same tick as a rail is what the check of the rail is made at.
        let mut rig = Rig::new();
        rig.watch_origin(1);
        rig.send(ServerMessage::SkyDateSet { sky_date: 5_000 });
        let at_the_jump = reference.pose_at(0, 5_000);
        spawn(&mut rig, reference.ids[0], at_the_jump);
        rig.send(ServerMessage::GridRails(vec![rail_entry(
            reference.ids[0],
            Some(&reference.rail(0)),
            at_the_jump,
        )]));
        rig.tick(6);
        rig.client.poll_tick().unwrap().unwrap();
        assert_eq!(rig.client.world().sky_date(), 5_000);
    }

    #[test]
    fn a_moon_whose_planet_has_gone_is_an_error_at_the_end_of_the_tick() {
        let mut rig = Rig::new();
        rig.watch_origin(1);
        let mut reference = Reference::new(2, planet_and_moon);
        told_of_both(&mut rig, &mut reference, 6);
        rig.client.poll_tick().unwrap().unwrap();
        rig.send(ServerMessage::GridsDespawned(vec![reference.ids[0]]));
        rig.tick(7);
        assert!(matches!(
            rig.client.poll_tick(),
            Err(ClientError::RailParent { .. })
        ));
    }
}
