//! What clients see of a server, checked through the loopback transport with the pretend game of
//! `world_storage::test_support`.

use std::sync::{Arc, Mutex};

use binary_codec::{ByteReader, DecodeError};
use entities::{ComponentBag, EntityCatalog, EntityKindSpec, Hidden};
use identity::{ChallengeSource, Identity};
use namespaced_id::NamespacedId;
use protocol::{
    ClientId, ClientMessage, EntityChange, EntityId, MAXIMUM_CHAT_LENGTH, Message, Nickname,
    PROTOCOL_VERSION, ServerMessage, Speaker, Tick,
};
use server::GridView;
use server::test_support::{LogicEvent, ScriptedLogic};
use server::{Audience, LeaveReason, Server, ServerConfig, SplitPart, StepReport, StructureChange};
use transport::loopback::{LoopbackConnection, LoopbackConnector, loopback_listener};
use transport::{Connection, ConnectionClosed};
use voxel_space::{
    BrickBox, BrickCoordinate, EntityPose, GridId, GridPose, LevelIndex, Orientation,
    VoxelCoordinate, WorldPosition,
};
use world_storage::ParsedWorld;
use world_storage::WorldData;
use world_storage::test_support::{
    ALL_PLUGINS, Game, Plugin, brick, id, main_level_id, sample_world,
};

fn game_id() -> NamespacedId {
    id("test_game:game")
}

/// A client of the server under test: it speaks the protocol and remembers nothing else.
struct TestClient {
    connection: LoopbackConnection,
    identity: Identity,
    /// What this client asks to be called in its hello.
    nickname: String,
}

impl TestClient {
    fn send(&mut self, message: &ClientMessage) {
        self.connection.send(message.encode()).unwrap();
    }

    fn hello(&mut self) {
        self.send(&self.identity.hello(&game_id(), &self.nickname));
    }

    /// Answers the server's challenge, which is the only thing it has sent since the hello. The server
    /// welcomes the client in the tick after.
    fn prove(&mut self) {
        let frame = self
            .connection
            .receive()
            .unwrap()
            .expect("the server challenged the client");
        let proof = self
            .identity
            .answer(&game_id(), &frame)
            .expect("the first thing the server sends is its challenge");
        self.send(&proof);
    }

    fn watch(&mut self, center: BrickCoordinate, radius: u32) {
        self.watch_with_free(center, radius, &[]);
    }

    /// Watches a region round `center` and, as well, free regions (of a viewpoint with no body), each a centre and a radius.
    fn watch_with_free(
        &mut self,
        center: BrickCoordinate,
        radius: u32,
        free: &[(BrickCoordinate, u32)],
    ) {
        self.send(&ClientMessage::SetInterest {
            level: LevelIndex::MAIN,
            region: BrickBox::around(center, radius),
            free: free
                .iter()
                .map(|&(center, radius)| BrickBox::around(center, radius))
                .collect(),
        });
    }

    fn place(&mut self, at: [i8; 3], block: u8) {
        self.send(&ClientMessage::GameMessage {
            kind: id("test_game:set_block"),
            payload: vec![at[0] as u8, at[1] as u8, at[2] as u8, block],
        });
    }

    /// Everything the server has sent since the last call.
    fn received(&mut self) -> Vec<ServerMessage> {
        let mut messages = Vec::new();
        while let Some(frame) = self.connection.receive().unwrap_or(None) {
            messages.push(ServerMessage::decode(&frame).expect("the server sends valid frames"));
        }
        messages
    }

    fn raw_frames(&mut self) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        while let Some(frame) = self.connection.receive().unwrap_or(None) {
            frames.push(frame);
        }
        frames
    }
}

struct Harness {
    server: Server,
    connector: LoopbackConnector,
    events: Arc<Mutex<Vec<LogicEvent>>>,
    /// How many clients have connected: each gets an identity of its own.
    connected: std::cell::Cell<u8>,
}

impl Harness {
    /// A server whose game lets clients place blocks with `test_game:set_block` messages: three
    /// signed voxel coordinates and a block number (a raw id in the fixture's block registry).
    fn new(game: &Game, world: WorldData, config: ServerConfig) -> Self {
        let logic = ScriptedLogic::new().on_message(|_, kind, payload, world| {
            if *kind == id("test_game:set_block") {
                let channel = world
                    .data()
                    .main()
                    .overrides
                    .layout()
                    .channel_index(&id("core:block"))
                    .unwrap();
                let at = VoxelCoordinate::new(
                    i128::from(payload[0] as i8),
                    i128::from(payload[1] as i8),
                    i128::from(payload[2] as i8),
                );
                world
                    .grid(GridId::root(LevelIndex::MAIN))
                    .unwrap()
                    .set(channel, at, u32::from(payload[3]))
                    .unwrap();
            }
        });
        Self::with_logic(game, world, config, logic)
    }

    fn with_logic(
        game: &Game,
        world: WorldData,
        config: ServerConfig,
        logic: ScriptedLogic,
    ) -> Self {
        let (listener, connector) = loopback_listener();
        let events = logic.events();
        let server = Server::new(
            config.with_counted_challenges(1),
            world,
            &game.registries(),
            Box::new(logic),
            Box::new(listener),
        )
        .unwrap();
        Self {
            server,
            connector,
            events,
            connected: std::cell::Cell::new(0),
        }
    }

    /// Logs these clients in: the hello, a tick (in which the server challenges them), their proofs, and a tick
    /// (in which it welcomes them). What the server sent them from the welcome on is still to be read.
    fn log_in(&mut self, clients: &mut [&mut TestClient]) {
        for client in clients.iter_mut() {
            client.hello();
        }
        self.server.step();
        for client in clients.iter_mut() {
            client.prove();
        }
        self.server.step();
    }

    /// A client that says it is this identity, whoever it has connected as before.
    fn connect_as(&self, identity: Identity) -> TestClient {
        TestClient {
            connection: self.connector.connect().unwrap(),
            identity,
            nickname: "player".to_owned(),
        }
    }

    fn connect(&self) -> TestClient {
        self.connected.set(self.connected.get() + 1);
        TestClient {
            connection: self.connector.connect().unwrap(),
            identity: Identity::from_secret([self.connected.get(); 32]),
            nickname: "player".to_owned(),
        }
    }

    /// A client that asks to be called `nickname`.
    fn connect_named(&self, nickname: &str) -> TestClient {
        let mut client = self.connect();
        client.nickname = nickname.to_owned();
        client
    }

    fn logic_events(&self) -> Vec<LogicEvent> {
        self.events.lock().unwrap().clone()
    }
}

fn default_harness() -> (Game, Harness) {
    let game = Game::new(&ALL_PLUGINS);
    let harness = Harness::new(&game, game.new_world(), ServerConfig::new(game_id()));
    (game, harness)
}

fn block_of(game: &Game, name: &str) -> u8 {
    game.raw_block(name).try_into().unwrap()
}

#[test]
fn a_joining_client_is_challenged_then_welcomed_with_a_description_it_can_load() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    client.hello();
    // The first tick: the server has been told who the client says it is, and challenges it.
    let challenged = harness.server.step();
    assert_eq!(challenged.tick, Tick::new(1));
    assert!(challenged.joined.is_empty(), "not before the proof");
    assert_eq!(
        client
            .connection
            .receive()
            .unwrap()
            .map(|frame| ServerMessage::decode(&frame).unwrap()),
        Some(ServerMessage::Challenge {
            nonce: ChallengeSource::counter(1).next_challenge()
        })
    );
    assert_eq!(harness.logic_events(), [LogicEvent::Tick(Tick::new(1))]);
    // (`prove` reads the challenge from the connection; send the proof by hand here.)
    let proof = identity::Identity::from_secret([1; 32])
        .prove(&game_id(), &ChallengeSource::counter(1).next_challenge());
    client.send(&ClientMessage::Prove { signature: proof });
    let report = harness.server.step();

    assert_eq!(report.tick, Tick::new(2));
    assert_eq!(report.joined, [ClientId::new(1)]);
    assert!(report.left.is_empty());
    let messages = client.received();
    let [
        ServerMessage::Welcome(welcome),
        ServerMessage::TickCompleted { tick },
    ] = &messages[..]
    else {
        panic!("expected a welcome and a tick, got {messages:?}");
    };
    assert_eq!(*tick, Tick::new(2));
    assert_eq!(welcome.protocol_version, PROTOCOL_VERSION);
    assert_eq!(welcome.game, game_id());
    assert_eq!(welcome.client, ClientId::new(1));
    assert_eq!(welcome.ticks_per_second, 20);
    assert_eq!(
        welcome.tick,
        Tick::new(1),
        "the last tick completed before joining"
    );
    // (The world's clock goes on a tick at the start of each, from 0, so it was 1 when tick 1 was completed.)
    assert_eq!(welcome.sky_date, 1, "the clock of the world at that tick");
    assert_eq!(
        harness.server.player_key(ClientId::new(1)),
        Some(Identity::from_secret([1; 32]).player_key())
    );

    let mut receiver = Game::new(&ALL_PLUGINS);
    let parsed = ParsedWorld::parse(&welcome.world_description).unwrap();
    assert_eq!(parsed.world_seed(), harness.server.world().world_seed);
    let (described, report) = parsed.load(receiver.load_context()).unwrap();
    assert!(report.missing_content.is_empty());
    assert_eq!(described.main().overrides.brick_count(), 0);
    assert_eq!(
        harness.logic_events(),
        [
            LogicEvent::Tick(Tick::new(1)),
            LogicEvent::Joined(ClientId::new(1)),
            LogicEvent::Tick(Tick::new(2))
        ]
    );
}

#[test]
fn a_world_that_has_run_before_welcomes_with_its_own_clock_not_the_count_of_ticks_of_this_run() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    // A world saved at tick 5,000 of its time and started again: this run's ticks start from 1, the world's clock from 5,001.
    world.set_clock(5_000);
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    let messages = client.received();
    let Some(ServerMessage::Welcome(welcome)) = messages.first() else {
        panic!("expected a welcome first, got {messages:?}");
    };
    assert_eq!(welcome.tick, Tick::new(1));
    assert_eq!(welcome.sky_date, 5_001);
    // And the clock minus the tick is what a client adds to a tick to know the time of the world: it is the same at every later tick.
    harness.server.step();
    harness.server.step();
    assert_eq!(harness.server.world().clock(), 5_004);
    assert_eq!(harness.server.tick(), Tick::new(4));
}

#[test]
fn the_package_in_the_config_is_in_every_welcome_unread_and_without_one_the_welcome_has_none() {
    let game = Game::new(&ALL_PLUGINS);
    let package = vec![9, 8, 7, 6];
    for (config, expected) in [
        (
            ServerConfig::new(game_id()).with_package(package.clone()),
            package,
        ),
        (ServerConfig::new(game_id()), Vec::new()),
    ] {
        let mut harness = Harness::new(&game, game.new_world(), config);
        let mut first = harness.connect();
        let mut second = harness.connect();
        harness.log_in(&mut [&mut first, &mut second]);
        for client in [&mut first, &mut second] {
            let welcomes: Vec<Vec<u8>> = client
                .received()
                .into_iter()
                .filter_map(|message| match message {
                    ServerMessage::Welcome(welcome) => Some(welcome.package),
                    _ => None,
                })
                .collect();
            assert_eq!(welcomes, std::slice::from_ref(&expected));
        }
    }
}

#[test]
fn clients_get_ids_in_the_order_they_connected_and_each_gets_its_own_stream() {
    let (_, mut harness) = default_harness();
    let mut first = harness.connect();
    let mut second = harness.connect();
    second.hello();
    first.hello();
    harness.server.step();
    second.prove();
    first.prove();
    harness.server.step();
    let welcome_of = |messages: Vec<ServerMessage>| match &messages[0] {
        ServerMessage::Welcome(welcome) => welcome.client,
        other => panic!("{other:?}"),
    };
    assert_eq!(welcome_of(first.received()), ClientId::new(1));
    assert_eq!(welcome_of(second.received()), ClientId::new(2));
    assert_eq!(
        harness.server.connected_clients().collect::<Vec<_>>(),
        [ClientId::new(1), ClientId::new(2)]
    );
}

fn refusal_cases() -> Vec<(&'static str, Vec<Vec<u8>>, &'static str)> {
    let hello = |protocol_version, game: &str| {
        ClientMessage::Hello {
            protocol_version,
            game: id(game),
            player_key: Identity::from_secret([200; 32]).player_key(),
            nickname: String::new(),
        }
        .encode()
    };
    vec![
        (
            "wrong version",
            vec![hello(PROTOCOL_VERSION + 1, "test_game:game")],
            "protocol version",
        ),
        (
            "wrong game",
            vec![hello(PROTOCOL_VERSION, "other_game:game")],
            "other_game:game",
        ),
        ("garbage", vec![vec![200, 1, 2]], "malformed"),
        ("empty frame", vec![vec![]], "malformed"),
        (
            "not hello first",
            vec![
                ClientMessage::SetInterest {
                    level: LevelIndex::MAIN,
                    region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                    free: Vec::new(),
                }
                .encode(),
            ],
            "hello",
        ),
        (
            "hello twice",
            vec![
                hello(PROTOCOL_VERSION, "test_game:game"),
                hello(PROTOCOL_VERSION, "test_game:game"),
            ],
            "must follow the challenge",
        ),
        (
            "proof before hello",
            vec![ClientMessage::Prove { signature: [0; 64] }.encode()],
            "hello",
        ),
        (
            "a proof that is not one",
            vec![
                hello(PROTOCOL_VERSION, "test_game:game"),
                ClientMessage::Prove { signature: [7; 64] }.encode(),
            ],
            "not good",
        ),
    ]
}

#[test]
fn clients_that_break_the_protocol_are_told_why_and_dropped() {
    for (name, frames, expected_reason) in refusal_cases() {
        let (_, mut harness) = default_harness();
        let mut client = harness.connect();
        for frame in frames {
            client.connection.send(frame).unwrap();
        }
        let report = harness.server.step();
        let [(id_, LeaveReason::Refused(reason))] = &report.left[..] else {
            panic!("{name}: {report:?}");
        };
        assert_eq!(*id_, ClientId::new(1), "{name}");
        assert!(reason.contains(expected_reason), "{name}: {reason}");
        assert_eq!(harness.server.connected_clients().count(), 0, "{name}");
        let messages = client.received();
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, ServerMessage::Disconnected { reason } if reason.contains(expected_reason))),
            "{name}: {messages:?}"
        );
        assert_eq!(client.connection.receive(), Err(ConnectionClosed), "{name}");
        // A client that was refused before joining never reached the game.
        if name != "hello twice" {
            assert!(
                !harness
                    .logic_events()
                    .iter()
                    .any(|event| matches!(event, LogicEvent::Joined(_))),
                "{name}"
            );
        }
    }
}

#[test]
fn a_client_that_never_says_hello_is_dropped_after_the_timeout() {
    let game = Game::new(&ALL_PLUGINS);
    let mut config = ServerConfig::new(game_id());
    config.handshake_timeout_ticks = 3;
    let mut harness = Harness::new(&game, game.new_world(), config);
    let mut silent = harness.connect();
    for _ in 0..3 {
        assert!(harness.server.step().left.is_empty());
    }
    let report = harness.server.step();
    assert!(
        matches!(&report.left[..], [(_, LeaveReason::Refused(reason))] if reason.contains("hello"))
    );
    assert!(matches!(
        &silent.received()[..],
        [ServerMessage::Disconnected { .. }]
    ));
}

/// The pull at the origin of the main level and of the second level of [`two_level_world`], as a server with this config works it out on its first tick.
fn pulls_at_the_origins(game: &Game, config: ServerConfig) -> [[f64; 3]; 2] {
    let (world, second) = two_level_world(game);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let slot = Arc::clone(&seen);
    let logic = ScriptedLogic::new().on_tick(move |_, world| {
        let origin = WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]);
        slot.lock().unwrap().push([
            world.gravity_at(LevelIndex::MAIN, origin),
            world.gravity_at(second, origin),
        ]);
    });
    let mut harness = Harness::with_logic(game, world, config, logic);
    harness.server.step();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "the game logic ran for one tick");
    seen[0]
}

#[test]
fn the_pull_a_config_gives_a_level_is_the_pull_there_and_in_no_other_and_a_level_the_world_lacks_is_ignored()
 {
    let game = Game::new(&ALL_PLUGINS);
    let mut config = ServerConfig::new(game_id());
    config.gravity.base = [0.0, -7.0, 0.0];
    let base = [0.0, -7.0, 0.0];
    assert_eq!(pulls_at_the_origins(&game, config.clone()), [base, base]);

    // A level the world does not have is ignored.
    config.level_gravity = vec![(id("test_content:nowhere"), [0.0, 99.0, 0.0])];
    assert_eq!(pulls_at_the_origins(&game, config.clone()), [base, base]);

    // The pull of the second level is its own, and the main level keeps the base.
    config
        .level_gravity
        .push((id("test_content:second"), [1.0, -3.0, 0.5]));
    assert_eq!(
        pulls_at_the_origins(&game, config.clone()),
        [base, [1.0, -3.0, 0.5]]
    );

    // And the main level's, the other way round.
    config.level_gravity = vec![(main_level_id(), [0.0; 3])];
    assert_eq!(pulls_at_the_origins(&game, config), [[0.0; 3], base]);
}

#[test]
fn watching_a_region_tells_the_client_which_generator_made_each_part() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.received();

    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    let messages = client.received();
    let [
        ServerMessage::InterestChanged {
            level: LevelIndex::MAIN,
            region,
            free: _,
            assignments,
        },
        ServerMessage::TickCompleted { tick },
    ] = &messages[..]
    else {
        panic!("{messages:?}");
    };
    assert_eq!(*region, BrickBox::around(BrickCoordinate::ORIGIN, 1));
    assert_eq!(*tick, Tick::new(3));
    // Bricks -1..=1 straddle the origin, so with cubes of 8 bricks the region touches 2 x 2 x 2 cubes.
    assert_eq!(assignments.len(), 8);
    let flat = harness
        .server
        .world()
        .main()
        .terrain
        .generators()
        .runtime_id(&id("base_terrain:flat_v1"))
        .unwrap();
    for assignment in assignments {
        assert_eq!(assignment.cube.level(), 3);
        assert_eq!(assignment.generator, Some(flat.raw()));
        assert!(
            harness
                .server
                .world()
                .main()
                .terrain
                .assigned_generator(assignment.cube.origin())
                .is_some(),
            "the server assigned it too"
        );
    }
}

#[test]
fn unedited_terrain_is_never_sent_and_edited_bricks_are_sent_when_they_come_into_view() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    game.set_block(&mut world, [1, 2, 3], "base_blocks:stone"); // brick (0, 0, 0)
    game.set_block(&mut world, [100, 0, 0], "fancy_blocks:marble"); // brick (3, 0, 0)
    game.set_block(&mut world, [3000, 0, 0], "fancy_blocks:glass"); // brick (93, 0, 0), far away
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.received();

    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    let messages = client.received();
    let sent_bricks: Vec<_> = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::BrickContents {
                grid: GridId::MAIN,
                brick,
                ..
            } => Some(*brick),
            _ => None,
        })
        .collect();
    assert_eq!(sent_bricks, [brick(0, 0, 0)]);
    assert!(
        matches!(
            messages[0],
            ServerMessage::InterestChanged {
                level: LevelIndex::MAIN,
                ..
            }
        ),
        "the region change comes first"
    );

    // Moving the region right gains a slab; only the edited brick in the gained part is sent, and
    // the brick left behind is not mentioned again.
    client.watch(brick(3, 0, 0), 1);
    harness.server.step();
    let messages = client.received();
    let sent_bricks: Vec<_> = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::BrickContents {
                grid: GridId::MAIN,
                brick,
                ..
            } => Some(*brick),
            _ => None,
        })
        .collect();
    assert_eq!(sent_bricks, [brick(3, 0, 0)]);
    let ServerMessage::InterestChanged {
        level: LevelIndex::MAIN,
        region,
        free: _,
        assignments,
    } = &messages[0]
    else {
        panic!("{messages:?}");
    };
    // Every newly watched brick has an assignment cube telling the client who generates it.
    for watched in region.bricks() {
        assert!(
            assignments.iter().any(|a| a.cube.contains(watched)),
            "{watched} has no assignment"
        );
    }

    // Asking for the same region again changes nothing.
    client.watch(brick(3, 0, 0), 1);
    harness.server.step();
    assert!(matches!(
        &client.received()[..],
        [ServerMessage::TickCompleted { .. }]
    ));
}

#[test]
fn the_contents_sent_are_exactly_the_servers_brick() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    game.set_block(&mut world, [1, 2, 3], "base_blocks:stone");
    game.set(&mut world, [1, 2, 3], "core:temperature", 77);
    let expected = Arc::clone(world.main().overrides.brick(brick(0, 0, 0)).unwrap());
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.watch(BrickCoordinate::ORIGIN, 0);
    harness.server.step();
    let contents = client
        .received()
        .into_iter()
        .find_map(|m| match m {
            ServerMessage::BrickContents {
                grid: GridId::MAIN,
                contents,
                ..
            } => Some(contents),
            _ => None,
        })
        .expect("the edited brick was sent");
    assert_eq!(*contents, *expected);
}

#[test]
fn a_first_edit_sends_the_whole_brick_and_later_edits_send_only_changes() {
    // The fixture's terrain is stone at this depth, so marble and dirt are real changes.
    let (game, mut harness) = default_harness();
    let marble = block_of(&game, "fancy_blocks:marble");
    let dirt = block_of(&game, "base_blocks:dirt");
    let mut watcher = harness.connect();
    let mut elsewhere = harness.connect();
    let mut builder = harness.connect();
    harness.log_in(&mut [&mut watcher, &mut elsewhere, &mut builder]);
    watcher.watch(BrickCoordinate::ORIGIN, 1);
    elsewhere.watch(brick(50, 0, 0), 1);
    harness.server.step();
    for client in [&mut watcher, &mut elsewhere, &mut builder] {
        client.received();
    }

    // The brick has never been edited, so the watcher cannot apply a change to what it generated
    // itself... it is sent the brick.
    builder.place([1, 2, 3], marble);
    harness.server.step();
    let messages = watcher.received();
    let [
        ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: edited,
            contents,
        },
        ServerMessage::TickCompleted { .. },
    ] = &messages[..]
    else {
        panic!("{messages:?}");
    };
    assert_eq!(*edited, brick(0, 0, 0));
    assert_eq!(
        *contents,
        *harness
            .server
            .world()
            .main()
            .overrides
            .brick(brick(0, 0, 0))
            .unwrap()
    );
    assert!(matches!(
        &elsewhere.received()[..],
        [ServerMessage::TickCompleted { .. }]
    ));
    assert!(matches!(
        &builder.received()[..],
        [ServerMessage::TickCompleted { .. }]
    ));

    // Now the brick is edited, so further edits go as changes, several in one message, with the
    // digest of the result.
    builder.place([1, 2, 4], dirt);
    builder.place([1, 2, 5], dirt);
    builder.place([1, 2, 3], marble); // already marble: not a change
    harness.server.step();
    let messages = watcher.received();
    let [
        ServerMessage::VoxelEdits {
            grid: GridId::MAIN,
            brick: edited,
            changes,
            resulting_digest,
        },
        ServerMessage::TickCompleted { .. },
    ] = &messages[..]
    else {
        panic!("{messages:?}");
    };
    assert_eq!(*edited, brick(0, 0, 0));
    assert_eq!(changes.len(), 2);
    assert_eq!(
        changes[0].voxel.index(),
        VoxelCoordinate::new(1, 2, 4).split().1.index()
    );
    assert_eq!(
        (changes[0].value, changes[1].value),
        (u32::from(dirt), u32::from(dirt))
    );
    assert_eq!(
        *resulting_digest,
        harness
            .server
            .world()
            .main()
            .overrides
            .brick(brick(0, 0, 0))
            .unwrap()
            .content_digest()
    );
}

#[test]
fn a_brick_that_comes_into_view_in_the_tick_it_is_edited_is_sent_once() {
    let (game, mut harness) = default_harness();
    let marble = block_of(&game, "fancy_blocks:marble");
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.watch(brick(10, 0, 0), 0);
    harness.server.step();
    client.received();

    // In the same tick: the client asks to watch brick (0, 0, 0), and someone edits it.
    let mut builder = harness.connect();
    builder.hello();
    harness.server.step();
    builder.prove();
    harness.server.step();
    client.received();
    client.watch(BrickCoordinate::ORIGIN, 0);
    builder.place([1, 2, 3], marble);
    harness.server.step();
    let messages = client.received();
    assert_eq!(
        messages
            .iter()
            .filter(|m| matches!(
                m,
                ServerMessage::BrickContents {
                    grid: GridId::MAIN,
                    ..
                } | ServerMessage::VoxelEdits {
                    grid: GridId::MAIN,
                    ..
                }
            ))
            .count(),
        1,
        "{messages:?}"
    );
    assert!(matches!(
        messages[1],
        ServerMessage::BrickContents {
            grid: GridId::MAIN,
            ..
        }
    ));
}

#[test]
fn game_messages_reach_exactly_their_audience() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_tick(|tick, world| {
        if tick == Tick::new(5) {
            world.send(Audience::Everyone, id("test_game:all"), vec![1]);
            world.send(
                Audience::Client(ClientId::new(2)),
                id("test_game:second"),
                vec![2],
            );
            world.send(
                Audience::Watching(LevelIndex::MAIN, BrickCoordinate::ORIGIN),
                id("test_game:near_origin"),
                vec![3],
            );
            world.send(
                Audience::Client(ClientId::new(77)),
                id("test_game:nobody"),
                vec![4],
            );
        }
    });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let mut first = harness.connect();
    let mut second = harness.connect();
    harness.log_in(&mut [&mut first, &mut second]);
    first.watch(BrickCoordinate::ORIGIN, 0);
    second.watch(brick(9, 9, 9), 0);
    harness.server.step();
    harness.server.step();
    first.received();
    second.received();

    harness.server.step();
    let kinds = |messages: Vec<ServerMessage>| -> Vec<String> {
        messages
            .into_iter()
            .filter_map(|m| match m {
                ServerMessage::GameMessage { kind, .. } => Some(kind.to_string()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        kinds(first.received()),
        ["test_game:all", "test_game:near_origin"]
    );
    assert_eq!(
        kinds(second.received()),
        ["test_game:all", "test_game:second"]
    );
}

#[test]
fn a_game_message_from_a_client_reaches_the_game_in_order() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    for payload in [1u8, 2, 3] {
        client.send(&ClientMessage::GameMessage {
            kind: id("test_game:note"),
            payload: vec![payload],
        });
    }
    harness.server.step();
    let received: Vec<_> = harness
        .logic_events()
        .into_iter()
        .filter_map(|event| match event {
            LogicEvent::Message { payload, .. } => Some(payload[0]),
            _ => None,
        })
        .collect();
    assert_eq!(received, [1, 2, 3]);
}

#[test]
fn leaving_by_goodbye_or_by_closing_is_reported_to_the_game() {
    let (_, mut harness) = default_harness();
    let mut polite = harness.connect();
    let mut abrupt = harness.connect();
    let mut staying = harness.connect();
    harness.log_in(&mut [&mut polite, &mut abrupt, &mut staying]);
    harness.server.step();
    polite.send(&ClientMessage::Goodbye);
    drop(abrupt);
    let report: StepReport = harness.server.step();
    assert_eq!(
        report.left,
        [
            (ClientId::new(1), LeaveReason::Goodbye),
            (ClientId::new(2), LeaveReason::ConnectionClosed)
        ]
    );
    assert_eq!(
        harness.server.connected_clients().collect::<Vec<_>>(),
        [ClientId::new(3)]
    );
    let events = harness.logic_events();
    assert!(events.contains(&LogicEvent::Left(ClientId::new(1))));
    assert!(events.contains(&LogicEvent::Left(ClientId::new(2))));
    assert!(!events.contains(&LogicEvent::Left(ClientId::new(3))));
    // The server keeps ticking and the remaining client keeps receiving.
    harness.server.step();
    let last = staying.received().pop().unwrap();
    assert_eq!(last, ServerMessage::TickCompleted { tick: Tick::new(5) });
}

#[test]
fn watching_more_than_the_limit_is_refused_without_the_server_doing_the_work() {
    let game = Game::new(&ALL_PLUGINS);
    let mut config = ServerConfig::new(game_id());
    config.maximum_watched_bricks = 27;
    let mut harness = Harness::new(&game, game.new_world(), config);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.watch(BrickCoordinate::ORIGIN, 1); // exactly 27 bricks: allowed
    assert!(harness.server.step().left.is_empty());
    client.watch(BrickCoordinate::ORIGIN, 2); // 125 bricks
    let report = harness.server.step();
    assert!(
        matches!(&report.left[..], [(_, LeaveReason::Refused(reason))] if reason.contains("limit"))
    );
    // A request for everything must not hang or exhaust memory either.
    let mut greedy = harness.connect();
    harness.log_in(&mut [&mut greedy]);
    greedy.send(&ClientMessage::SetInterest {
        level: LevelIndex::MAIN,
        region: BrickBox::around(BrickCoordinate::ORIGIN, u32::MAX),
        free: Vec::new(),
    });
    let report = harness.server.step();
    assert!(matches!(&report.left[..], [(_, LeaveReason::Refused(_))]));
}

#[test]
fn every_client_sees_each_tick_exactly_once_in_order_whether_or_not_it_watches_anything() {
    let (_, mut harness) = default_harness();
    let mut early = harness.connect();
    harness.log_in(&mut [&mut early]);
    for _ in 0..3 {
        harness.server.step();
    }
    let mut late = harness.connect();
    harness.log_in(&mut [&mut late]);
    for _ in 0..3 {
        harness.server.step();
    }
    let ticks = |messages: Vec<ServerMessage>| -> Vec<u64> {
        messages
            .into_iter()
            .filter_map(|m| match m {
                ServerMessage::TickCompleted { tick } => Some(tick.get()),
                _ => None,
            })
            .collect()
    };
    // Each is sent every tick from the one it was welcomed in (the second tick of its login), once and in order.
    assert_eq!(ticks(early.received()), [2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(ticks(late.received()), [7, 8, 9, 10]);
}

#[test]
fn editing_terrain_whose_generator_is_not_loaded_is_an_error_not_a_crash() {
    // A world with terrain from a generator the server does not have.
    let everything = Game::new(&ALL_PLUGINS);
    let bytes = everything.save(&sample_world(&everything));
    let mut reduced = Game::new(&[Plugin::BaseBlocks]);
    let (world, _) = reduced.load(&bytes).unwrap();

    let grass = reduced.raw_block("base_blocks:grass");
    let outcome = Arc::new(Mutex::new(None));
    let recorded = Arc::clone(&outcome);
    let logic = ScriptedLogic::new().on_tick(move |_, world| {
        let channel = world
            .data()
            .main()
            .overrides
            .layout()
            .channel_index(&id("core:block"))
            .unwrap();
        // Brick (100, 0, 0) was generated by fancy_terrain:cliffs_v1; brick (-50, 0, 0) is fine.
        let unavailable = world.grid(GridId::root(LevelIndex::MAIN)).unwrap().set(
            channel,
            VoxelCoordinate::new(100 * 32, 5, 5),
            grass,
        );
        let available = world.grid(GridId::root(LevelIndex::MAIN)).unwrap().set(
            channel,
            VoxelCoordinate::new(-50 * 32, 5, 5),
            grass,
        );
        *recorded.lock().unwrap() = Some((unavailable, available));
    });
    let mut harness = Harness::with_logic(&reduced, world, ServerConfig::new(game_id()), logic);
    harness.server.step();
    let (unavailable, available) = outcome.lock().unwrap().take().unwrap();
    assert_eq!(
        unavailable.unwrap_err(),
        server::AccessError::TerrainUnavailable {
            generator: id("fancy_terrain:cliffs_v1")
        }
    );
    assert_eq!(available, Ok(true));
}

#[test]
fn a_brick_that_holds_one_value_everywhere_says_so_whether_generated_or_edited() {
    let outcome = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&outcome);
    let logic = ScriptedLogic::new().on_tick(move |tick, world| {
        let channel = world
            .data()
            .main()
            .overrides
            .layout()
            .channel_index(&id("core:block"))
            .unwrap();
        let sky = BrickCoordinate::new(0, 40, 0);
        let mut found = Vec::new();
        found.push(
            world
                .grid(GridId::root(LevelIndex::MAIN))
                .unwrap()
                .uniform_value(channel, sky),
        );
        // Editing one voxel of the brick makes it not uniform any more; changing it back does not
        // need to make it uniform again.
        if tick.get() == 1 {
            let _ = world.grid(GridId::root(LevelIndex::MAIN)).unwrap().set(
                channel,
                VoxelCoordinate::new(3, 40 * 32, 3),
                7,
            );
            found.push(
                world
                    .grid(GridId::root(LevelIndex::MAIN))
                    .unwrap()
                    .uniform_value(channel, sky),
            );
        }
        // A level that does not exist is an error.
        found.push(
            world
                .grid(GridId::root(LevelIndex::new(9)))
                .map_or_else(Err, |mut grid| grid.uniform_value(channel, sky)),
        );
        recorded.lock().unwrap().push((tick.get(), found));
    });
    let game = Game::new(&[Plugin::BaseBlocks]);
    let world = game.new_world();
    let mut harness = Harness::with_logic(&game, world, ServerConfig::new(game_id()), logic);
    harness.server.step();
    harness.server.step();
    let results = outcome.lock().unwrap().clone();
    let air = game.raw_block("base_blocks:air");
    // First tick: the sky is all air; after the edit it is not all anything.
    assert_eq!(results[0].1[0], Ok(Some(air)));
    assert_eq!(results[0].1[1], Ok(None));
    assert_eq!(
        results[0].1[2],
        Err(server::AccessError::NoSuchLevel(LevelIndex::new(9)))
    );
    // Second tick: it stays edited.
    assert_eq!(results[1].1[0], Ok(None));
}

/// Runs a fixed scenario and returns every frame each client received.
fn scenario_frames() -> Vec<Vec<Vec<u8>>> {
    let (game, mut harness) = default_harness();
    let blocks = [
        "fancy_blocks:glass",
        "fancy_blocks:marble",
        "base_blocks:dirt",
    ]
    .map(|name| block_of(&game, name));
    let mut clients = [harness.connect(), harness.connect(), harness.connect()];
    harness.log_in(&mut clients.iter_mut().collect::<Vec<_>>());
    clients[0].watch(BrickCoordinate::ORIGIN, 2);
    clients[1].watch(brick(1, 0, 0), 1);
    for step in 0..12i8 {
        clients[(step % 3) as usize].place([step, step % 5, -step], blocks[(step % 3) as usize]);
        if step == 6 {
            clients[0].watch(brick(1, 0, 1), 2);
        }
        harness.server.step();
    }
    let mut frames: Vec<Vec<Vec<u8>>> = clients.iter_mut().map(TestClient::raw_frames).collect();
    // The frames are only comparable if there was something to compare.
    assert!(frames.iter().all(|f| f.len() >= 12));
    frames.shrink_to_fit();
    frames
}

#[test]
fn the_same_inputs_give_byte_identical_streams() {
    assert_eq!(scenario_frames(), scenario_frames());
}

#[test]
fn a_region_that_moves_partly_sends_only_the_bricks_it_gains_and_shrinking_sends_nothing_new() {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    game.set_block(&mut world, [1, 2, 3], "base_blocks:dirt"); // brick (0, 0, 0)
    game.set_block(&mut world, [70, 2, 3], "base_blocks:dirt"); // brick (2, 0, 0)
    game.set_block(&mut world, [-40, 2, 3], "base_blocks:dirt"); // brick (-2, 0, 0)
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.watch(BrickCoordinate::ORIGIN, 1); // x from -1 to 1
    harness.server.step();
    client.received();

    // One brick to the right: x from 0 to 2. Brick (2, 0, 0) is gained, (0, 0, 0) is kept.
    client.watch(brick(1, 0, 0), 1);
    harness.server.step();
    let messages = client.received();
    let sent: Vec<_> = messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::BrickContents {
                grid: GridId::MAIN,
                brick,
                ..
            } => Some(*brick),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [brick(2, 0, 0)], "{messages:?}");

    // Shrinking to a part of what was watched: the client is told, and nothing is sent again.
    client.watch(brick(1, 0, 0), 0); // x = 1 only
    harness.server.step();
    let messages = client.received();
    let [
        ServerMessage::InterestChanged {
            level: LevelIndex::MAIN,
            region,
            free: _,
            assignments,
        },
        ServerMessage::TickCompleted { .. },
    ] = &messages[..]
    else {
        panic!("{messages:?}");
    };
    assert_eq!(*region, BrickBox::around(brick(1, 0, 0), 0));
    assert!(assignments.is_empty());
}

#[test]
fn setting_a_voxel_to_the_value_it_already_has_edits_nothing() {
    let (game, mut harness) = default_harness();
    let stone = block_of(&game, "base_blocks:stone"); // the terrain at this depth
    let mut client = harness.connect();
    let mut builder = harness.connect();
    harness.log_in(&mut [&mut client, &mut builder]);
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    client.received();

    builder.place([1, 2, 3], stone);
    harness.server.step();
    assert!(matches!(
        &client.received()[..],
        [ServerMessage::TickCompleted { .. }]
    ));
    assert_eq!(harness.server.world().main().overrides.brick_count(), 0);
}

#[test]
fn the_games_own_state_is_saved_with_the_world_and_survives_a_load() {
    use world_storage::Section;

    let game = Game::new(&ALL_PLUGINS);
    let state = Section {
        identifier: id("test_game:score"),
        version: 2,
        payload: vec![9, 9, 9],
    };
    let logic = ScriptedLogic::new().saving(state.clone());
    let harness = Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let world = harness.server.into_world();
    assert_eq!(world.opaque_sections(), std::slice::from_ref(&state));

    // The state rides in the saved file like any plugin section, even for a program without the game.
    let bytes = game.save(&world);
    let mut other = Game::new(&[Plugin::BaseBlocks]);
    let (loaded, report) = other.load(&bytes).unwrap();
    assert_eq!(report.opaque_sections, [id("test_game:score")]);
    assert_eq!(loaded.opaque_sections(), [state]);
}

#[test]
fn a_running_server_can_be_saved_with_its_games_state_and_keeps_running() {
    use world_storage::Section;

    let game = Game::new(&ALL_PLUGINS);
    let state = Section {
        identifier: id("test_game:score"),
        version: 1,
        payload: vec![4, 2],
    };
    let logic = ScriptedLogic::new().saving(state.clone());
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    let bytes = harness.server.save(&game.registries()).unwrap().world;

    let mut other = Game::new(&ALL_PLUGINS);
    let (loaded, _) = other.load(&bytes).unwrap();
    assert_eq!(loaded.opaque_sections(), [state]);
    // Saving twice does not duplicate the section, and the server goes on serving.
    let again = harness.server.save(&game.registries()).unwrap().world;
    assert_eq!(again, bytes);
    assert_eq!(harness.server.step().tick, Tick::new(3));
    assert_eq!(harness.server.connected_clients().count(), 1);
}

// ---------------------------------------------------------------------------------------------
// Levels and commands
// ---------------------------------------------------------------------------------------------

impl TestClient {
    fn watch_level(&mut self, level: LevelIndex, center: BrickCoordinate, radius: u32) {
        self.send(&ClientMessage::SetInterest {
            level,
            region: BrickBox::around(center, radius),
            free: Vec::new(),
        });
    }

    fn command(&mut self, text: &str) {
        self.send(&ClientMessage::Command {
            text: text.to_owned(),
        });
    }
}

/// A world of two levels: the main level (flat ground) with an edited brick at (1, 0, 0), and a
/// second one (cliffs) with edited bricks at (0, 0, 0) and (1, 1, 1).
fn two_level_world(game: &Game) -> (WorldData, LevelIndex) {
    let mut world = game.new_world();
    let grass = game.raw_block("base_blocks:grass");
    game.set(&mut world, [32, 1, 1], "core:block", grass);
    let second = world
        .add_level(
            id("test_content:second"),
            game.new_level("fancy_terrain:cliffs_v1"),
        )
        .unwrap();
    game.set_in_level(&mut world, second, [1, 1, 1], "core:block", grass);
    game.set_in_level(&mut world, second, [40, 40, 40], "core:block", grass);
    (world, second)
}

/// A game whose clients place blocks in a level, with `test_game:set_block_in`: the level number,
/// three signed voxel coordinates and a block number.
fn level_placing_logic() -> ScriptedLogic {
    ScriptedLogic::new().on_message(|_, kind, payload, world| {
        if *kind == id("test_game:set_block_in") {
            let channel = world
                .data()
                .main()
                .overrides
                .layout()
                .channel_index(&id("core:block"))
                .unwrap();
            let at = VoxelCoordinate::new(
                i128::from(payload[1] as i8),
                i128::from(payload[2] as i8),
                i128::from(payload[3] as i8),
            );
            world
                .grid(GridId::root(LevelIndex::new(u32::from(payload[0]))))
                .unwrap()
                .set(channel, at, u32::from(payload[4]))
                .unwrap();
        }
    })
}

fn place_in(client: &mut TestClient, level: LevelIndex, at: [i8; 3], block: u8) {
    client.send(&ClientMessage::GameMessage {
        kind: id("test_game:set_block_in"),
        payload: vec![
            level.get() as u8,
            at[0] as u8,
            at[1] as u8,
            at[2] as u8,
            block,
        ],
    });
}

/// The bricks of levels a client was sent contents of, as (level, brick).
fn contents_sent(messages: &[ServerMessage]) -> Vec<(LevelIndex, BrickCoordinate)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::BrickContents { grid, brick, .. } => Some((grid.root_level()?, *brick)),
            _ => None,
        })
        .collect()
}

fn edits_sent(messages: &[ServerMessage]) -> Vec<(LevelIndex, BrickCoordinate)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::VoxelEdits { grid, brick, .. } => Some((grid.root_level()?, *brick)),
            _ => None,
        })
        .collect()
}

fn has_command_reply(messages: &[ServerMessage]) -> bool {
    messages
        .iter()
        .any(|message| matches!(message, ServerMessage::CommandReply { .. }))
}

#[test]
fn the_welcome_describes_every_level_by_name() {
    let game = Game::new(&ALL_PLUGINS);
    let (world, _) = two_level_world(&game);
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    let Some(ServerMessage::Welcome(welcome)) = client.received().into_iter().next() else {
        panic!("a welcome comes first");
    };
    let mut receiver = Game::new(&ALL_PLUGINS);
    let (described, _) = ParsedWorld::parse(&welcome.world_description)
        .unwrap()
        .load(receiver.load_context())
        .unwrap();
    assert_eq!(described.level_count(), 2);
    let second = LevelIndex::new(1);
    assert_eq!(described.level_id(second), Some(&id("test_content:second")));
    // Shape only: no contents, and the second level's generator setup is told.
    let level = described.level(second).unwrap();
    assert_eq!(level.overrides.brick_count(), 0);
    assert_eq!(
        level.preferred_default_generator(),
        &id("fancy_terrain:cliffs_v1")
    );
}

#[test]
fn clients_watching_different_levels_are_sent_only_that_levels_bricks_generators_and_edits() {
    let game = Game::new(&ALL_PLUGINS);
    let (world, second) = two_level_world(&game);
    let mut harness = Harness::with_logic(
        &game,
        world,
        ServerConfig::new(game_id()),
        level_placing_logic(),
    );
    let (mut main_watcher, mut second_watcher) = (harness.connect(), harness.connect());
    main_watcher.hello();
    second_watcher.hello();
    harness.server.step();
    main_watcher.prove();
    second_watcher.prove();
    harness.server.step();
    main_watcher.received();
    second_watcher.received();
    main_watcher.watch_level(LevelIndex::MAIN, brick(0, 0, 0), 1);
    second_watcher.watch_level(second, brick(0, 0, 0), 1);
    harness.server.step();

    let (for_main, for_second) = (main_watcher.received(), second_watcher.received());
    let generator_of = |messages: &[ServerMessage]| {
        messages.iter().find_map(|message| match message {
            ServerMessage::InterestChanged {
                level, assignments, ..
            } => Some((*level, assignments[0].generator)),
            _ => None,
        })
    };
    // The flat generator is entry 0 of the shared table and the cliffs entry 1.
    assert_eq!(generator_of(&for_main), Some((LevelIndex::MAIN, Some(0))));
    assert_eq!(generator_of(&for_second), Some((second, Some(1))));
    assert_eq!(
        contents_sent(&for_main),
        [(LevelIndex::MAIN, brick(1, 0, 0))]
    );
    assert_eq!(
        contents_sent(&for_second),
        [(second, brick(0, 0, 0)), (second, brick(1, 1, 1))]
    );

    // A change in each level reaches only those watching it, as the kind of message the brick's
    // history calls for: the main level's brick (0, 0, 0) is edited for the first time, the second
    // level's already was.
    let dirt = block_of(&game, "base_blocks:dirt");
    place_in(&mut main_watcher, LevelIndex::MAIN, [5, 5, 5], dirt);
    place_in(&mut main_watcher, second, [6, 6, 6], dirt);
    harness.server.step();
    let (for_main, for_second) = (main_watcher.received(), second_watcher.received());
    assert_eq!(
        contents_sent(&for_main),
        [(LevelIndex::MAIN, brick(0, 0, 0))]
    );
    assert_eq!(edits_sent(&for_main), []);
    assert_eq!(contents_sent(&for_second), []);
    assert_eq!(edits_sent(&for_second), [(second, brick(0, 0, 0))]);
}

#[test]
fn moving_to_another_level_sends_the_whole_region_again_and_back_again() {
    let game = Game::new(&ALL_PLUGINS);
    let (world, second) = two_level_world(&game);
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.watch_level(LevelIndex::MAIN, brick(0, 0, 0), 1);
    harness.server.step();
    assert_eq!(
        contents_sent(&client.received()),
        [(LevelIndex::MAIN, brick(1, 0, 0))]
    );

    // The same region of another level is all new, not a change to what was held.
    client.watch_level(second, brick(0, 0, 0), 1);
    harness.server.step();
    let messages = client.received();
    assert!(matches!(
        messages
            .iter()
            .find(|message| matches!(message, ServerMessage::InterestChanged { .. })),
        Some(ServerMessage::InterestChanged { level, .. }) if *level == second
    ));
    assert_eq!(
        contents_sent(&messages),
        [(second, brick(0, 0, 0)), (second, brick(1, 1, 1))]
    );

    client.watch_level(LevelIndex::MAIN, brick(0, 0, 0), 1);
    harness.server.step();
    assert_eq!(
        contents_sent(&client.received()),
        [(LevelIndex::MAIN, brick(1, 0, 0))]
    );

    // Moving within a level still sends only the newly watched part: nothing here, since the
    // newly watched bricks hold no edits.
    client.watch_level(LevelIndex::MAIN, brick(-1, 0, 0), 1);
    harness.server.step();
    assert_eq!(contents_sent(&client.received()), []);
}

#[test]
fn watching_a_level_the_world_does_not_have_is_refused_with_a_reason() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.received();
    client.watch_level(LevelIndex::new(5), brick(0, 0, 0), 1);
    let report = harness.server.step();
    assert_eq!(
        report.left,
        [(
            ClientId::new(1),
            LeaveReason::Refused("the world has no level 5".to_owned())
        )]
    );
    let messages = client.received();
    assert!(matches!(
        &messages[..],
        [ServerMessage::Disconnected { reason }] if reason == "the world has no level 5"
    ));
}

#[test]
fn a_game_message_for_those_watching_a_brick_reaches_only_those_watching_that_level() {
    let game = Game::new(&ALL_PLUGINS);
    let (world, second) = two_level_world(&game);
    let logic = ScriptedLogic::new().on_message(move |_, kind, _, world| {
        if *kind == id("test_game:ping") {
            world.send(
                Audience::Watching(second, BrickCoordinate::ORIGIN),
                id("test_game:pong"),
                vec![],
            );
        }
    });
    let mut harness = Harness::with_logic(&game, world, ServerConfig::new(game_id()), logic);
    let (mut main_watcher, mut second_watcher) = (harness.connect(), harness.connect());
    harness.log_in(&mut [&mut main_watcher, &mut second_watcher]);
    harness.server.step();
    main_watcher.watch_level(LevelIndex::MAIN, brick(0, 0, 0), 1);
    second_watcher.watch_level(second, brick(0, 0, 0), 1);
    harness.server.step();
    main_watcher.received();
    second_watcher.received();
    main_watcher.send(&ClientMessage::GameMessage {
        kind: id("test_game:ping"),
        payload: vec![],
    });
    harness.server.step();
    let pongs = |messages: Vec<ServerMessage>| {
        messages
            .iter()
            .filter(|message| {
                matches!(message, ServerMessage::GameMessage { kind, .. } if *kind == id("test_game:pong"))
            })
            .count()
    };
    assert_eq!(pongs(main_watcher.received()), 0);
    assert_eq!(pongs(second_watcher.received()), 1);
}

#[test]
fn a_command_reaches_the_game_in_order_and_its_reply_goes_to_the_sender_after_the_game_messages() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_command(|client, text, world| {
        world.send(Audience::Everyone, id("test_game:heard"), vec![]);
        world.reply(client, &format!("you said {text}"));
    });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let (mut speaker, mut listener) = (harness.connect(), harness.connect());
    speaker.hello();
    listener.hello();
    harness.server.step();
    speaker.prove();
    listener.prove();
    harness.server.step();
    speaker.received();
    listener.received();
    speaker.command("/echo hi");
    speaker.command("/echo again");
    harness.server.step();

    let heard = speaker.received();
    let kinds: Vec<&str> = heard
        .iter()
        .map(|message| match message {
            ServerMessage::GameMessage { .. } => "game message",
            ServerMessage::CommandReply { .. } => "reply",
            ServerMessage::TickCompleted { .. } => "tick",
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        ["game message", "game message", "reply", "reply", "tick"]
    );
    let replies: Vec<&str> = heard
        .iter()
        .filter_map(|message| match message {
            ServerMessage::CommandReply { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(replies, ["you said /echo hi", "you said /echo again"]);
    // The other client heard the game's broadcast but not the reply meant for the speaker.
    assert!(!has_command_reply(&listener.received()));
    let commands: Vec<LogicEvent> = harness
        .logic_events()
        .into_iter()
        .filter(|event| matches!(event, LogicEvent::Command { .. }))
        .collect();
    assert_eq!(
        commands,
        [
            LogicEvent::Command {
                client: ClientId::new(1),
                text: "/echo hi".to_owned()
            },
            LogicEvent::Command {
                client: ClientId::new(1),
                text: "/echo again".to_owned()
            }
        ]
    );
    // Replies are not repeated on later ticks.
    harness.server.step();
    assert!(!has_command_reply(&speaker.received()));
}

#[test]
fn a_game_with_no_commands_says_so_and_bad_commands_are_protocol_violations() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.received();
    client.command("/anything");
    harness.server.step();
    assert!(matches!(
        client
            .received()
            .iter()
            .find(|message| matches!(message, ServerMessage::CommandReply { .. })),
        Some(ServerMessage::CommandReply { text }) if text == "this game has no commands"
    ));

    // Before hello, a command is the wrong first message.
    let mut early = harness.connect();
    early.command("/level list");
    let report = harness.server.step();
    assert!(
        report.left.iter().any(
            |(_, reason)| matches!(reason, LeaveReason::Refused(text) if text.contains("hello"))
        )
    );

    // A command longer than allowed does not decode.
    let mut rude = harness.connect();
    rude.hello();
    harness.server.step();
    rude.prove();
    harness.server.step();
    rude.received();
    rude.command(&"a".repeat(protocol::MAXIMUM_COMMAND_LENGTH + 1));
    let report = harness.server.step();
    assert!(report.left.iter().any(
        |(_, reason)| matches!(reason, LeaveReason::Refused(text) if text.contains("malformed"))
    ));
}

#[test]
fn switching_levels_in_the_tick_of_an_edit_sends_each_brick_once_in_its_final_state() {
    let game = Game::new(&ALL_PLUGINS);
    let (world, second) = two_level_world(&game);
    let mut harness = Harness::with_logic(
        &game,
        world,
        ServerConfig::new(game_id()),
        level_placing_logic(),
    );
    let (mut switcher, mut editor) = (harness.connect(), harness.connect());
    switcher.hello();
    editor.hello();
    harness.server.step();
    switcher.prove();
    editor.prove();
    harness.server.step();
    switcher.watch_level(LevelIndex::MAIN, brick(0, 0, 0), 1);
    harness.server.step();
    switcher.received();

    // In one tick the switcher moves to the second level and the second level's brick (0, 0, 0),
    // which was already edited, is edited again inside the region both levels share.
    switcher.watch_level(second, brick(0, 0, 0), 1);
    let dirt = block_of(&game, "base_blocks:dirt");
    place_in(&mut editor, second, [6, 6, 6], dirt);
    harness.server.step();
    let messages = switcher.received();
    assert_eq!(
        contents_sent(&messages),
        [(second, brick(0, 0, 0)), (second, brick(1, 1, 1))]
    );
    assert_eq!(
        edits_sent(&messages),
        [],
        "the bricks already carry the edit; sending it again would apply it twice"
    );
}

#[test]
fn a_grid_reads_and_writes_the_voxels_of_its_level_as_the_world_does_and_unknown_grids_are_errors()
{
    let outcome = Arc::new(Mutex::new(None));
    let recorded = Arc::clone(&outcome);
    let logic = ScriptedLogic::new().on_tick(move |_, world| {
        let channel = world
            .data()
            .main()
            .overrides
            .layout()
            .channel_index(&id("core:block"))
            .unwrap();
        let at = VoxelCoordinate::new(3, 40 * 32, 3);
        let mut grid = world.grid(GridId::MAIN).unwrap();
        let identity = grid.id();
        let before = grid.get(channel, at);
        let changed = grid.set(channel, at, 7);
        let unchanged = grid.set(channel, at, 7);
        let through_the_grid = grid.get(channel, at);
        // The same voxel, asked of the world by level.
        let through_the_world = world
            .grid(GridId::root(LevelIndex::MAIN))
            .unwrap()
            .get(channel, at);
        let no_such_level = world.grid(GridId::root(LevelIndex::new(9))).err();
        let not_a_root = world.grid(GridId::new(GridId::FIRST_ALLOCATED)).err();
        *recorded.lock().unwrap() = Some((
            identity,
            before,
            changed,
            unchanged,
            through_the_grid,
            through_the_world,
            no_such_level,
            not_a_root,
        ));
    });
    let game = Game::new(&[Plugin::BaseBlocks]);
    let world = sample_world(&game);
    let mut harness = Harness::with_logic(&game, world, ServerConfig::new(game_id()), logic);
    harness.server.step();
    let found = outcome.lock().unwrap().take().unwrap();
    assert_eq!(found.0, GridId::MAIN);
    assert_eq!(found.1, Ok(0));
    assert_eq!(found.2, Ok(true));
    assert_eq!(found.3, Ok(false), "setting what is there changes nothing");
    assert_eq!(found.4, Ok(7));
    assert_eq!(found.5, Ok(7));
    assert_eq!(
        found.6,
        Some(server::AccessError::NoSuchLevel(LevelIndex::new(9)))
    );
    assert_eq!(
        found.7,
        Some(server::AccessError::NoSuchGrid(GridId::new(
            GridId::FIRST_ALLOCATED
        )))
    );
}

// ---------------------------------------------------------------- entities

/// A component clients are told of.
#[derive(Debug, PartialEq)]
struct Health(u32);

impl Message for Health {
    fn kind() -> NamespacedId {
        id("test:health")
    }
    fn encode(&self) -> Vec<u8> {
        self.0.to_le_bytes().to_vec()
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let value = reader.read_u32()?;
        reader.finish()?;
        Ok(Self(value))
    }
    fn samples() -> Vec<Self> {
        vec![Self(0)]
    }
}

/// A component only the server knows of.
#[derive(Debug, PartialEq)]
struct Mood(u8);

impl Message for Mood {
    fn kind() -> NamespacedId {
        id("test:mood")
    }
    fn encode(&self) -> Vec<u8> {
        vec![self.0]
    }
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        match payload {
            [value] => Ok(Self(*value)),
            _ => Err(DecodeError::Invalid("a mood is one byte")),
        }
    }
    fn samples() -> Vec<Self> {
        vec![Self(0)]
    }
}

fn cow_catalog() -> EntityCatalog {
    let mut catalog = EntityCatalog::default();
    catalog
        .kinds
        .register(
            EntityKindSpec::new("test:cow")
                .component(Health(10), true)
                .component(Mood(0), false)
                .component(Hidden(false), false),
        )
        .unwrap();
    catalog
}

fn pose_in(brick_x: i128, offset_x: f64) -> EntityPose {
    EntityPose::new(
        GridId::MAIN,
        WorldPosition::new(BrickCoordinate::new(brick_x, 0, 0), [offset_x, 5.0, 5.0]),
        Orientation::IDENTITY,
    )
}

/// A server with the cow kind whose game does `act` at each tick.
fn herd_harness(
    act: impl FnMut(Tick, &mut server::ServerWorld) + Send + 'static,
) -> (Game, Harness) {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new()
        .with_entity_catalog(cow_catalog())
        .on_tick(act);
    let harness = Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    (game, harness)
}

fn entity_messages(messages: &[ServerMessage]) -> Vec<&ServerMessage> {
    messages
        .iter()
        .filter(|message| {
            matches!(
                message,
                ServerMessage::EntitiesSpawned(_)
                    | ServerMessage::EntitiesChanged(_)
                    | ServerMessage::EntitiesDespawned(_)
            )
        })
        .collect()
}

fn health_bytes(value: u32) -> (NamespacedId, Vec<u8>) {
    (id("test:health"), Health(value).encode())
}

#[test]
fn a_client_is_told_of_the_entities_in_the_region_it_watches_and_only_what_its_kind_replicates() {
    let (_game, mut harness) = herd_harness(|tick, world| {
        if tick.get() == 1 {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
            // Far from anyone's region.
            world
                .spawn_entity(&id("test:cow"), pose_in(40, 3.0), ComponentBag::new())
                .unwrap();
        }
    });
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.received();
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    let messages = client.received();
    let told = entity_messages(&messages);
    assert_eq!(told.len(), 1, "{told:?}");
    let ServerMessage::EntitiesSpawned(spawned) = told[0] else {
        panic!("{told:?}");
    };
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].id, EntityId::new(1));
    assert_eq!(spawned[0].kind, id("test:cow"));
    assert_eq!(spawned[0].pose, pose_in(0, 3.0));
    // The health is told, the mood is not.
    assert_eq!(spawned[0].components, [health_bytes(10)]);
    // Quiet ticks say nothing more of it.
    harness.server.step();
    harness.server.step();
    assert!(entity_messages(&client.received()).is_empty());
}

#[test]
fn what_changed_is_what_is_sent_and_a_change_to_what_is_not_replicated_is_not() {
    let (_game, mut harness) = herd_harness(|tick, world| match tick.get() {
        1 => {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
        }
        4 => world
            .set_entity_pose(EntityId::new(1), pose_in(0, 4.0))
            .unwrap(),
        5 => world
            .set_entity_component(EntityId::new(1), &Health(7))
            .unwrap(),
        6 => world
            .set_entity_component(EntityId::new(1), &Mood(3))
            .unwrap(),
        7 => world
            .set_entity_component(EntityId::new(1), &Health(7))
            .unwrap(),
        _ => {}
    });
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    client.received();
    let mut per_tick = Vec::new();
    for _ in 4..=7 {
        harness.server.step();
        per_tick.push(client.received());
    }
    let changes = |index: usize| -> Vec<EntityChange> {
        entity_messages(&per_tick[index])
            .into_iter()
            .flat_map(|message| match message {
                ServerMessage::EntitiesChanged(changes) => changes.clone(),
                other => panic!("{other:?}"),
            })
            .collect()
    };
    // Tick 3: only the pose.
    assert_eq!(
        changes(0),
        [EntityChange {
            id: EntityId::new(1),
            pose: Some(pose_in(0, 4.0)),
            components: Vec::new()
        }]
    );
    // Tick 4: only the health.
    assert_eq!(
        changes(1),
        [EntityChange {
            id: EntityId::new(1),
            pose: None,
            components: vec![health_bytes(7)]
        }]
    );
    // Tick 5: a mood nobody is told of; tick 6: the health set to what it already is. Nothing is sent.
    assert!(entity_messages(&per_tick[2]).is_empty());
    assert!(entity_messages(&per_tick[3]).is_empty());
}

#[test]
fn an_entity_that_leaves_the_region_is_despawned_and_one_that_comes_in_is_spawned() {
    let (_game, mut harness) = herd_harness(|tick, world| match tick.get() {
        1 => {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
        }
        4 => world
            .set_entity_pose(EntityId::new(1), pose_in(40, 3.0))
            .unwrap(),
        6 => world
            .set_entity_pose(EntityId::new(1), pose_in(1, 3.0))
            .unwrap(),
        8 => {
            world.despawn_entity(EntityId::new(1));
        }
        _ => {}
    });
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    client.received();
    let mut kinds = Vec::new();
    for _ in 4..=8 {
        harness.server.step();
        for message in client.received() {
            kinds.push(match message {
                ServerMessage::EntitiesSpawned(entities) => {
                    format!(
                        "spawned {:?}",
                        entities.iter().map(|e| e.id.get()).collect::<Vec<_>>()
                    )
                }
                ServerMessage::EntitiesChanged(_) => "changed".to_owned(),
                ServerMessage::EntitiesDespawned(ids) => {
                    format!(
                        "despawned {:?}",
                        ids.iter().map(|i| i.get()).collect::<Vec<_>>()
                    )
                }
                _ => continue,
            });
        }
    }
    assert_eq!(
        kinds,
        [
            "despawned [1]", // tick 4: it walked away
            "spawned [1]",   // tick 6: and came back
            "despawned [1]", // tick 8: and was removed
        ]
    );
}

#[test]
fn every_client_is_told_what_it_watches_and_a_late_one_is_told_everything() {
    let (_game, mut harness) = herd_harness(|tick, world| {
        if tick.get() == 1 {
            for brick_x in [0, 0, 6] {
                world
                    .spawn_entity(&id("test:cow"), pose_in(brick_x, 3.0), ComponentBag::new())
                    .unwrap();
            }
        }
    });
    let mut near = harness.connect();
    let mut far = harness.connect();
    near.hello();
    far.hello();
    harness.server.step();
    near.prove();
    far.prove();
    harness.server.step();
    near.watch(BrickCoordinate::ORIGIN, 1);
    far.watch(BrickCoordinate::new(6, 0, 0), 1);
    harness.server.step();
    let ids = |messages: Vec<ServerMessage>| -> Vec<u64> {
        messages
            .iter()
            .filter_map(|message| match message {
                ServerMessage::EntitiesSpawned(entities) => {
                    Some(entities.iter().map(|e| e.id.get()).collect::<Vec<_>>())
                }
                _ => None,
            })
            .flatten()
            .collect()
    };
    assert_eq!(ids(near.received()), [1, 2]);
    assert_eq!(ids(far.received()), [3]);
    // Someone who joins later, watching both, is told of all three, in one message.
    let mut late = harness.connect();
    late.hello();
    harness.server.step();
    late.prove();
    harness.server.step();
    late.send(&ClientMessage::SetInterest {
        level: LevelIndex::MAIN,
        region: BrickBox::new(
            BrickCoordinate::new(-1, -1, -1),
            BrickCoordinate::new(7, 1, 1),
        )
        .unwrap(),
        free: Vec::new(),
    });
    harness.server.step();
    assert_eq!(ids(late.received()), [1, 2, 3]);
}

#[test]
fn two_clients_watching_the_same_region_are_sent_the_same_bytes() {
    let (_game, mut harness) = herd_harness(|tick, world| {
        if tick.get() == 1 {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
        }
    });
    let mut first = harness.connect();
    let mut second = harness.connect();
    first.hello();
    second.hello();
    harness.server.step();
    first.prove();
    second.prove();
    harness.server.step();
    first.watch(BrickCoordinate::ORIGIN, 1);
    second.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    let entity_frames = |client: &mut TestClient| -> Vec<Vec<u8>> {
        client
            .raw_frames()
            .into_iter()
            .filter(|frame| matches!(frame.first(), Some(9..=11)))
            .collect()
    };
    let (a, b) = (entity_frames(&mut first), entity_frames(&mut second));
    assert_eq!(a.len(), 1);
    assert_eq!(a, b);
}

#[test]
fn entities_follow_the_voxel_edits_and_come_before_the_messages_of_the_game() {
    let (_game, mut harness) = herd_harness(|tick, world| {
        if tick.get() == 4 {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
            let channel = world
                .data()
                .main()
                .overrides
                .layout()
                .channel_index(&id("core:block"))
                .unwrap();
            world
                .grid(GridId::root(LevelIndex::MAIN))
                .unwrap()
                .set(channel, VoxelCoordinate::new(1, 1, 1), 1)
                .unwrap();
            world.send(Audience::Everyone, id("test_game:news"), vec![1]);
        }
    });
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    client.received();
    harness.server.step();
    let order: Vec<&str> = client
        .received()
        .iter()
        .map(|message| match message {
            ServerMessage::BrickContents { .. } | ServerMessage::VoxelEdits { .. } => "voxels",
            ServerMessage::EntitiesSpawned(_) => "entities",
            ServerMessage::GameMessage { .. } => "game",
            ServerMessage::TickCompleted { .. } => "end",
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(order, ["voxels", "entities", "game", "end"]);
}

#[test]
fn an_entity_of_a_kind_the_game_does_not_have_is_kept_and_not_shown() {
    // The world holds a cow, but the game that serves it knows no cows.
    let game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    {
        let mut catalog = EntityCatalog::default();
        catalog
            .kinds
            .register(EntityKindSpec::new("test:cow"))
            .unwrap();
        world
            .entities_mut()
            .spawn(
                &catalog.kinds,
                &id("test:cow"),
                pose_in(0, 3.0),
                ComponentBag::new(),
            )
            .unwrap();
    }
    let mut harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    assert!(entity_messages(&client.received()).is_empty());
    assert_eq!(harness.server.world().entities().len(), 1);
}

/// How much replicating entities costs: run with `--ignored --nocapture`.
#[test]
#[ignore = "a benchmark: run with --ignored --nocapture"]
fn replication_benchmark() {
    const ENTITIES: u64 = 1000;
    const CLIENTS: usize = 4;
    println!(
        "\n| entities moving each tick | server ms per tick | bytes per tick per client | frames per tick per client |"
    );
    println!("|---|---|---|---|");
    for moving_every in [0u64, 10, 1] {
        let (_game, mut harness) = herd_harness(move |tick, world| {
            if tick.get() == 1 {
                for index in 0..ENTITIES {
                    let brick_x = (index % 8) as i128 - 4;
                    world
                        .spawn_entity(
                            &id("test:cow"),
                            pose_in(brick_x, (index % 30) as f64),
                            ComponentBag::new(),
                        )
                        .unwrap();
                }
            } else if moving_every > 0 {
                for index in 0..ENTITIES {
                    if (index + tick.get()) % moving_every == 0 {
                        let brick_x = (index % 8) as i128 - 4;
                        let offset = ((index + tick.get()) % 30) as f64;
                        world
                            .set_entity_pose(EntityId::new(index + 1), pose_in(brick_x, offset))
                            .unwrap();
                    }
                }
            }
        });
        let mut clients: Vec<TestClient> = (0..CLIENTS).map(|_| harness.connect()).collect();
        harness.log_in(&mut clients.iter_mut().collect::<Vec<_>>());
        harness.server.step();
        for client in &mut clients {
            client.watch(BrickCoordinate::ORIGIN, 4);
        }
        harness.server.step();
        harness.server.step();
        for client in &mut clients {
            client.raw_frames();
        }
        let ticks = 100u32;
        let start = std::time::Instant::now();
        let mut bytes = 0usize;
        let mut frames = 0usize;
        for _ in 0..ticks {
            harness.server.step();
            for client in &mut clients {
                let received = client.raw_frames();
                frames += received.len();
                bytes += received.iter().map(Vec::len).sum::<usize>();
            }
        }
        let per_tick = start.elapsed().as_secs_f64() * 1000.0 / f64::from(ticks);
        println!(
            "| {} | {per_tick:.2} | {} | {} |",
            100u64
                .checked_div(moving_every)
                .map_or_else(|| "none".to_owned(), |percent| format!("{percent}%")),
            bytes / (ticks as usize * CLIENTS),
            frames / (ticks as usize * CLIENTS)
        );
    }
}

#[test]
fn entities_made_in_play_are_in_the_saved_world_and_a_server_started_from_it_tells_clients_of_them()
{
    let (game, mut harness) = herd_harness(|tick, world| {
        if tick.get() == 1 {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
            let second = world
                .spawn_entity(&id("test:cow"), pose_in(1, 4.0), ComponentBag::new())
                .unwrap();
            world.despawn_entity(second);
        }
    });
    harness.server.step();
    let saved = harness.server.save(&game.registries()).unwrap().world;

    // A new server, started from the file, with the same kinds, knows the entity and the counter.
    let mut reloaded = Game::new(&ALL_PLUGINS);
    let (world, _) = reloaded.load(&saved).unwrap();
    assert_eq!(world.entities().len(), 1);
    assert_eq!(world.entities().next_id(), 3);
    let logic = ScriptedLogic::new().with_entity_catalog(cow_catalog());
    let mut harness = Harness::with_logic(&reloaded, world, ServerConfig::new(game_id()), logic);
    let mut client = harness.connect();
    client.hello();
    harness.server.step();
    client.prove();
    harness.server.step();
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    let told = client.received();
    let told = entity_messages(&told);
    assert_eq!(told.len(), 1);
    let ServerMessage::EntitiesSpawned(spawned) = told[0] else {
        panic!("{told:?}");
    };
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].id, EntityId::new(1));
    assert_eq!(spawned[0].pose, pose_in(0, 3.0));
    assert_eq!(spawned[0].components, [health_bytes(10)]);
}

// ---------------------------------------------------------------- who is playing

#[test]
fn an_identity_plays_once_at_a_time_and_can_play_again_after_leaving() {
    let (_, mut harness) = default_harness();
    let me = || Identity::from_secret([42; 32]);
    let mut first = harness.connect_as(me());
    harness.log_in(&mut [&mut first]);
    assert_eq!(
        harness.server.player_key(ClientId::new(1)),
        Some(me().player_key())
    );

    // The same key again, while the first is playing: refused as soon as it says hello.
    let mut copy = harness.connect_as(me());
    copy.hello();
    let report = harness.server.step();
    let [(refused, LeaveReason::Refused(reason))] = &report.left[..] else {
        panic!("{report:?}");
    };
    assert_eq!(*refused, ClientId::new(2));
    assert!(reason.contains("already playing"), "{reason}");
    assert_eq!(harness.server.connected_clients().count(), 1);

    // Someone else is welcome, and so is the same key once its player has gone.
    let mut other = harness.connect_as(Identity::from_secret([43; 32]));
    harness.log_in(&mut [&mut other]);
    first.send(&ClientMessage::Goodbye);
    harness.server.step();
    let mut again = harness.connect_as(me());
    harness.log_in(&mut [&mut again]);
    assert_eq!(
        harness.server.player_key(ClientId::new(4)),
        Some(me().player_key())
    );
    assert_eq!(harness.server.player_key(ClientId::new(1)), None);
}

#[test]
fn two_clients_that_say_they_are_one_identity_at_once_cannot_both_be_challenged() {
    let (_, mut harness) = default_harness();
    let mut first = harness.connect_as(Identity::from_secret([5; 32]));
    let mut second = harness.connect_as(Identity::from_secret([5; 32]));
    first.hello();
    harness.server.step();
    second.hello();
    let report = harness.server.step();
    let [(refused, LeaveReason::Refused(reason))] = &report.left[..] else {
        panic!("{report:?}");
    };
    assert_eq!(*refused, ClientId::new(2));
    assert!(reason.contains("already playing"), "{reason}");
    // The first is still waiting to prove itself, and can.
    first.prove();
    let report = harness.server.step();
    assert_eq!(report.joined, [ClientId::new(1)]);
}

/// How a test client answers the server's challenge: from who it is and the challenge it was sent.
type Proof = fn(&Identity, &[u8; 32]) -> ClientMessage;

/// A client that says it is one identity, is challenged, and answers with `prove`; what the server did in the
/// tick after.
fn login_answered_with(prove: Proof) -> (StepReport, TestClient) {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect_as(Identity::from_secret([9; 32]));
    client.hello();
    harness.server.step();
    let frame = client.connection.receive().unwrap().unwrap();
    let Ok(ServerMessage::Challenge { nonce }) = ServerMessage::decode(&frame) else {
        panic!("the server challenges a client that has said hello");
    };
    client.send(&prove(&client.identity, &nonce));
    (harness.server.step(), client)
}

#[test]
fn a_proof_by_another_identity_or_for_another_game_or_of_another_challenge_is_not_good() {
    let wrong: [(&str, Proof); 3] = [
        ("another identity", |_, nonce| ClientMessage::Prove {
            signature: Identity::from_secret([10; 32]).prove(&game_id(), nonce),
        }),
        ("another game", |identity, nonce| ClientMessage::Prove {
            signature: identity.prove(&id("other_game:game"), nonce),
        }),
        ("another challenge", |identity, _| ClientMessage::Prove {
            signature: identity.prove(&game_id(), &[0; 32]),
        }),
    ];
    for (name, prove) in wrong {
        let (report, mut client) = login_answered_with(prove);
        let [(_, LeaveReason::Refused(reason))] = &report.left[..] else {
            panic!("{name}: {report:?}");
        };
        assert!(reason.contains("not good"), "{name}: {reason}");
        assert!(report.joined.is_empty(), "{name}");
        let told = client.received();
        assert!(
            told.iter()
                .any(|m| matches!(m, ServerMessage::Disconnected { .. })),
            "{name}: {told:?}"
        );
    }
    // And the right proof is the one thing that is good.
    let (report, _) = login_answered_with(|identity, nonce| ClientMessage::Prove {
        signature: identity.prove(&game_id(), nonce),
    });
    assert_eq!(report.joined, [ClientId::new(1)]);
}

#[test]
fn a_client_that_says_hello_and_never_proves_is_dropped_in_time() {
    let game = Game::new(&ALL_PLUGINS);
    let mut config = ServerConfig::new(game_id());
    config.handshake_timeout_ticks = 5;
    let mut harness = Harness::new(&game, game.new_world(), config);
    let mut client = harness.connect();
    client.hello();
    let mut refused = None;
    for _ in 0..10 {
        let report = harness.server.step();
        if let [(_, LeaveReason::Refused(reason))] = &report.left[..] {
            refused = Some(reason.clone());
            break;
        }
    }
    let reason = refused.expect("the client was dropped");
    assert!(reason.contains("no proof of identity"), "{reason}");
    assert_eq!(harness.server.connected_clients().count(), 0);
}

#[test]
fn a_hidden_entity_is_told_to_nobody_and_showing_it_again_tells_those_who_can_see_it() {
    let (_game, mut harness) = herd_harness(|tick, world| match tick.get() {
        1 => {
            world
                .spawn_entity(&id("test:cow"), pose_in(0, 3.0), ComponentBag::new())
                .unwrap();
        }
        // Hidden at once, shown at tick 6, hidden again at tick 8.
        2 => world
            .set_entity_component(EntityId::new(1), &Hidden(true))
            .unwrap(),
        6 => world
            .set_entity_component(EntityId::new(1), &Hidden(false))
            .unwrap(),
        8 => world
            .set_entity_component(EntityId::new(1), &Hidden(true))
            .unwrap(),
        _ => {}
    });
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    client.watch(BrickCoordinate::ORIGIN, 1);
    // Tick 3 is the first the client sees the region in; the cow has been hidden since tick 2.
    harness.server.step();
    assert!(entity_messages(&client.received()).is_empty());
    for _ in 4..6 {
        harness.server.step();
        assert!(entity_messages(&client.received()).is_empty());
    }
    harness.server.step(); // tick 6: shown
    let told = client.received();
    let [ServerMessage::EntitiesSpawned(spawned)] = entity_messages(&told)[..] else {
        panic!("{told:?}");
    };
    assert_eq!(spawned[0].id, EntityId::new(1));
    harness.server.step(); // tick 7: nothing
    assert!(entity_messages(&client.received()).is_empty());
    harness.server.step(); // tick 8: hidden again
    let told = client.received();
    assert!(
        matches!(
            entity_messages(&told)[..],
            [ServerMessage::EntitiesDespawned(ids)] if ids == &[EntityId::new(1)]
        ),
        "{told:?}"
    );
}

// ---- ships ----

fn ship_pose(brick_x: i128) -> GridPose {
    GridPose::new(
        WorldPosition::new(BrickCoordinate::new(brick_x, 0, 0), [0.0; 3]),
        Orientation::IDENTITY,
    )
}

/// Sets voxels of a ship (block values), in the ship's own coordinates.
fn build(world: &mut server::ServerWorld, ship: GridId, voxels: &[([i128; 3], u32)]) {
    let block = world
        .data()
        .main()
        .overrides
        .layout()
        .channel_index(&id("core:block"))
        .unwrap();
    let mut view = world.grid(ship).unwrap();
    for (at, value) in voxels {
        view.set(block, VoxelCoordinate::new(at[0], at[1], at[2]), *value)
            .unwrap();
    }
}

/// The messages about ships and their bricks, in the order they were sent.
fn ship_messages(messages: &[ServerMessage]) -> Vec<&ServerMessage> {
    messages
        .iter()
        .filter(|message| match message {
            ServerMessage::GridsSpawned(_)
            | ServerMessage::GridsChanged(_)
            | ServerMessage::GridsDespawned(_) => true,
            ServerMessage::BrickContents { grid, .. } | ServerMessage::VoxelEdits { grid, .. } => {
                grid.root_level().is_none()
            }
            _ => false,
        })
        .collect()
}

/// A server whose game does `act` at each tick, and a client that has logged in and watches the bricks around the origin.
fn ship_harness(
    config: ServerConfig,
    act: impl FnMut(Tick, &mut server::ServerWorld) + Send + 'static,
) -> (Harness, TestClient) {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_tick(act);
    let mut harness = Harness::with_logic(&game, game.new_world(), config, logic);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    (harness, client)
}

fn a_ship_id(number: u64) -> GridId {
    GridId::new(GridId::FIRST_ALLOCATED + number)
}

#[test]
fn a_client_is_sent_the_ships_in_the_region_it_watches_with_every_brick_of_each_and_not_the_others()
{
    let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), |tick, world| {
        if tick.get() == 3 {
            let near = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            // Two bricks, and the one at the far end of the second.
            build(
                world,
                near,
                &[([1, 1, 1], 4), ([40, 1, 1], 5), ([2, 33, 2], 6)],
            );
            let far = world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
            build(world, far, &[([1, 1, 1], 4)]);
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    // The ships were made in the tick after the client asked, so the client has them with its next messages at the latest.
    let messages = client.received();
    let told = ship_messages(&messages);
    let near = a_ship_id(0);
    let [
        ServerMessage::GridsSpawned(spawned),
        ServerMessage::BrickContents {
            grid: first,
            brick: first_brick,
            ..
        },
        ServerMessage::BrickContents {
            grid: second,
            brick: second_brick,
            ..
        },
        ServerMessage::BrickContents {
            grid: third,
            brick: third_brick,
            ..
        },
    ] = &told[..]
    else {
        panic!("{told:?}");
    };
    assert_eq!(spawned.len(), 1);
    assert_eq!(
        (spawned[0].id, spawned[0].level, spawned[0].pose),
        (near, LevelIndex::MAIN, ship_pose(0))
    );
    // Every brick, in order.
    assert_eq!(
        [
            (first, first_brick),
            (second, second_brick),
            (third, third_brick)
        ]
        .map(|(grid, brick)| (*grid, *brick)),
        [
            (near, BrickCoordinate::new(0, 0, 0)),
            (near, BrickCoordinate::new(0, 1, 0)),
            (near, BrickCoordinate::new(1, 0, 0)),
        ]
    );
    // Quiet ticks say nothing more.
    harness.server.step();
    harness.server.step();
    assert!(ship_messages(&client.received()).is_empty());
}

#[test]
fn ships_come_after_the_change_of_region_and_before_the_messages_of_the_game() {
    let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), |tick, world| {
        if tick.get() == 3 {
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
            world.send(Audience::Everyone, id("test_game:hello"), vec![1]);
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    let kinds: Vec<&str> = client
        .received()
        .iter()
        .map(|message| match message {
            ServerMessage::InterestChanged { .. } => "interest",
            ServerMessage::GridsSpawned(_) => "ships",
            ServerMessage::BrickContents { grid, .. } if grid.root_level().is_none() => {
                "ship brick"
            }
            ServerMessage::GameMessage { .. } => "game",
            ServerMessage::TickCompleted { .. } => "tick",
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        ["interest", "ships", "ship brick", "game", "tick", "tick"]
    );
}

#[test]
fn a_split_is_in_the_report_of_the_tick_it_was_done_in_and_in_no_other() {
    let (mut harness, _client) = ship_harness(ServerConfig::new(game_id()), |tick, world| {
        let ship = a_ship_id(0);
        match tick.get() {
            3 => {
                let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                build(world, ship, &[([1, 1, 1], 4), ([2, 1, 1], 4)]);
            }
            5 => {
                let part = |x: i128| SplitPart {
                    voxels: [VoxelCoordinate::new(x, 1, 1)].into_iter().collect(),
                    centre_of_mass: [x as f64 + 0.5, 1.5, 1.5],
                };
                world.split_grid(ship, vec![part(1), part(2)]).unwrap();
            }
            _ => {}
        }
    });
    let reports: Vec<StepReport> = (0..8).map(|_| harness.server.step()).collect();
    let with_records: Vec<(u64, &Vec<StructureChange>)> = reports
        .iter()
        .filter(|report| !report.structure_changes.is_empty())
        .map(|report| (report.tick.get(), &report.structure_changes))
        .collect();
    assert_eq!(with_records.len(), 1, "{with_records:?}");
    let (tick, changes) = with_records[0];
    assert_eq!(tick, 5);
    assert!(
        matches!(changes.as_slice(), [StructureChange::Split { from, parts }] if *from == a_ship_id(0) && parts.len() == 2),
        "{changes:?}"
    );
}

#[test]
fn a_ship_that_moves_is_told_once_and_one_that_is_edited_is_sent_the_edit_or_the_new_brick() {
    let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), |tick, world| {
        let ship = a_ship_id(0);
        match tick.get() {
            3 => {
                let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                build(world, ship, &[([1, 1, 1], 4)]);
            }
            5 => world.set_grid_pose(ship, ship_pose(1)).unwrap(),
            7 => build(world, ship, &[([2, 1, 1], 9)]),
            9 => build(world, ship, &[([70, 1, 1], 9)]),
            _ => {}
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 3);
    // Ticks 3 and 4: the ship appears.
    harness.server.step();
    harness.server.step();
    let told = client.received();
    let told = ship_messages(&told);
    assert!(
        matches!(told[0], ServerMessage::GridsSpawned(_)),
        "{told:?}"
    );
    // Tick 5: the move.
    let mut moves = Vec::new();
    let mut edits = Vec::new();
    for _ in 5..=10 {
        harness.server.step();
        let messages = client.received();
        for message in ship_messages(&messages) {
            match message {
                ServerMessage::GridsChanged(changes) => moves.push(changes.clone()),
                other => edits.push(other.clone()),
            }
        }
    }
    assert_eq!(moves.len(), 1, "told once");
    assert_eq!(moves[0][0].id, a_ship_id(0));
    assert_eq!(moves[0][0].pose, ship_pose(1));
    // Tick 7: a voxel changed in a brick the client has. Tick 9: a voxel in a brick that did not exist, so the whole brick is sent.
    let [
        ServerMessage::VoxelEdits {
            grid,
            brick,
            changes,
            resulting_digest,
        },
        ServerMessage::BrickContents {
            grid: new_grid,
            brick: new_brick,
            contents,
        },
    ] = &edits[..]
    else {
        panic!("{edits:?}");
    };
    assert_eq!((*grid, *brick), (a_ship_id(0), BrickCoordinate::ORIGIN));
    assert_eq!(changes.len(), 1);
    assert_eq!(
        *resulting_digest,
        harness
            .server
            .world()
            .grids()
            .get(a_ship_id(0))
            .unwrap()
            .voxels
            .brick(BrickCoordinate::ORIGIN)
            .unwrap()
            .content_digest()
    );
    assert_eq!(
        (*new_grid, *new_brick),
        (a_ship_id(0), BrickCoordinate::new(2, 0, 0))
    );
    assert_eq!(
        contents.content_digest(),
        harness
            .server
            .world()
            .grids()
            .get(a_ship_id(0))
            .unwrap()
            .voxels
            .brick(BrickCoordinate::new(2, 0, 0))
            .unwrap()
            .content_digest()
    );
}

#[test]
fn a_ship_that_leaves_the_region_is_dropped_and_is_sent_whole_again_when_it_returns() {
    let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), |tick, world| {
        match tick.get() {
            3 => {
                let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                build(world, ship, &[([1, 1, 1], 4), ([40, 1, 1], 5)]);
            }
            5 => world.set_grid_pose(a_ship_id(0), ship_pose(60)).unwrap(),
            7 => world.set_grid_pose(a_ship_id(0), ship_pose(-1)).unwrap(),
            _ => {}
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    client.received();
    // Tick 5: it moved out of the region.
    harness.server.step();
    let gone = client.received();
    assert_eq!(
        ship_messages(&gone),
        [&ServerMessage::GridsDespawned(vec![a_ship_id(0)])]
    );
    harness.server.step();
    harness.server.step();
    // Tick 7: back, so it is a new arrival, with every brick, in place of a move.
    let back = client.received();
    let told = ship_messages(&back);
    assert!(
        matches!(told[0], ServerMessage::GridsSpawned(_)),
        "{told:?}"
    );
    assert!(
        matches!(told[1], ServerMessage::BrickContents { .. })
            && matches!(told[2], ServerMessage::BrickContents { .. })
    );
    assert_eq!(told.len(), 3);
}

#[test]
fn a_client_that_watches_nothing_or_another_level_is_sent_no_ships() {
    let game = Game::new(&ALL_PLUGINS);
    let (world, second) = two_level_world(&game);
    let logic = ScriptedLogic::new().on_tick(move |tick, world| {
        if tick.get() == 3 {
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
            let other = world.create_grid(second, ship_pose(0)).unwrap();
            build(world, other, &[([1, 1, 1], 4)]);
        }
    });
    let mut harness = Harness::with_logic(&game, world, ServerConfig::new(game_id()), logic);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    // Watching nothing, it is sent nothing.
    harness.server.step();
    assert!(ship_messages(&client.received()).is_empty());
    // Watching the second level, it is sent the ship of that level and not the other.
    client.send(&ClientMessage::SetInterest {
        level: second,
        region: BrickBox::around(BrickCoordinate::ORIGIN, 2),
        free: Vec::new(),
    });
    harness.server.step();
    let messages = client.received();
    let told = ship_messages(&messages);
    let ServerMessage::GridsSpawned(spawned) = told[0] else {
        panic!("{told:?}");
    };
    assert_eq!(
        spawned
            .iter()
            .map(|state| (state.id, state.level))
            .collect::<Vec<_>>(),
        [(a_ship_id(1), second)]
    );
    // And watching the main level again swaps them.
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    let messages = client.received();
    let told = ship_messages(&messages);
    assert_eq!(told[0], &ServerMessage::GridsDespawned(vec![a_ship_id(1)]));
    let ServerMessage::GridsSpawned(spawned) = told[1] else {
        panic!("{told:?}");
    };
    assert_eq!(spawned[0].id, a_ship_id(0));
}

#[test]
fn ships_past_the_budget_of_bricks_are_left_out_in_order_of_id() {
    let mut config = ServerConfig::new(game_id());
    config.maximum_ship_bricks = 3;
    let (mut harness, mut client) = ship_harness(config, |tick, world| {
        if tick.get() == 3 {
            // Two bricks, then two (which would make four), then one (which fits beside the first).
            for voxels in [
                &[([1, 1, 1], 4), ([40, 1, 1], 4)][..],
                &[([1, 1, 1], 4), ([40, 1, 1], 4)][..],
                &[([1, 1, 1], 4)][..],
            ] {
                let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                build(world, ship, voxels);
            }
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    let told = ship_messages(&messages);
    let ServerMessage::GridsSpawned(spawned) = told[0] else {
        panic!("{told:?}");
    };
    assert_eq!(
        spawned.iter().map(|state| state.id).collect::<Vec<_>>(),
        [a_ship_id(0), a_ship_id(2)]
    );
}

#[test]
fn a_ship_removed_in_the_tick_it_was_edited_is_gone_from_the_picture_without_trouble() {
    let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), |tick, world| {
        match tick.get() {
            3 => {
                let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                build(world, ship, &[([1, 1, 1], 4)]);
            }
            5 => {
                build(world, a_ship_id(0), &[([2, 1, 1], 4)]);
                assert!(world.remove_grid(a_ship_id(0)).is_some());
            }
            _ => {}
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    client.received();
    harness.server.step();
    let messages = client.received();
    assert_eq!(
        ship_messages(&messages),
        [&ServerMessage::GridsDespawned(vec![a_ship_id(0)])]
    );
}

// ---- entities aboard ships ----

/// A pose in the frame of a ship at a brick and an offset of its own coordinates.
fn aboard_at(ship: GridId, brick_x: i128, offset_x: f64) -> EntityPose {
    EntityPose::new(
        ship,
        WorldPosition::new(BrickCoordinate::new(brick_x, 0, 0), [offset_x, 5.0, 5.0]),
        Orientation::IDENTITY,
    )
}

/// A server with the cow kind whose game does `act` at each tick, and a client that has logged in.
fn herd_ship_harness(
    act: impl FnMut(Tick, &mut server::ServerWorld) + Send + 'static,
) -> (Harness, TestClient) {
    herd_ship_harness_with(ServerConfig::new(game_id()), act)
}

fn herd_ship_harness_with(
    config: ServerConfig,
    act: impl FnMut(Tick, &mut server::ServerWorld) + Send + 'static,
) -> (Harness, TestClient) {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new()
        .with_entity_catalog(cow_catalog())
        .on_tick(act);
    let mut harness = Harness::with_logic(&game, game.new_world(), config, logic);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    (harness, client)
}

/// The entities the messages say came in, with the frame each is in, in the order told.
fn spawned_frames(messages: &[ServerMessage]) -> Vec<(EntityId, GridId)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::EntitiesSpawned(states) => Some(states),
            _ => None,
        })
        .flatten()
        .map(|state| (state.id, state.pose.grid))
        .collect()
}

#[test]
fn a_client_is_told_of_the_entities_aboard_the_ships_it_holds_after_the_ship_and_of_no_others() {
    let (mut harness, mut client) = herd_ship_harness(|tick, world| {
        if tick.get() == 3 {
            let near = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            build(world, near, &[([1, 1, 1], 4)]);
            let far = world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
            build(world, far, &[([1, 1, 1], 4)]);
            let cow = id("test:cow");
            // 1: in the level, at the same coordinates as 2. 2: aboard the near ship. 3: aboard the far ship, at coordinates the
            // region covers. 4: hidden, aboard the near ship, in a brick of the ship that the region does not cover (a ship is in
            // the picture whole, so those aboard are told of wherever they are).
            for pose in [
                pose_in(0, 3.0),
                aboard_at(near, 0, 3.0),
                aboard_at(far, 0, 3.0),
                aboard_at(near, 90, 3.0),
            ] {
                world.spawn_entity(&cow, pose, ComponentBag::new()).unwrap();
            }
            world
                .set_entity_component(EntityId::new(4), &Hidden(true))
                .unwrap();
            // 5: aboard the near ship, far from its bricks, not hidden.
            world
                .spawn_entity(&cow, aboard_at(near, -70, 3.0), ComponentBag::new())
                .unwrap();
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    assert_eq!(
        spawned_frames(&messages),
        [
            (EntityId::new(1), GridId::MAIN),
            (EntityId::new(2), a_ship_id(0)),
            (EntityId::new(5), a_ship_id(0)),
        ]
    );
    // The ship and its bricks come before the entities, so a client can place them the moment it hears of them.
    let position = |wanted: fn(&ServerMessage) -> bool| messages.iter().position(wanted).unwrap();
    assert!(
        position(|message| matches!(message, ServerMessage::GridsSpawned(_)))
            < position(|message| matches!(message, ServerMessage::EntitiesSpawned(_)))
    );
    // The pose told is the one in the frame of the ship, not the world's.
    let ServerMessage::EntitiesSpawned(states) = messages
        .iter()
        .find(|message| matches!(message, ServerMessage::EntitiesSpawned(_)))
        .unwrap()
    else {
        unreachable!()
    };
    assert_eq!(states[1].pose, aboard_at(a_ship_id(0), 0, 3.0));
}

#[test]
fn a_ship_that_is_far_is_told_of_without_bricks_or_those_aboard_and_with_both_when_the_client_comes_near()
 {
    let mut config = ServerConfig::new(game_id());
    config.far_ships = Some(server::FarShipSettings {
        minimum_apparent_size: 0.005,
        maximum_ships: 4,
    });
    let (mut harness, mut client) = herd_ship_harness_with(config, |tick, world| {
        if tick.get() == 3 {
            // A ship of one brick, 1,280 voxels from where the client watches: 0.025 of a radian.
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
            world
                .spawn_entity(
                    &id("test:cow"),
                    aboard_at(ship, 0, 3.0),
                    ComponentBag::new(),
                )
                .unwrap();
        }
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    let told: Vec<&ServerMessage> = messages
        .iter()
        .filter(|message| {
            matches!(
                message,
                ServerMessage::GridsSpawned(_)
                    | ServerMessage::GridsDespawned(_)
                    | ServerMessage::BrickContents { .. }
                    | ServerMessage::EntitiesSpawned(_)
            ) && !matches!(message, ServerMessage::BrickContents { grid, .. } if *grid == GridId::MAIN)
        })
        .collect();
    let [ServerMessage::GridsSpawned(spawned)] = &told[..] else {
        panic!("only the ship is told of, with no brick and nobody aboard: {told:?}");
    };
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].id, a_ship_id(0));
    assert!(matches!(
        spawned[0].content,
        protocol::GridContent::Far { bounds } if bounds == BrickBox::around(BrickCoordinate::ORIGIN, 0)
    ));

    // The client goes to the ship: it is taken back, told of with its brick, and the cow aboard comes with it.
    client.watch(BrickCoordinate::new(40, 0, 0), 2);
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    let kinds: Vec<&str> = messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::GridsDespawned(_) => Some("ship taken back"),
            ServerMessage::GridsSpawned(_) => Some("ship"),
            ServerMessage::BrickContents { grid, .. } if *grid != GridId::MAIN => Some("brick"),
            ServerMessage::EntitiesSpawned(_) => Some("entities"),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, ["ship taken back", "ship", "brick", "entities"]);
}

#[test]
fn the_plugins_can_ask_which_ships_a_client_was_told_of_as_far_away_and_they_are_no_longer_so_when_it_goes_near()
 {
    let mut config = ServerConfig::new(game_id());
    config.far_ships = Some(server::FarShipSettings {
        minimum_apparent_size: 0.005,
        maximum_ships: 4,
    });
    // What a system sees at the start of each tick, for the first client.
    let seen: Arc<Mutex<Vec<Vec<GridId>>>> = Arc::default();
    let record = Arc::clone(&seen);
    let (mut harness, mut client) = herd_ship_harness_with(config, move |tick, world| {
        if tick.get() == 3 {
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
        }
        // (The ticks while the client was logging in have none.)
        let ships = world
            .clients()
            .next()
            .map(|first| world.far_ships_of(first).collect())
            .unwrap_or_default();
        record.lock().unwrap().push(ships);
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    for _ in 0..4 {
        harness.server.step();
    }
    // Told of in the tick after the ship was made, seen by the tick after that.
    assert_eq!(seen.lock().unwrap().last().unwrap(), &[a_ship_id(0)]);
    assert!(seen.lock().unwrap().iter().any(Vec::is_empty));
    // Near: not far.
    client.watch(BrickCoordinate::new(40, 0, 0), 2);
    for _ in 0..3 {
        harness.server.step();
    }
    assert!(seen.lock().unwrap().last().unwrap().is_empty());
}

#[test]
fn an_entity_aboard_moves_with_a_pose_in_the_frame_of_the_ship_and_the_ship_moving_tells_only_the_ship()
 {
    let (mut harness, mut client) = herd_ship_harness(|tick, world| match tick.get() {
        3 => {
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
            world
                .spawn_entity(
                    &id("test:cow"),
                    aboard_at(ship, 0, 3.0),
                    ComponentBag::new(),
                )
                .unwrap();
        }
        // The ship moves and the cow does not.
        6 => world.set_grid_pose(a_ship_id(0), ship_pose(1)).unwrap(),
        // The cow walks in the ship.
        8 => world
            .set_entity_pose(EntityId::new(1), aboard_at(a_ship_id(0), 0, 4.0))
            .unwrap(),
        _ => {}
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    client.received();
    // Tick 5: nothing. Tick 6: the ship moved, and the cow aboard did not, so it is not told of.
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    assert!(entity_messages(&messages).is_empty(), "{messages:?}");
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, ServerMessage::GridsChanged(_)))
    );
    // Tick 7, 8: the cow walked, and the pose told is in the frame of the ship.
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    let [ServerMessage::EntitiesChanged(changed)] = entity_messages(&messages)[..] else {
        panic!("{messages:?}");
    };
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].pose, Some(aboard_at(a_ship_id(0), 0, 4.0)));
}

#[test]
fn a_ship_that_leaves_the_picture_takes_those_aboard_with_it_and_they_come_back_with_it() {
    let (mut harness, mut client) = herd_ship_harness(|tick, world| match tick.get() {
        3 => {
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
            world
                .spawn_entity(
                    &id("test:cow"),
                    aboard_at(ship, 0, 3.0),
                    ComponentBag::new(),
                )
                .unwrap();
        }
        6 => world.set_grid_pose(a_ship_id(0), ship_pose(40)).unwrap(),
        9 => world.set_grid_pose(a_ship_id(0), ship_pose(0)).unwrap(),
        _ => {}
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    assert_eq!(spawned_frames(&client.received()).len(), 1);
    harness.server.step();
    harness.server.step();
    // The ship left the region at tick 6: the ship and the cow are both gone.
    let messages = client.received();
    assert!(messages.contains(&ServerMessage::GridsDespawned(vec![a_ship_id(0)])));
    assert!(messages.contains(&ServerMessage::EntitiesDespawned(vec![EntityId::new(1)])));
    for _ in 7..9 {
        harness.server.step();
        client.received();
    }
    harness.server.step(); // tick 9: the ship is back.
    let messages = client.received();
    assert_eq!(
        spawned_frames(&messages),
        [(EntityId::new(1), a_ship_id(0))]
    );
}

#[test]
fn a_ship_removed_with_someone_aboard_leaves_them_in_the_level_as_a_change_of_pose_not_a_new_entity()
 {
    let (mut harness, mut client) = herd_ship_harness(|tick, world| match tick.get() {
        3 => {
            let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            build(world, ship, &[([1, 1, 1], 4)]);
            world
                .spawn_entity(
                    &id("test:cow"),
                    aboard_at(ship, 0, 3.0),
                    ComponentBag::new(),
                )
                .unwrap();
        }
        6 => {
            world.remove_grid(a_ship_id(0)).unwrap();
        }
        _ => {}
    });
    client.watch(BrickCoordinate::ORIGIN, 2);
    harness.server.step();
    harness.server.step();
    client.received();
    harness.server.step();
    harness.server.step();
    let messages = client.received();
    assert!(messages.contains(&ServerMessage::GridsDespawned(vec![a_ship_id(0)])));
    // The same entity, now in the level (the ship was at the origin, unturned, so it is where it was).
    assert!(spawned_frames(&messages).is_empty(), "{messages:?}");
    let [ServerMessage::EntitiesChanged(changed)] = entity_messages(&messages)[..] else {
        panic!("{messages:?}");
    };
    assert_eq!(changed[0].id, EntityId::new(1));
    assert_eq!(changed[0].pose, Some(pose_in(0, 3.0)));
}

#[test]
fn a_game_can_send_a_client_away_with_a_reason_and_the_client_is_told_and_gone_from_the_world() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_message(|client, kind, _, world| {
        if *kind == id("test_game:go_away") {
            world.disconnect_client(client, "you chose to quit");
            // Nobody to send away is not an error, and a client is sent away once however often it is asked.
            world.disconnect_client(ClientId::new(77), "nobody");
            world.disconnect_client(client, "again");
        }
    });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    client.send(&ClientMessage::GameMessage {
        kind: id("test_game:go_away"),
        payload: Vec::new(),
    });
    let report = harness.server.step();
    assert_eq!(
        report.left,
        [(
            ClientId::new(1),
            LeaveReason::SentAway("you chose to quit".to_owned())
        )]
    );
    let seen = client.received();
    assert!(
        seen.iter().any(|message| matches!(message, ServerMessage::Disconnected { reason } if reason == "you chose to quit")),
        "{seen:?}"
    );
    assert_eq!(harness.server.connected_clients().count(), 0);
    // The game heard that they left, as it does of any client that goes.
    assert!(
        harness
            .logic_events()
            .contains(&LogicEvent::Left(ClientId::new(1)))
    );
}

#[test]
fn a_client_is_sent_the_ship_its_own_body_is_aboard_wherever_it_watches_and_for_as_long_as_it_is_aboard()
 {
    // Two ships far from the origin, where both clients watch; the cow of the first client is aboard the first of them from tick 3, and steps off it at tick 8.
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new()
        .with_entity_catalog(cow_catalog())
        .on_tick(move |tick, world| match tick.get() {
            3 => {
                let aboard = world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
                build(world, aboard, &[([1, 1, 1], 4)]);
                let other = world.create_grid(LevelIndex::MAIN, ship_pose(41)).unwrap();
                build(world, other, &[([1, 1, 1], 4)]);
                let on_it = EntityPose::new(
                    aboard,
                    WorldPosition::new(BrickCoordinate::ORIGIN, [3.0, 2.0, 3.0]),
                    Orientation::IDENTITY,
                );
                let cow = world
                    .spawn_entity(&id("test:cow"), on_it, ComponentBag::new())
                    .unwrap();
                world.set_client_focus(ClientId::new(1), Some(cow));
                // (Nobody is connected as this one: it has no effect.)
                world.set_client_focus(ClientId::new(9), Some(cow));
                assert_eq!(world.client_focus(ClientId::new(1)), Some(cow));
                assert_eq!(world.client_focus(ClientId::new(9)), None);
            }
            8 => {
                let cow = EntityId::new(1);
                world.set_entity_pose(cow, pose_in(0, 3.0)).unwrap();
            }
            _ => {}
        });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let (mut focused, mut other) = (harness.connect(), harness.connect());
    harness.log_in(&mut [&mut focused, &mut other]);
    focused.received();
    other.received();
    focused.watch(BrickCoordinate::ORIGIN, 2);
    other.watch(BrickCoordinate::ORIGIN, 2);
    let (mut focused_told, mut other_told) = (Vec::new(), Vec::new());
    for _ in 0..12 {
        harness.server.step();
        focused_told.extend(focused.received());
        other_told.extend(other.received());
    }
    let spawned = |messages: &[ServerMessage]| -> Vec<Vec<GridId>> {
        messages
            .iter()
            .filter_map(|message| match message {
                ServerMessage::GridsSpawned(states) => {
                    Some(states.iter().map(|state| state.id).collect())
                }
                _ => None,
            })
            .collect()
    };
    let despawned = |messages: &[ServerMessage]| -> Vec<Vec<GridId>> {
        messages
            .iter()
            .filter_map(|message| match message {
                ServerMessage::GridsDespawned(ids) => Some(ids.clone()),
                _ => None,
            })
            .collect()
    };
    // The one whose body is aboard is told of that ship (once, and not of the other), and told to forget it when the body is off it; the other is told of neither.
    assert_eq!(spawned(&focused_told), [vec![a_ship_id(0)]]);
    assert_eq!(despawned(&focused_told), [vec![a_ship_id(0)]]);
    assert!(
        ship_messages(&other_told).is_empty(),
        "{:?}",
        ship_messages(&other_told)
    );
    // And it was sent with its bricks: the ship was whole in the client's picture.
    assert!(focused_told.iter().any(|message| matches!(
        message,
        ServerMessage::BrickContents { grid, .. } if *grid == a_ship_id(0)
    )));
}

#[test]
fn the_ship_a_clients_body_is_aboard_takes_the_budget_of_bricks_before_a_ship_with_a_lower_id() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new()
        .with_entity_catalog(cow_catalog())
        .on_tick(move |tick, world| {
            if tick.get() == 3 {
                // A ship in the region the client watches (the lower id), and one far away that it rides: a brick each, and room for one.
                let near = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                build(world, near, &[([1, 1, 1], 4)]);
                let ridden = world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
                build(world, ridden, &[([1, 1, 1], 4)]);
                let on_it = EntityPose::new(
                    ridden,
                    WorldPosition::new(BrickCoordinate::ORIGIN, [3.0, 2.0, 3.0]),
                    Orientation::IDENTITY,
                );
                let cow = world
                    .spawn_entity(&id("test:cow"), on_it, ComponentBag::new())
                    .unwrap();
                world.set_client_focus(ClientId::new(1), Some(cow));
            }
        });
    let config = ServerConfig {
        maximum_ship_bricks: 1,
        ..ServerConfig::new(game_id())
    };
    let mut harness = Harness::with_logic(&game, game.new_world(), config, logic);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    client.watch(BrickCoordinate::ORIGIN, 2);
    let mut told = Vec::new();
    for _ in 0..8 {
        harness.server.step();
        told.extend(client.received());
    }
    let spawned: Vec<GridId> = told
        .iter()
        .filter_map(|message| match message {
            ServerMessage::GridsSpawned(states) => Some(states.iter().map(|state| state.id)),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(spawned, [a_ship_id(1)]);
}

// ---- Replacing the package while the world runs (`hot-reload-plan.md`, step 5, phase 4; `specs/package-replacement-spec.md`) ----

/// The block that these tests append to the registry of blocks.
fn crystal() -> NamespacedId {
    id("new_mod:crystal")
}

/// What a client is told when `identifiers` were appended to the registry of blocks.
fn blocks_appended(identifiers: &[NamespacedId]) -> protocol::RegistryAdditions {
    protocol::RegistryAdditions {
        registry: world_storage::test_support::block_kind(),
        identifiers: identifiers.to_vec(),
    }
}

fn is_a_replacement(frame: &[u8]) -> bool {
    matches!(
        ServerMessage::decode(frame),
        Ok(ServerMessage::PackageReplaced { .. })
    )
}

#[test]
fn a_replaced_package_is_the_first_message_of_the_next_tick_for_every_client_that_was_there_and_is_sent_once()
 {
    let (mut game, mut harness) = default_harness();
    let mut watching = harness.connect();
    let mut idle = harness.connect();
    harness.log_in(&mut [&mut watching, &mut idle]);
    watching.received();
    idle.received();
    watching.watch(BrickCoordinate::ORIGIN, 1);
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![7, 7], &game.registries())
        .unwrap();
    assert!(
        watching.received().is_empty() && idle.received().is_empty(),
        "nothing is sent until the tick"
    );

    harness.server.step();
    let replaced = ServerMessage::PackageReplaced {
        appended: vec![blocks_appended(&[crystal()])],
        package: vec![7, 7],
    };
    let told = watching.received();
    assert_eq!(
        told.first(),
        Some(&replaced),
        "before the change of what it watches, so that the rest of the tick is read with the new package: {told:?}"
    );
    assert!(
        matches!(told[1], ServerMessage::InterestChanged { .. }),
        "{told:?}"
    );
    assert!(matches!(
        idle.received()[..],
        [
            ServerMessage::PackageReplaced { .. },
            ServerMessage::TickCompleted { .. }
        ]
    ));

    harness.server.step();
    for client in [&mut watching, &mut idle] {
        assert!(
            client
                .received()
                .iter()
                .all(|message| !matches!(message, ServerMessage::PackageReplaced { .. })),
            "a package is replaced once"
        );
    }
}

#[test]
fn the_replacement_is_the_same_bytes_for_every_client_whatever_it_watches() {
    let (mut game, mut harness) = default_harness();
    let mut near = harness.connect();
    let mut far = harness.connect();
    let mut idle = harness.connect();
    harness.log_in(&mut [&mut near, &mut far, &mut idle]);
    near.watch(BrickCoordinate::ORIGIN, 1);
    far.watch(brick(40, 0, 0), 1);
    harness.server.step();
    for client in [&mut near, &mut far, &mut idle] {
        client.received();
    }
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![1, 2, 3], &game.registries())
        .unwrap();
    harness.server.step();
    let first_frames: Vec<Vec<u8>> = [&mut near, &mut far, &mut idle]
        .into_iter()
        .map(|client| client.raw_frames().remove(0))
        .collect();
    assert!(is_a_replacement(&first_frames[0]));
    assert_eq!(first_frames[0], first_frames[1]);
    assert_eq!(first_frames[0], first_frames[2]);
}

#[test]
fn a_client_that_joins_after_a_replacement_is_welcomed_with_the_new_package_and_the_new_tables_and_is_never_sent_the_message()
 {
    let (mut game, mut harness) = default_harness();
    let mut early = harness.connect();
    harness.log_in(&mut [&mut early]);
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![5], &game.registries())
        .unwrap();
    harness.server.step();

    let mut late = harness.connect();
    harness.log_in(&mut [&mut late]);
    let told = late.received();
    let [
        ServerMessage::Welcome(welcome),
        ServerMessage::TickCompleted { .. },
    ] = &told[..]
    else {
        panic!("a welcome and a tick, and no replacement: {told:?}");
    };
    assert_eq!(welcome.package, vec![5]);
    assert_eq!(
        welcome.world_description,
        harness.server.world().describe(&game.registries()).unwrap(),
        "the registries it is told of have the block the package gained"
    );
    harness.server.step();
    assert!(
        late.received()
            .iter()
            .all(|message| !matches!(message, ServerMessage::PackageReplaced { .. }))
    );
}

#[test]
fn a_client_welcomed_in_the_tick_of_the_replacement_has_the_new_package_in_its_welcome_and_is_not_told_twice()
 {
    let (mut game, mut harness) = default_harness();
    let mut early = harness.connect();
    harness.log_in(&mut [&mut early]);
    early.received();
    let mut joining = harness.connect();
    joining.hello();
    harness.server.step();
    joining.prove();
    // (The tick that challenged the one was a tick of the other too.)
    early.received();
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![5], &game.registries())
        .unwrap();
    // This tick welcomes the one and replaces the package of the other.
    let report = harness.server.step();
    assert_eq!(report.joined, [ClientId::new(2)]);

    let told = joining.received();
    let [
        ServerMessage::Welcome(welcome),
        ServerMessage::TickCompleted { .. },
    ] = &told[..]
    else {
        panic!("a welcome that has the package, and nothing to replace: {told:?}");
    };
    assert_eq!(welcome.package, vec![5]);
    assert!(matches!(
        early.received()[0],
        ServerMessage::PackageReplaced { .. }
    ));
}

#[test]
fn replacements_made_before_the_same_tick_are_one_message_with_all_that_was_appended_and_the_last_package()
 {
    let (mut game, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![1], &game.registries())
        .unwrap();
    let ruby = id("new_mod:ruby");
    game.blocks.register(ruby.clone(), ()).unwrap();
    harness
        .server
        .replace_package(vec![2], &game.registries())
        .unwrap();
    harness.server.step();
    assert_eq!(
        client.received()[..],
        [
            ServerMessage::PackageReplaced {
                appended: vec![blocks_appended(&[crystal(), ruby])],
                package: vec![2],
            },
            ServerMessage::TickCompleted { tick: Tick::new(3) },
        ]
    );
}

#[test]
fn a_rule_that_asks_for_a_reload_is_answered_after_the_tick_once_and_only_when_it_asked() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_command(|client, text, world| {
        if text == "/reload" {
            world.request_reload();
            world.reply(client, "reading the packs again");
        }
    });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    harness.server.step();
    assert!(!harness.server.take_reload_request(), "nobody asked");

    client.send(&ClientMessage::Command {
        text: "/reload".to_owned(),
    });
    harness.server.step();
    assert!(harness.server.take_reload_request());
    assert!(
        !harness.server.take_reload_request(),
        "asked for once, taken once"
    );
    harness.server.step();
    assert!(!harness.server.take_reload_request(), "and not asked again");
}

#[test]
fn a_later_replacement_appends_only_what_the_earlier_one_did_not() {
    let (mut game, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![1], &game.registries())
        .unwrap();
    harness.server.step();
    client.received();

    let ruby = id("new_mod:ruby");
    game.blocks.register(ruby.clone(), ()).unwrap();
    harness
        .server
        .replace_package(vec![2], &game.registries())
        .unwrap();
    harness.server.step();
    assert_eq!(
        client.received()[0],
        ServerMessage::PackageReplaced {
            appended: vec![blocks_appended(&[ruby])],
            package: vec![2],
        },
        "the crystal was told already"
    );
}

#[test]
fn a_replacement_that_adds_no_entry_still_replaces_the_package_and_appends_nothing() {
    let (game, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    harness
        .server
        .replace_package(vec![8], &game.registries())
        .unwrap();
    harness.server.step();
    assert!(matches!(
        &client.received()[0],
        ServerMessage::PackageReplaced { appended, package } if appended.is_empty() && package == &vec![8]
    ));
}

#[test]
fn a_replacement_that_drops_renames_or_adds_a_kind_of_registry_is_refused_and_changes_nothing() {
    use content_registry::Registry;

    let (game, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    let before = harness.server.world().describe(&game.registries()).unwrap();

    // An entry fewer.
    let mut shorter = Game::new(&ALL_PLUGINS);
    let mut shortened = Registry::new();
    for (_, entry) in game.blocks.iter().take(game.blocks.len() - 1) {
        shortened.register(entry.identifier().clone(), ()).unwrap();
    }
    shorter.blocks = shortened;
    let error = harness
        .server
        .replace_package(vec![1], &shorter.registries())
        .unwrap_err();
    assert!(error.to_string().contains("voxel_content:block"), "{error}");

    // An entry with another name in its place (the numbers of what was there never change).
    let mut renamed = Registry::new();
    for (index, (_, entry)) in game.blocks.iter().enumerate() {
        let identifier = if index == 3 {
            id("new_mod:instead")
        } else {
            entry.identifier().clone()
        };
        renamed.register(identifier, ()).unwrap();
    }
    let mut other = Game::new(&ALL_PLUGINS);
    other.blocks = renamed;
    let error = harness
        .server
        .replace_package(vec![2], &other.registries())
        .unwrap_err();
    assert!(error.to_string().contains("new_mod:instead"), "{error}");

    // A registry that clients were not told of.
    let mut things = Registry::new();
    things.register(id("new_mod:thing"), ()).unwrap();
    let mut registries = game.registries();
    registries.push((id("new_mod:things"), &things));
    let error = harness
        .server
        .replace_package(vec![3], &registries)
        .unwrap_err();
    assert!(error.to_string().contains("new_mod:things"), "{error}");

    // Nothing was kept of any of them: no message, and a welcome as it was.
    harness.server.step();
    let told = client.received();
    assert!(
        matches!(told[..], [ServerMessage::TickCompleted { .. }]),
        "only the tick completes: {told:?}"
    );
    let mut late = harness.connect();
    harness.log_in(&mut [&mut late]);
    let told = late.received();
    let [ServerMessage::Welcome(welcome), ..] = &told[..] else {
        panic!("a welcome: {told:?}");
    };
    assert_eq!(welcome.package, Vec::<u8>::new());
    assert_eq!(welcome.world_description, before);
}

// ---- Packs that clients keep as files (`specs/pack-archive-spec.md`, step 4) ----

/// A pack of a few small files and one large one, with `code/secret.py` withheld from clients. The large file is not compressible by design (there is no compression),
/// so its size is the archive's.
fn a_served_pack(pack_id: &str, filler: usize) -> server::ServedPack {
    let big: Vec<u8> = (0..filler)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let archive = pack_archive::Archive::from_files([
        (
            "pack.json".to_owned(),
            format!("{{\"id\":\"{pack_id}\"}}").into_bytes(),
        ),
        ("blocks/a.json".to_owned(), b"A".to_vec()),
        ("code/secret.py".to_owned(), b"withheld".to_vec()),
        ("textures/big.bin".to_owned(), big),
    ])
    .unwrap();
    server::ServedPack::new(pack_id, &archive, |path| !path.starts_with("code/")).unwrap()
}

fn pack_harness(packs: Vec<server::ServedPack>, bytes_per_tick: usize) -> (Game, Harness) {
    let game = Game::new(&ALL_PLUGINS);
    let config = ServerConfig::new(game_id())
        .with_packs(packs)
        .with_pack_bytes_per_tick(bytes_per_tick);
    let harness = Harness::new(&game, game.new_world(), config);
    (game, harness)
}

/// The pieces of packs among `messages`, as (root, offset, bytes).
fn pack_chunks_in(messages: &[ServerMessage]) -> Vec<(pack_archive::Hash, u64, Vec<u8>)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::PackChunk {
                root,
                offset,
                bytes,
            } => Some((*root, *offset, bytes.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_server_without_packs_never_sends_a_list_and_asks_for_none_are_answered_with_nothing() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    harness.server.step();
    let told = client.received();
    assert!(
        told.iter().all(|message| !matches!(
            message,
            ServerMessage::Packs { .. } | ServerMessage::PackChunk { .. }
        )),
        "{told:?}"
    );
    client.send(&ClientMessage::RequestPacks {
        roots: vec![pack_archive::Hash::of(b"nothing")],
    });
    harness.server.step();
    assert!(pack_chunks_in(&client.received()).is_empty());
}

#[test]
fn a_server_with_packs_lists_them_in_load_order_right_after_the_welcome_to_every_client() {
    let packs = vec![a_served_pack("zeta", 10), a_served_pack("alpha", 20)];
    let listings: Vec<protocol::PackListing> =
        packs.iter().map(|pack| pack.listing().clone()).collect();
    let (_, mut harness) = pack_harness(packs, 1 << 20);
    let mut first = harness.connect();
    let mut second = harness.connect();
    harness.log_in(&mut [&mut first, &mut second]);
    for client in [&mut first, &mut second] {
        let told = client.received();
        assert!(
            matches!(&told[..], [
                ServerMessage::Welcome(_),
                ServerMessage::Packs { listings: list, whole: true },
                ServerMessage::TickCompleted { .. },
            ] if *list == listings),
            "{told:?}"
        );
    }
    // The order is the order the server was given (zeta loads before alpha), not the order of the names.
    assert_eq!(listings[0].id, "zeta");
}

#[test]
fn a_client_that_asks_for_a_pack_is_sent_its_archive_without_what_is_withheld_a_piece_a_tick() {
    use protocol::MAXIMUM_PACK_CHUNK;
    let pack = a_served_pack("my_pack", MAXIMUM_PACK_CHUNK * 2 + 1_000);
    let listing = pack.listing().clone();
    let (_, mut harness) = pack_harness(vec![pack], MAXIMUM_PACK_CHUNK);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    client.send(&ClientMessage::RequestPacks {
        roots: vec![listing.root()],
    });
    let mut pieces = Vec::new();
    let mut ticks_with_pieces = 0;
    for _ in 0..8 {
        harness.server.step();
        let told = client.received();
        let now = pack_chunks_in(&told);
        // a tick closes the pieces it carries: the last message of the tick is its completion
        assert!(matches!(
            told.last(),
            Some(ServerMessage::TickCompleted { .. })
        ));
        if !now.is_empty() {
            ticks_with_pieces += 1;
        }
        assert!(
            now.len() <= 1,
            "the budget is one piece a tick: {}",
            now.len()
        );
        pieces.extend(now);
    }
    assert!(pieces.len() >= 3, "{}", pieces.len());
    assert_eq!(
        ticks_with_pieces,
        pieces.len(),
        "spread over ticks, not sent at once"
    );
    let mut archive = Vec::new();
    for (root, offset, bytes) in &pieces {
        assert_eq!(*root, listing.root());
        assert_eq!(*offset as usize, archive.len(), "in order");
        archive.extend_from_slice(bytes);
    }
    assert_eq!(archive.len() as u64, listing.archive_size);
    let received = pack_archive::Archive::from_bytes(&archive, &pack_archive::Limits::default())
        .expect("the pieces put together are the canonical archive");
    listing
        .index
        .verify_received(&received)
        .expect("it holds exactly the files sent, each as the index says");
    assert!(received.get("code/secret.py").is_none());
    assert!(
        listing
            .index
            .entries()
            .iter()
            .any(|entry| entry.path == "code/secret.py" && !entry.sent)
    );
    assert_eq!(listing.index.root_hash(), listing.root());
}

#[test]
fn a_request_for_a_pack_that_is_not_listed_is_ignored_and_a_pack_asked_for_twice_is_sent_once() {
    let one = a_served_pack("one", 100);
    let two = a_served_pack("two", 200);
    let (root_one, root_two) = (one.listing().root(), two.listing().root());
    let (_, mut harness) = pack_harness(vec![one, two], 1 << 20);
    let mut asking = harness.connect();
    let mut idle = harness.connect();
    harness.log_in(&mut [&mut asking, &mut idle]);
    asking.received();
    idle.received();
    asking.send(&ClientMessage::RequestPacks {
        roots: vec![pack_archive::Hash::of(b"not a pack here"), root_two],
    });
    asking.send(&ClientMessage::RequestPacks {
        roots: vec![root_two],
    });
    harness.server.step();
    let pieces = pack_chunks_in(&asking.received());
    assert_eq!(pieces.len(), 1, "one small pack, one piece, once");
    assert_eq!(pieces[0].0, root_two);
    assert!(
        pack_chunks_in(&idle.received()).is_empty(),
        "only to who asked"
    );
    // another pack, asked for later, is sent too
    asking.send(&ClientMessage::RequestPacks {
        roots: vec![root_one],
    });
    harness.server.step();
    let pieces = pack_chunks_in(&asking.received());
    assert_eq!(
        pieces.iter().map(|piece| piece.0).collect::<Vec<_>>(),
        [root_one]
    );
}

#[test]
fn a_request_before_the_client_is_logged_in_is_refused_like_any_other_message() {
    let (_, mut harness) = pack_harness(vec![a_served_pack("one", 10)], 1 << 20);
    let mut client = harness.connect();
    client.send(&ClientMessage::RequestPacks {
        roots: vec![pack_archive::Hash::of(b"x")],
    });
    let report = harness.server.step();
    assert!(
        matches!(&report.left[..], [(_, LeaveReason::Refused(_))]),
        "{:?}",
        report.left
    );
}

#[test]
fn a_replaced_list_is_told_after_the_replaced_package_only_when_it_changed_and_a_pack_being_sent_goes_on()
 {
    use protocol::MAXIMUM_PACK_CHUNK;
    let kept = a_served_pack("kept", MAXIMUM_PACK_CHUNK * 3);
    let kept_root = kept.listing().root();
    let (mut game, mut harness) = pack_harness(vec![kept.clone()], MAXIMUM_PACK_CHUNK);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    client.send(&ClientMessage::RequestPacks {
        roots: vec![kept_root],
    });
    harness.server.step();
    assert_eq!(pack_chunks_in(&client.received()).len(), 1);

    // The package is replaced with a new pack in the list: the list follows the replaced package, and the pack that was being sent goes on.
    let added = a_served_pack("added", 50);
    let added_listing = added.listing().clone();
    game.blocks.register(crystal(), ()).unwrap();
    harness
        .server
        .replace_package(vec![5], &game.registries())
        .unwrap();
    harness
        .server
        .replace_packs(vec![kept.clone(), added], true);
    harness.server.step();
    let told = client.received();
    assert!(
        matches!(told[0], ServerMessage::PackageReplaced { .. }),
        "{told:?}"
    );
    assert!(
        matches!(&told[1], ServerMessage::Packs { listings: list, .. } if list.len() == 2 && list[1] == added_listing),
        "{told:?}"
    );
    assert_eq!(
        pack_chunks_in(&told).len(),
        1,
        "the second piece of the pack it was being sent"
    );

    // The same list again is not told again, and the rest of the pack arrives.
    harness
        .server
        .replace_packs(vec![kept.clone(), a_served_pack("added", 50)], true);
    harness.server.step();
    let told = client.received();
    assert!(
        told.iter()
            .all(|message| !matches!(message, ServerMessage::Packs { .. })),
        "{told:?}"
    );
    assert!(!pack_chunks_in(&told).is_empty(), "the next piece");

    // A list that ends empty is told, so that a client forgets what it was told of.
    harness.server.replace_packs(Vec::new(), true);
    harness.server.step();
    let told = client.received();
    assert!(
        told.iter()
            .any(|message| matches!(message, ServerMessage::Packs { listings: list, .. } if list.is_empty())),
        "{told:?}"
    );
}

#[test]
fn a_client_that_leaves_while_a_pack_is_sent_stops_it_and_the_server_goes_on() {
    use protocol::MAXIMUM_PACK_CHUNK;
    let pack = a_served_pack("big", MAXIMUM_PACK_CHUNK * 4);
    let root = pack.listing().root();
    let (_, mut harness) = pack_harness(vec![pack], MAXIMUM_PACK_CHUNK);
    let mut leaving = harness.connect();
    let mut staying = harness.connect();
    harness.log_in(&mut [&mut leaving, &mut staying]);
    leaving.send(&ClientMessage::RequestPacks { roots: vec![root] });
    staying.send(&ClientMessage::RequestPacks { roots: vec![root] });
    harness.server.step();
    leaving.send(&ClientMessage::Goodbye);
    drop(leaving);
    for _ in 0..8 {
        harness.server.step();
    }
    let told = staying.received();
    let pieces = pack_chunks_in(&told);
    let archive: usize = pieces.iter().map(|piece| piece.2.len()).sum();
    assert!(
        pieces.len() >= 4,
        "every piece of its own pack: {}",
        pieces.len()
    );
    assert!(archive > MAXIMUM_PACK_CHUNK * 4);
}

#[test]
fn a_server_that_runs_packs_it_does_not_replicate_says_its_list_is_not_the_whole_even_when_the_list_is_empty()
 {
    // Nothing to replicate and a pack that is not: the client is told that there is more behind the package than it can be sent.
    let game = Game::new(&ALL_PLUGINS);
    let config = ServerConfig::new(game_id()).with_packs_whole(false);
    let mut harness = Harness::new(&game, game.new_world(), config);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    let told = client.received();
    assert!(
        matches!(&told[..], [
            ServerMessage::Welcome(_),
            ServerMessage::Packs { listings, whole: false },
            ServerMessage::TickCompleted { .. },
        ] if listings.is_empty()),
        "{told:?}"
    );
}

#[test]
fn a_list_that_becomes_the_whole_or_stops_being_it_is_told_though_the_packs_in_it_are_the_same() {
    let pack = a_served_pack("one", 10);
    let (_, mut harness) = pack_harness(vec![pack.clone()], 1 << 20);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    // the same packs, and now something besides them is running
    harness.server.replace_packs(vec![pack.clone()], false);
    harness.server.step();
    let told = client.received();
    assert!(
        told.iter().any(|message| matches!(message, ServerMessage::Packs { whole: false, listings } if listings.len() == 1)),
        "{told:?}"
    );
    // and the same again says nothing
    harness.server.replace_packs(vec![pack.clone()], false);
    harness.server.step();
    assert!(
        client
            .received()
            .iter()
            .all(|message| !matches!(message, ServerMessage::Packs { .. }))
    );
    harness.server.replace_packs(vec![pack], true);
    harness.server.step();
    assert!(
        client
            .received()
            .iter()
            .any(|message| matches!(message, ServerMessage::Packs { whole: true, .. }))
    );
}

// ---- Free regions: what a viewpoint with no body is sent (docs/specs/viewpoints-spec.md, 6.3) ----

/// The bricks of the level's own terrain that `messages` hold the whole contents of, in order.
fn bricks_given(messages: &[ServerMessage]) -> Vec<BrickCoordinate> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::BrickContents {
                grid: GridId::MAIN,
                brick,
                ..
            } => Some(*brick),
            _ => None,
        })
        .collect()
}

/// A harness whose world has an edited brick in each of these places (voxel coordinates).
fn a_world_with_edits_at(places: &[[i128; 3]]) -> (Game, Harness) {
    let game = Game::new(&ALL_PLUGINS);
    let mut world = game.new_world();
    for &place in places {
        game.set_block(&mut world, place, "base_blocks:stone");
    }
    let harness = Harness::new(&game, world, ServerConfig::new(game_id()));
    (game, harness)
}

#[test]
fn a_free_region_is_sent_its_edited_bricks_and_the_edits_made_in_it_afterwards_and_no_one_else_is()
{
    let (game, mut harness) = a_world_with_edits_at(&[[1, 2, 3], [3000, 0, 0]]);
    let marble = block_of(&game, "fancy_blocks:marble");
    let dirt = block_of(&game, "base_blocks:dirt");
    let mut watcher = harness.connect();
    let mut elsewhere = harness.connect();
    let mut builder = harness.connect();
    harness.log_in(&mut [&mut watcher, &mut elsewhere, &mut builder]);
    for client in [&mut watcher, &mut elsewhere, &mut builder] {
        client.received();
    }
    // The body is far from the places that are edited; the free region is round bricks 0 to 3 along x.
    let free = (brick(1, 0, 0), 2);
    watcher.watch_with_free(brick(60, 0, 0), 1, &[free]);
    elsewhere.watch(brick(60, 0, 0), 1);
    harness.server.step();
    let messages = watcher.received();
    let ServerMessage::InterestChanged {
        level: LevelIndex::MAIN,
        region,
        free: told_free,
        assignments,
    } = &messages[0]
    else {
        panic!("{messages:?}");
    };
    assert_eq!(*region, BrickBox::around(brick(60, 0, 0), 1));
    assert_eq!(*told_free, [BrickBox::around(free.0, free.1)]);
    // Only the edited brick in the free region, not the one at 3000 voxels.
    assert_eq!(bricks_given(&messages), [brick(0, 0, 0)]);
    for watched in told_free[0].bricks() {
        assert!(
            assignments.iter().any(|a| a.cube.contains(watched)),
            "{watched} has no assignment"
        );
    }
    assert!(bricks_given(&elsewhere.received()).is_empty());
    builder.received();

    // A first edit in the free region sends the whole brick, a later one the change, as it does in the region of the body.
    builder.place([100, 0, 0], marble);
    harness.server.step();
    let messages = watcher.received();
    assert!(
        matches!(
            &messages[..],
            [
                ServerMessage::BrickContents {
                    grid: GridId::MAIN,
                    brick: edited,
                    ..
                },
                ServerMessage::TickCompleted { .. },
            ] if *edited == brick(3, 0, 0)
        ),
        "{messages:?}"
    );
    builder.place([101, 0, 0], dirt);
    harness.server.step();
    let messages = watcher.received();
    assert!(
        matches!(
            &messages[..],
            [
                ServerMessage::VoxelEdits {
                    grid: GridId::MAIN,
                    brick: edited,
                    ..
                },
                ServerMessage::TickCompleted { .. },
            ] if *edited == brick(3, 0, 0)
        ),
        "{messages:?}"
    );
    // Whoever watches elsewhere is told nothing of either.
    assert!(
        elsewhere
            .received()
            .iter()
            .all(|message| matches!(message, ServerMessage::TickCompleted { .. }))
    );
}

#[test]
fn a_brick_that_is_in_more_than_one_region_is_sent_once_and_its_edits_once() {
    let (game, mut harness) = a_world_with_edits_at(&[[1, 2, 3]]);
    let marble = block_of(&game, "fancy_blocks:marble");
    let mut watcher = harness.connect();
    let mut builder = harness.connect();
    harness.log_in(&mut [&mut watcher, &mut builder]);
    // The body's region and the free one share bricks 0 and 1 along x, and the edited brick (0, 0, 0) is one of them.
    watcher.watch_with_free(BrickCoordinate::ORIGIN, 1, &[(brick(1, 0, 0), 1)]);
    harness.server.step();
    assert_eq!(bricks_given(&watcher.received()), [brick(0, 0, 0)]);
    builder.received();
    builder.place([5, 5, 5], marble);
    harness.server.step();
    let edits = watcher
        .received()
        .into_iter()
        .filter(|message| {
            matches!(
                message,
                ServerMessage::VoxelEdits {
                    grid: GridId::MAIN,
                    ..
                }
            )
        })
        .count();
    assert_eq!(edits, 1);
}

#[test]
fn moving_a_free_region_sends_what_is_new_to_the_client_and_nothing_it_already_has() {
    let (_, mut harness) = a_world_with_edits_at(&[[1, 2, 3], [100, 0, 0], [200, 0, 0]]);
    let mut watcher = harness.connect();
    harness.log_in(&mut [&mut watcher]);
    watcher.watch_with_free(brick(60, 0, 0), 1, &[(brick(1, 0, 0), 1)]);
    harness.server.step();
    assert_eq!(bricks_given(&watcher.received()), [brick(0, 0, 0)]);

    // The free region moves along: it keeps brick 2 and gains bricks 3 to 6, which hold two edited bricks. Brick 0 is left behind and is not mentioned.
    watcher.watch_with_free(brick(60, 0, 0), 1, &[(brick(4, 0, 0), 2)]);
    harness.server.step();
    let messages = watcher.received();
    assert_eq!(
        bricks_given(&messages),
        [brick(3, 0, 0), brick(6, 0, 0)],
        "{messages:?}"
    );

    // And back to where it was: brick 0 is new again.
    watcher.watch_with_free(brick(60, 0, 0), 1, &[(brick(1, 0, 0), 1)]);
    harness.server.step();
    assert_eq!(bricks_given(&watcher.received()), [brick(0, 0, 0)]);

    // The same request again changes nothing.
    watcher.watch_with_free(brick(60, 0, 0), 1, &[(brick(1, 0, 0), 1)]);
    harness.server.step();
    assert!(matches!(
        &watcher.received()[..],
        [ServerMessage::TickCompleted { .. }]
    ));
}

#[test]
fn a_free_region_changes_nothing_in_the_world_and_still_says_which_generator_would_make_it() {
    let (_, mut harness) = default_harness();
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    client.received();
    let flat = harness
        .server
        .world()
        .main()
        .terrain
        .generators()
        .runtime_id(&id("base_terrain:flat_v1"))
        .unwrap();
    let assigned = |harness: &Harness, at: BrickCoordinate| {
        harness.server.world().main().terrain.assigned_generator(at)
    };
    assert_eq!(assigned(&harness, brick(0, 0, 0)), None);

    // The body is far from the origin; the free region is round it.
    client.watch_with_free(brick(60, 0, 0), 0, &[(BrickCoordinate::ORIGIN, 1)]);
    harness.server.step();
    let messages = client.received();
    let ServerMessage::InterestChanged {
        free, assignments, ..
    } = &messages[0]
    else {
        panic!("{messages:?}");
    };
    assert_eq!(free.len(), 1);
    // The body's region is assigned, as it always was; the free region is not.
    assert!(assigned(&harness, brick(60, 0, 0)).is_some());
    assert_eq!(assigned(&harness, brick(0, 0, 0)), None);
    assert_eq!(assigned(&harness, brick(-1, -1, -1)), None);
    // The client is told the generator that the origin would be given, for every brick of the free region, once the body goes there.
    for watched in free[0].bricks() {
        let told = assignments
            .iter()
            .find(|assignment| assignment.cube.contains(watched))
            .unwrap_or_else(|| panic!("{watched} has no assignment"));
        assert_eq!(told.generator, Some(flat.raw()));
    }

    // When the body comes to the place it is given the generator, the one it was told it would have.
    client.watch(BrickCoordinate::ORIGIN, 1);
    harness.server.step();
    assert_eq!(assigned(&harness, brick(0, 0, 0)), Some(flat));
}

#[test]
fn the_free_regions_of_a_client_are_limited_in_number_and_in_bricks() {
    let game = Game::new(&ALL_PLUGINS);
    let mut config = ServerConfig::new(game_id());
    config.maximum_free_regions = 2;
    config.maximum_free_bricks = 27 + 8;
    let mut harness = Harness::new(&game, game.new_world(), config);
    let mut client = harness.connect();
    harness.log_in(&mut [&mut client]);
    // Two regions of 27 and 8 bricks, exactly the most of both.
    client.watch_with_free(
        BrickCoordinate::ORIGIN,
        0,
        &[(brick(10, 0, 0), 1), (brick(30, 0, 0), 0)],
    );
    assert!(harness.server.step().left.is_empty());
    // One region more than it may.
    client.watch_with_free(
        BrickCoordinate::ORIGIN,
        0,
        &[
            (brick(10, 0, 0), 0),
            (brick(30, 0, 0), 0),
            (brick(50, 0, 0), 0),
        ],
    );
    let report = harness.server.step();
    assert!(
        matches!(&report.left[..], [(_, LeaveReason::Refused(reason))] if reason.contains("free regions")),
        "{:?}",
        report.left
    );

    // More bricks than it may, in one region.
    let mut greedy = harness.connect();
    harness.log_in(&mut [&mut greedy]);
    greedy.watch_with_free(BrickCoordinate::ORIGIN, 0, &[(brick(10, 0, 0), 2)]); // 125 bricks
    let report = harness.server.step();
    assert!(
        matches!(&report.left[..], [(_, LeaveReason::Refused(reason))] if reason.contains("bricks")),
        "{:?}",
        report.left
    );
}

#[test]
fn what_reaches_a_place_reaches_the_body_of_a_client_and_not_its_free_regions() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_tick(|tick, world| {
        if tick == Tick::new(5) {
            world.send(
                Audience::Watching(LevelIndex::MAIN, BrickCoordinate::ORIGIN),
                id("test_game:near_origin"),
                vec![3],
            );
        }
    });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let mut body_there = harness.connect();
    let mut free_there = harness.connect();
    harness.log_in(&mut [&mut body_there, &mut free_there]);
    body_there.watch(BrickCoordinate::ORIGIN, 0);
    free_there.watch_with_free(brick(9, 9, 9), 0, &[(BrickCoordinate::ORIGIN, 1)]);
    harness.server.step();
    harness.server.step();
    body_there.received();
    free_there.received();

    harness.server.step();
    let heard = |messages: Vec<ServerMessage>| {
        messages
            .iter()
            .any(|message| matches!(message, ServerMessage::GameMessage { .. }))
    };
    assert!(heard(body_there.received()));
    assert!(!heard(free_there.received()));
}

// ---------------------------------------------------------------------------------------------------------------------
// Nicknames and chat (scripting-spec.md phase 1)
// ---------------------------------------------------------------------------------------------------------------------

impl TestClient {
    fn chat(&mut self, text: &str) {
        self.send(&ClientMessage::Chat {
            text: text.to_owned(),
        });
    }

    /// The nickname the server's welcome gave this client, from what it has received (the welcome must be in it).
    fn welcomed_as(messages: &[ServerMessage]) -> String {
        messages
            .iter()
            .find_map(|message| match message {
                ServerMessage::Welcome(welcome) => Some(welcome.nickname.to_string()),
                _ => None,
            })
            .expect("the welcome is among the messages")
    }
}

/// The lines of chat among `messages`, as (who, what): `None` for the server.
fn chat_lines(messages: &[ServerMessage]) -> Vec<(Option<String>, String)> {
    messages
        .iter()
        .filter_map(|message| match message {
            ServerMessage::Chat { speaker, text } => Some((
                speaker.as_ref().map(|speaker| speaker.nickname.to_string()),
                text.clone(),
            )),
            _ => None,
        })
        .collect()
}

/// A server whose clients are logged in with the welcome read and thrown away, and the first tick's stream too.
fn logged_in(names: &[&str], config: ServerConfig) -> (Harness, Vec<TestClient>) {
    let game = Game::new(&ALL_PLUGINS);
    let mut harness = Harness::new(&game, game.new_world(), config);
    let mut clients: Vec<TestClient> = names
        .iter()
        .map(|name| harness.connect_named(name))
        .collect();
    harness.log_in(&mut clients.iter_mut().collect::<Vec<_>>());
    for client in &mut clients {
        client.received();
    }
    (harness, clients)
}

#[test]
fn a_nickname_that_is_valid_is_welcomed_as_it_is_and_one_that_is_not_is_made_safe() {
    let game = Game::new(&ALL_PLUGINS);
    for (asked, made) in [
        ("Alex", "Alex"),
        ("Alex Smith {>1}", "Alex_Smith___1_"),
        ("", "player"),
        ("/tp 1 2 3", "_tp_1_2_3"),
        (&"x".repeat(60), &"x".repeat(32)),
    ] {
        let mut harness = Harness::new(&game, game.new_world(), ServerConfig::new(game_id()));
        let mut client = harness.connect_named(asked);
        harness.log_in(&mut [&mut client]);
        assert_eq!(
            TestClient::welcomed_as(&client.received()),
            made,
            "asked for {asked:?}"
        );
    }
}

#[test]
fn players_who_ask_for_the_same_name_in_any_case_get_different_names_in_the_order_they_joined() {
    let game = Game::new(&ALL_PLUGINS);
    let mut harness = Harness::new(&game, game.new_world(), ServerConfig::new(game_id()));
    let mut clients: Vec<TestClient> = ["Alex", "alex", "ALEX", "Alex", "Bo"]
        .iter()
        .map(|name| harness.connect_named(name))
        .collect();
    harness.log_in(&mut clients.iter_mut().collect::<Vec<_>>());
    let names: Vec<String> = clients
        .iter_mut()
        .map(|client| TestClient::welcomed_as(&client.received()))
        .collect();
    assert_eq!(names, ["Alex", "alex_2", "ALEX_3", "Alex_4", "Bo"]);
}

#[test]
fn a_name_is_free_again_when_its_player_has_gone() {
    let game = Game::new(&ALL_PLUGINS);
    let mut harness = Harness::new(&game, game.new_world(), ServerConfig::new(game_id()));
    let mut first = harness.connect_named("Alex");
    harness.log_in(&mut [&mut first]);
    first.received();
    first.send(&ClientMessage::Goodbye);
    harness.server.step();
    let mut second = harness.connect_named("Alex");
    harness.log_in(&mut [&mut second]);
    assert_eq!(TestClient::welcomed_as(&second.received()), "Alex");
}

#[test]
fn a_line_of_chat_reaches_every_player_with_who_said_it_the_speaker_included() {
    let (mut harness, mut clients) = logged_in(&["Alex", "Bo", "Cy"], ServerConfig::new(game_id()));
    let key_of_alex = Identity::from_secret([1; 32]).player_key();
    clients[0].chat("hello everyone");
    harness.server.step();
    for client in &mut clients {
        let messages = client.received();
        assert_eq!(
            messages
                .iter()
                .filter_map(|message| match message {
                    ServerMessage::Chat { speaker, text } => Some((speaker.clone(), text.clone())),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [(
                Some(Speaker {
                    key: key_of_alex,
                    nickname: Nickname::parse("Alex").unwrap(),
                }),
                "hello everyone".to_owned()
            )]
        );
        assert!(
            matches!(messages.last(), Some(ServerMessage::TickCompleted { .. })),
            "the chat is part of the tick it was said in"
        );
    }
    // It is said once: not again on the next tick.
    harness.server.step();
    for client in &mut clients {
        assert!(chat_lines(&client.received()).is_empty());
    }
}

#[test]
fn chat_is_told_in_the_order_it_was_sent_and_after_the_games_replies() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new().on_command(|client, _, world| world.reply(client, "ok"));
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let (mut alex, mut bo) = (harness.connect_named("Alex"), harness.connect_named("Bo"));
    harness.log_in(&mut [&mut alex, &mut bo]);
    alex.received();
    bo.received();
    alex.chat("one");
    bo.chat("two");
    alex.command("/anything");
    alex.chat("three");
    harness.server.step();
    let heard = alex.received();
    assert_eq!(
        chat_lines(&heard),
        [
            (Some("Alex".to_owned()), "one".to_owned()),
            (Some("Alex".to_owned()), "three".to_owned()),
            (Some("Bo".to_owned()), "two".to_owned()),
        ],
        "clients are handled in id order, each client's messages in the order it sent them"
    );
    let reply = heard
        .iter()
        .position(|m| matches!(m, ServerMessage::CommandReply { .. }))
        .unwrap();
    let first_chat = heard
        .iter()
        .position(|m| matches!(m, ServerMessage::Chat { .. }))
        .unwrap();
    assert!(reply < first_chat);
}

#[test]
fn the_server_cleans_a_line_of_chat_and_ignores_one_with_nothing_in_it() {
    let (mut harness, mut clients) = logged_in(&["Alex", "Bo"], ServerConfig::new(game_id()));
    clients[0].chat("  tidy\u{7} up\u{0}\n now  ");
    clients[0].chat("   ");
    clients[0].chat("\u{1}\t\r");
    clients[0].chat("");
    harness.server.step();
    assert_eq!(
        chat_lines(&clients[1].received()),
        [(Some("Alex".to_owned()), "tidy up now".to_owned())]
    );
}

#[test]
fn text_with_braces_slashes_and_backslashes_is_chat_as_it_is_and_nothing_runs() {
    let game = Game::new(&ALL_PLUGINS);
    let logic = ScriptedLogic::new();
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let (mut alex, mut bo) = (harness.connect_named("Alex"), harness.connect_named("Bo"));
    harness.log_in(&mut [&mut alex, &mut bo]);
    alex.received();
    bo.received();
    for line in ["/tp 1 2 3", "{>1+1}", "a \\{ b \\\\ c", ".shadows off"] {
        alex.chat(line);
    }
    harness.server.step();
    assert_eq!(
        chat_lines(&bo.received())
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>(),
        ["/tp 1 2 3", "{>1+1}", "a \\{ b \\\\ c", ".shadows off"],
        "the server does not read what a client says in chat (the client decides what is a command)"
    );
    assert!(
        !harness
            .logic_events()
            .iter()
            .any(|event| matches!(event, LogicEvent::Command { .. })),
        "chat is not a command"
    );
}

#[test]
fn a_line_of_chat_that_is_too_long_is_a_protocol_violation() {
    let (mut harness, mut clients) = logged_in(&["Alex"], ServerConfig::new(game_id()));
    let mut writer = binary_codec::ByteWriter::new();
    writer.write_u8(8);
    writer.write_string(&"a".repeat(MAXIMUM_CHAT_LENGTH + 1));
    clients[0].connection.send(writer.into_bytes()).unwrap();
    let report = harness.server.step();
    assert!(
        matches!(report.left.as_slice(), [(_, LeaveReason::Refused(reason))] if reason.contains("too long")),
        "{:?}",
        report.left
    );
}

#[test]
fn chat_is_limited_by_ticks_a_burst_and_then_one_line_every_so_many_ticks() {
    let config = ServerConfig::new(game_id()).with_chat_limit(3, 10);
    let (mut harness, mut clients) = logged_in(&["Alex", "Bo"], config);
    for number in 1..=5 {
        clients[0].chat(&format!("line {number}"));
    }
    harness.server.step();
    let heard = chat_lines(&clients[1].received());
    assert_eq!(
        heard
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>(),
        ["line 1", "line 2", "line 3"],
        "a burst of three"
    );
    let told_off = chat_lines(&clients[0].received());
    assert_eq!(
        told_off.iter().filter(|(who, _)| who.is_none()).count(),
        1,
        "the speaker is told once in a tick, not once for each line dropped: {told_off:?}"
    );
    assert!(
        told_off
            .iter()
            .any(|(who, text)| who.is_none() && text.contains("too fast"))
    );
    // The bucket gives one line back after ten ticks, and not before.
    for _ in 0..8 {
        harness.server.step();
    }
    clients[0].chat("too soon");
    harness.server.step();
    assert!(
        chat_lines(&clients[1].received()).is_empty(),
        "nine ticks after the burst is too soon"
    );
    clients[0].received();
    harness.server.step();
    clients[0].chat("now");
    harness.server.step();
    assert_eq!(
        chat_lines(&clients[1].received()),
        [(Some("Alex".to_owned()), "now".to_owned())]
    );
    // Nobody else was limited by what Alex said.
    clients[1].chat("my line");
    harness.server.step();
    assert!(
        chat_lines(&clients[0].received())
            .iter()
            .any(|(_, text)| text == "my line")
    );
}

#[test]
fn what_the_server_tells_a_player_off_with_goes_to_that_player_only() {
    let config = ServerConfig::new(game_id()).with_chat_limit(1, 100);
    let (mut harness, mut clients) = logged_in(&["Alex", "Bo"], config);
    clients[0].chat("one");
    clients[0].chat("two");
    harness.server.step();
    assert!(
        chat_lines(&clients[1].received())
            .iter()
            .all(|(who, _)| who.is_some())
    );
    assert!(
        chat_lines(&clients[0].received())
            .iter()
            .any(|(who, _)| who.is_none())
    );
}

#[test]
fn a_game_can_read_the_nickname_of_a_client_it_has() {
    let game = Game::new(&ALL_PLUGINS);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let logic = ScriptedLogic::new().on_join({
        let seen = Arc::clone(&seen);
        move |client, world| {
            seen.lock()
                .unwrap()
                .push((client, world.nickname(client).map(|name| name.to_string())));
        }
    });
    let mut harness =
        Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
    let (mut alex, mut other) = (harness.connect_named("Alex"), harness.connect_named("Alex"));
    harness.log_in(&mut [&mut alex, &mut other]);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            (ClientId::new(1), Some("Alex".to_owned())),
            (ClientId::new(2), Some("Alex_2".to_owned()))
        ]
    );
}

// ---- Rails told to clients once (`docs/specs/rail-messages-spec.md`) ----

mod rails {
    use super::*;
    use protocol::{GridContent, GridRail};
    use server::test_support::jump_the_date;
    use world_storage::GridTerrain;
    use world_storage::rail::{Centre, Orbit, Rail, Spin, encode_rail};

    fn a_planets_rail(radius: f64) -> Rail {
        Rail {
            spin: Some(Spin::new([0.0, 1.0, 0.0], 3600.0, 0.5).unwrap()),
            orbit: Some(
                Orbit::new(
                    Centre::Point([1000.0, 0.0, -50.0]),
                    [0.0, 1.0, 0.0],
                    radius,
                    40_000.0,
                    1.0,
                )
                .unwrap(),
            ),
        }
    }

    /// A planet (a ship with terrain) of number `a_ship_id(0)` made at tick 3 and put on `rail`, in a world that puts the rails of every level.
    fn make_planet(world: &mut server::ServerWorld, rail: Rail) {
        world.set_placing_every_level(true);
        let planet = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
        let generator = world
            .data()
            .main()
            .terrain
            .generators()
            .runtime_id(&id("base_terrain:flat_v1"))
            .unwrap();
        world
            .set_grid_terrain(
                planet,
                GridTerrain {
                    generator,
                    extent: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                    mass: 1.0e20,
                    atmosphere_radius: 0.0,
                },
            )
            .unwrap();
        world.set_grid_rail(planet, Some(rail)).unwrap();
    }

    /// What a client was sent of the ships over `ticks` ticks: the rails told, the places sent, and the ships told of.
    #[derive(Default)]
    struct Told {
        rails: Vec<GridRail>,
        poses: Vec<protocol::GridChange>,
        spawned: Vec<protocol::GridState>,
    }

    fn collect(client: &mut TestClient, told: &mut Told) {
        for message in client.received() {
            match message {
                ServerMessage::GridRails(rails) => told.rails.extend(rails),
                ServerMessage::GridsChanged(changes) => told.poses.extend(changes),
                ServerMessage::GridsSpawned(grids) => told.spawned.extend(grids),
                _ => {}
            }
        }
    }

    fn run(config: ServerConfig, rail: Rail, ticks: u64) -> (Told, Harness) {
        let (mut harness, mut client) = ship_harness(config, move |tick, world| {
            if tick.get() == 3 {
                make_planet(world, rail.clone());
            }
        });
        client.watch(BrickCoordinate::ORIGIN, 3);
        let mut told = Told::default();
        for _ in 0..ticks {
            harness.server.step();
            collect(&mut client, &mut told);
        }
        (told, harness)
    }

    #[test]
    fn a_planet_on_a_rail_is_told_once_with_its_rail_and_its_place_and_is_sent_no_place_again() {
        let rail = a_planets_rail(2.0e6);
        let (told, harness) = run(ServerConfig::new(game_id()), rail.clone(), 20);
        assert_eq!(told.spawned.len(), 1);
        assert!(matches!(told.spawned[0].content, GridContent::Generated(_)));
        assert_eq!(told.rails.len(), 1, "told once");
        assert_eq!(told.rails[0].id, a_ship_id(0));
        assert_eq!(told.rails[0].rail, Some(encode_rail(&rail)));
        // The place sent with it is the one the server had it at, when it was told: where the planet was put at the clock of that tick (it moves: this is not where it is now).
        assert_eq!(told.rails[0].pose, told.spawned[0].pose);
        assert!(
            told.rails[0].pose
                != harness
                    .server
                    .world()
                    .grids()
                    .get(a_ship_id(0))
                    .unwrap()
                    .pose
        );
        assert!(told.poses.is_empty(), "no place is sent: {:?}", told.poses);
    }

    #[test]
    fn with_the_rails_not_told_the_places_are_sent_in_every_tick_as_before() {
        let mut config = ServerConfig::new(game_id());
        config.rails_to_clients = false;
        let (told, _) = run(config, a_planets_rail(2.0e6), 20);
        assert!(told.rails.is_empty());
        // (The first tick it is told of is the one that spawned it, with its place; every tick after that its place moved.)
        assert!(told.poses.len() >= 15, "{}", told.poses.len());
    }

    #[test]
    fn a_ship_that_is_no_planet_is_sent_its_place_as_before_though_it_is_on_a_rail() {
        // (A small circle, so that the ship stays in the region the client watches.)
        let rail = Rail {
            spin: None,
            orbit: Some(
                Orbit::new(Centre::Point([0.0; 3]), [0.0, 1.0, 0.0], 30.0, 100.0, 0.0).unwrap(),
            ),
        };
        let (mut harness, mut client) =
            ship_harness(ServerConfig::new(game_id()), move |tick, world| {
                if tick.get() == 3 {
                    world.set_placing_every_level(true);
                    let ship = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                    build(world, ship, &[([1, 1, 1], 4)]);
                    world.set_grid_rail(ship, Some(rail.clone())).unwrap();
                }
            });
        client.watch(BrickCoordinate::ORIGIN, 3);
        let mut told = Told::default();
        for _ in 0..12 {
            harness.server.step();
            collect(&mut client, &mut told);
        }
        assert!(told.rails.is_empty());
        assert!(told.poses.len() >= 6, "{}", told.poses.len());
    }

    /// Runs a world that `act` makes at tick 3, with a client watching, for `ticks` ticks.
    fn run_with(
        ticks: u64,
        act: impl FnMut(Tick, &mut server::ServerWorld) + Send + 'static,
    ) -> Told {
        let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), act);
        client.watch(BrickCoordinate::ORIGIN, 3);
        let mut told = Told::default();
        for _ in 0..ticks {
            harness.server.step();
            collect(&mut client, &mut told);
        }
        told
    }

    #[test]
    fn a_planet_whose_centre_of_mass_is_not_its_origin_is_sent_its_place_as_before() {
        let rail = a_planets_rail(2.0e6);
        let told = run_with(12, move |tick, world| {
            if tick.get() == 3 {
                make_planet(world, rail.clone());
                world
                    .set_grid_mass(a_ship_id(0), 1.0e20, [3.0, 0.0, 0.0])
                    .unwrap();
            }
        });
        assert!(told.rails.is_empty());
        assert!(told.poses.len() >= 6, "{}", told.poses.len());
    }

    #[test]
    fn a_planet_that_is_coupled_to_a_ship_is_sent_its_place_as_before() {
        // A group of ships has one rail, on its anchor, and its members are put by the group's place: a client could not work a member's place out from a rail alone.
        let rail = a_planets_rail(2.0e6);
        let told = run_with(12, move |tick, world| {
            if tick.get() == 3 {
                make_planet(world, rail.clone());
                let other = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
                world.set_ships_coupled(a_ship_id(0), other, true);
            }
        });
        assert!(told.rails.is_empty());
        assert!(
            told.poses.iter().any(|change| change.id == a_ship_id(0)),
            "the planet's place is sent"
        );
    }

    #[test]
    fn a_planet_in_a_level_whose_rails_are_not_put_this_tick_is_sent_its_place_as_before() {
        // Nothing is in the level and the world is not told to put every level: its rails are not put, so a place that a client worked out from the rail would not be the world's.
        let rail = a_planets_rail(2.0e6);
        let told = run_with(12, move |tick, world| {
            if tick.get() == 3 {
                make_planet(world, rail.clone());
                world.set_placing_every_level(false);
            }
        });
        assert!(told.rails.is_empty());
    }

    #[test]
    fn a_moon_is_told_by_its_rail_only_when_what_it_goes_round_is() {
        let planet_rail = a_planets_rail(2.0e6);
        let moon_rail = |parent: GridId| Rail {
            spin: None,
            orbit: Some(
                Orbit::new(Centre::Grid(parent), [0.0, 1.0, 0.0], 3.0e5, 900.0, 0.0).unwrap(),
            ),
        };
        let make_moon = |world: &mut server::ServerWorld, rail: Rail| {
            let moon = world.create_grid(LevelIndex::MAIN, ship_pose(0)).unwrap();
            let generator = world
                .data()
                .main()
                .terrain
                .generators()
                .runtime_id(&id("base_terrain:flat_v1"))
                .unwrap();
            world
                .set_grid_terrain(
                    moon,
                    GridTerrain {
                        generator,
                        extent: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                        mass: 1.0e18,
                        atmosphere_radius: 0.0,
                    },
                )
                .unwrap();
            world.set_grid_rail(moon, Some(rail)).unwrap();
        };
        // With the planet on a rail: both are told, the planet first.
        let told = run_with(10, {
            let (planet_rail, moon_rail) = (planet_rail.clone(), moon_rail(a_ship_id(0)));
            move |tick, world| {
                if tick.get() == 3 {
                    make_planet(world, planet_rail.clone());
                    make_moon(world, moon_rail.clone());
                }
            }
        });
        let ids: Vec<GridId> = told.rails.iter().map(|entry| entry.id).collect();
        assert_eq!(ids, vec![a_ship_id(0), a_ship_id(1)]);
        assert!(told.poses.is_empty(), "{:?}", told.poses);
        // With the planet on no rail (a planet that stays where it is): the moon is sent its place, since a client could not place it.
        let told = run_with(10, {
            let moon_rail = moon_rail(a_ship_id(0));
            move |tick, world| {
                if tick.get() == 3 {
                    make_planet(world, a_planets_rail(2.0e6));
                    make_moon(world, moon_rail.clone());
                    world.set_grid_rail(a_ship_id(0), None).unwrap();
                }
            }
        });
        assert!(told.rails.is_empty(), "{:?}", told.rails.len());
        assert!(
            told.poses.iter().any(|change| change.id == a_ship_id(1)),
            "the moon's place is sent"
        );
    }

    #[test]
    fn a_changed_rail_is_told_again_and_a_rail_taken_away_says_the_server_poses_the_planet_again() {
        let first = a_planets_rail(2.0e6);
        let second = a_planets_rail(3.0e6);
        let (mut harness, mut client) = ship_harness(ServerConfig::new(game_id()), {
            let (first, second) = (first.clone(), second.clone());
            move |tick, world| match tick.get() {
                3 => make_planet(world, first.clone()),
                8 => world
                    .set_grid_rail(a_ship_id(0), Some(second.clone()))
                    .unwrap(),
                13 => world.set_grid_rail(a_ship_id(0), None).unwrap(),
                _ => {}
            }
        });
        client.watch(BrickCoordinate::ORIGIN, 3);
        let mut told = Told::default();
        for _ in 0..16 {
            harness.server.step();
            collect(&mut client, &mut told);
        }
        let rails: Vec<Option<Vec<u8>>> =
            told.rails.iter().map(|entry| entry.rail.clone()).collect();
        assert_eq!(
            rails,
            vec![Some(encode_rail(&first)), Some(encode_rail(&second)), None]
        );
        // After it is taken off its rail the planet stays where it was and no place is sent for it.
        assert!(told.poses.is_empty(), "{:?}", told.poses);
    }

    #[test]
    fn the_clock_of_the_world_is_told_only_when_it_does_not_go_a_tick_a_tick() {
        let (mut harness, mut client) =
            ship_harness(ServerConfig::new(game_id()), |tick, world| {
                if tick.get() == 6 {
                    jump_the_date(world, 1_000);
                }
                if tick.get() == 8 {
                    jump_the_date(world, 5);
                }
            });
        let mut sets = Vec::new();
        for tick in 3..=10u64 {
            harness.server.step();
            let messages = client.received();
            let expected_date = harness.server.world().sky_date();
            let set: Vec<i64> = messages
                .iter()
                .filter_map(|message| match message {
                    ServerMessage::SkyDateSet { sky_date } => Some(*sky_date),
                    _ => None,
                })
                .collect();
            if !set.is_empty() {
                assert_eq!(set, vec![expected_date], "tick {tick}");
                // The first message of the tick.
                assert!(matches!(messages[0], ServerMessage::SkyDateSet { .. }));
            }
            sets.push((tick, set.len()));
        }
        let ticks_told: Vec<u64> = sets
            .iter()
            .filter(|(_, count)| *count > 0)
            .map(|(tick, _)| *tick)
            .collect();
        assert_eq!(ticks_told, vec![6, 8]);
    }

    #[test]
    fn the_rate_of_time_is_told_when_it_changes_and_the_date_that_follows_it_is_not_told() {
        let (mut harness, mut client) =
            ship_harness(ServerConfig::new(game_id()), |tick, world| {
                match tick.get() {
                    5 => world.set_time_rate(10),
                    9 => world.set_time_rate(1),
                    12 => world.set_time_rate(0),
                    _ => {}
                }
            });
        let mut rates = Vec::new();
        for tick in 3..=15u64 {
            harness.server.step();
            let messages = client.received();
            assert!(
                !messages
                    .iter()
                    .any(|message| matches!(message, ServerMessage::SkyDateSet { .. })),
                "tick {tick}: the date goes by the rate, and is not told"
            );
            for message in &messages {
                if let ServerMessage::TimeRateSet { rate } = message {
                    // The first message of the tick.
                    assert!(matches!(messages[0], ServerMessage::TimeRateSet { .. }));
                    rates.push((tick, *rate));
                }
            }
        }
        // A rate set in a tick takes hold at the start of the next.
        assert_eq!(rates, vec![(6, 10), (10, 1), (13, 0)]);
        // And the world's sky date is where the rates took it: 3 ticks at 1 (to tick 5), 4 at 10, 3 at 1, then nothing.
        assert_eq!(harness.server.time_rate_in_force(), 0);
    }

    #[test]
    fn everyone_is_told_when_a_free_ship_holds_a_time_warp_back_and_when_it_lets_go() {
        let (mut harness, mut client) =
            ship_harness(ServerConfig::new(game_id()), |tick, world| {
                match tick.get() {
                    3 => {
                        make_planet(world, a_planets_rail(2.0e6));
                        // A free ship that nothing carries: the second grid of the world.
                        world.create_grid(LevelIndex::MAIN, ship_pose(40)).unwrap();
                        world.set_time_rate(1_000);
                    }
                    10 => world.set_grid_held(a_ship_id(1), true).unwrap(),
                    14 => world.set_time_rate(1),
                    _ => {}
                }
            });
        let mut said = Vec::new();
        for tick in 3..=18u64 {
            harness.server.step();
            for message in client.received() {
                if let ServerMessage::Chat {
                    speaker: None,
                    text,
                } = message
                {
                    said.push((tick, text));
                }
            }
        }
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0].0, 4);
        assert!(
            said[0].1.contains("held at the pace of play")
                && said[0].1.contains("is free in space"),
            "{said:?}"
        );
        assert_eq!(said[1].0, 11);
        assert_eq!(said[1].1, "the time warp goes at 1000 again");
        assert_eq!(harness.server.time_rate_in_force(), 1);
    }

    #[test]
    fn a_client_that_joins_during_a_time_warp_is_told_the_rate_right_after_the_welcome() {
        let game = Game::new(&ALL_PLUGINS);
        let logic = ScriptedLogic::new().on_tick(|tick, world| {
            if tick.get() == 2 {
                world.set_time_rate(1_000);
            }
        });
        let mut harness =
            Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
        for _ in 0..5 {
            harness.server.step();
        }
        let mut client = harness.connect();
        client.hello();
        harness.server.step();
        client.prove();
        harness.server.step();
        let messages = client.received();
        let welcome = messages
            .iter()
            .position(|message| matches!(message, ServerMessage::Welcome(_)))
            .expect("welcomed");
        assert_eq!(
            messages[welcome + 1],
            ServerMessage::TimeRateSet { rate: 1_000 }
        );
        // Nothing more of it, and the date it is welcomed with is the date of the end of the last tick.
        assert_eq!(
            messages
                .iter()
                .filter(|message| matches!(message, ServerMessage::TimeRateSet { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn a_client_that_joins_in_the_tick_of_a_jump_is_welcomed_with_the_clock_before_it_and_told_the_jump()
     {
        let game = Game::new(&ALL_PLUGINS);
        let jump = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let logic = ScriptedLogic::new().on_tick({
            let jump = Arc::clone(&jump);
            move |_, world| {
                if jump.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    jump_the_date(world, 1_000);
                }
            }
        });
        let mut harness =
            Harness::with_logic(&game, game.new_world(), ServerConfig::new(game_id()), logic);
        let mut client = harness.connect();
        client.hello();
        harness.server.step();
        client.prove();
        // The clock at the end of the tick before the one that welcomes the client, and then the tick of the jump.
        let before = harness.server.world().sky_date();
        jump.store(true, std::sync::atomic::Ordering::SeqCst);
        harness.server.step();
        let messages = client.received();
        let welcome = messages
            .iter()
            .find_map(|message| match message {
                ServerMessage::Welcome(welcome) => Some(welcome),
                _ => None,
            })
            .expect("welcomed");
        assert_eq!(welcome.sky_date, before);
        let set: Vec<i64> = messages
            .iter()
            .filter_map(|message| match message {
                ServerMessage::SkyDateSet { sky_date } => Some(*sky_date),
                _ => None,
            })
            .collect();
        assert_eq!(set, vec![before + 1 + 1_000]);
        // And the tick after it goes on from there with nothing said.
        harness.server.step();
        assert!(
            !client
                .received()
                .iter()
                .any(|message| matches!(message, ServerMessage::SkyDateSet { .. }))
        );
    }
}
