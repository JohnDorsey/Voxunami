//! Playing over real TCP connections: a dedicated server, a hosted game, remote players.

mod common;

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use common::{Player, PlayerExt, VIEW_RADIUS, above_ground, ground_height};
use game_shell::GameContent;
use game_shell::Identity;
use game_shell::files::{open_recording, open_world, record_connection, save_world};
use game_shell::host::{HostSettings, ServerConsole, ServerThread};
use game_shell::options::ServeOptions;
use game_shell::serve::{serve_until, serve_with_console};
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use protocol::{ClientMessage, ServerMessage};
use transport::Connection;
use transport::tcp::{TcpConnection, TcpServerListener};
use voxel_space::{BrickBox, BrickCoordinate, LevelIndex};
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::{Cave, break_block};

const SEED: u64 = 2024;

fn scratch_directory(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("voxunami_cave_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

/// A world file with the overworld alone in it, at `path`: the tests that join the overworld start a server from it, because a new world is space with a planet in
/// it.
fn write_an_overworld(path: &Path) {
    let content = CaveContent::new();
    let mut world = content.new_overworld_world(SEED);
    save_world(&content, &mut world, path).unwrap();
}

/// A dedicated server on a free local port, running until dropped.
struct DedicatedServer {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Result<(), String>>>,
}

impl DedicatedServer {
    fn start(world_file: Option<PathBuf>, autosave_seconds: f32) -> Self {
        Self::start_with_packs(world_file, autosave_seconds, None)
    }

    fn start_with_packs(
        world_file: Option<PathBuf>,
        autosave_seconds: f32,
        packs: Option<PathBuf>,
    ) -> Self {
        let listener = TcpServerListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_address().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let options = ServeOptions {
            listen: address.to_string(),
            seed: SEED,
            world_file,
            without_private_file: false,
            material_seed: None,
            packs,
            watch: false,
            autosave_seconds,
            view_radius: VIEW_RADIUS,
            ships: server::ShipSettings::default(),
            roots_file: None,
            ops_file: None,
            rules_file: None,
            root_keys: Vec::new(),
        };
        let thread = std::thread::spawn(move || serve_until::<Cave>(&options, listener, &stopping));
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }

    fn connect(&self) -> Box<dyn Connection> {
        Box::new(TcpConnection::connect(self.address, Duration::from_secs(5)).unwrap())
    }

    fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap().unwrap();
    }
}

impl Drop for DedicatedServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How many players have joined servers in this file's tests: each is an identity of its own.
static JOINED: AtomicU8 = AtomicU8::new(0);

fn join(connection: Box<dyn Connection>, position: [f64; 3]) -> Player {
    let start = camera_at(position, 0.0, 0.0);
    let identity = Identity::from_secret([JOINED.fetch_add(1, Ordering::Relaxed); 32]);
    Session::<_, Cave>::connect(
        connection,
        &identity,
        "player",
        Mode::Playing,
        VIEW_RADIUS,
        start,
        || {
            std::thread::sleep(Duration::from_millis(1));
        },
    )
    .unwrap()
}

/// Lets the player take in what the server sends until their view is quiet.
fn settle(player: &mut Player) {
    player.send_pose();
    player
        .settle(|| std::thread::sleep(Duration::from_millis(5)))
        .unwrap();
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn players_on_a_dedicated_server_see_each_others_edits_and_positions() {
    let directory = scratch_directory("together");
    let path = directory.join("world.voxunami");
    write_an_overworld(&path);
    let server = DedicatedServer::start(Some(path), 60.0);
    let mut breaker = join(server.connect(), [16.5, 110.0, 16.5]);
    let mut watcher = join(server.connect(), [20.5, 110.0, 20.5]);
    settle(&mut breaker);
    settle(&mut watcher);
    breaker.camera = above_ground(&breaker, 16, 16, 3.0);
    breaker.teleport_to_camera();
    settle(&mut breaker);
    settle(&mut watcher);

    let hit = breaker.target().expect("the ground is within reach");
    assert_eq!(hit.voxel.y(), ground_height(&breaker, 16, 16));
    break_block(&mut breaker);
    wait_until("the other player to see the block go", || {
        let _ = breaker.advance();
        let _ = watcher.advance();
        let _ = watcher.update_view();
        watcher.mesher().is_opaque_at(hit.voxel) == Some(false)
    });

    // Each sees where the other is.
    wait_until("both players' positions", || {
        let _ = watcher.advance();
        watcher.players().len() == 2
    });
    drop(breaker);
    wait_until("the departure to be noticed", || {
        let _ = watcher.advance();
        watcher.players().len() == 1
    });
    server.stop();
}

#[test]
fn a_dedicated_server_saves_its_world_while_running_and_when_stopped() {
    let directory = scratch_directory("serve");
    let path = directory.join("world.voxunami");
    write_an_overworld(&path);
    let server = DedicatedServer::start(Some(path.clone()), 0.3);
    let mut player = join(server.connect(), [16.5, 110.0, 16.5]);
    settle(&mut player);
    player.camera = above_ground(&player, 16, 16, 3.0);
    player.teleport_to_camera();
    settle(&mut player);
    let hit = player.target().unwrap();
    break_block(&mut player);

    // The autosave writes a world holding the edit without anyone stopping the server.
    let mut content = CaveContent::new();
    wait_until("an autosave with the edit", || {
        let _ = player.advance();
        path.exists()
            && open_world(&mut content, Some(&path), 0).is_ok_and(|world| {
                world.main().overrides.brick_count() == 1
                    && world
                        .main()
                        .overrides
                        .get(content.block_channel(), hit.voxel)
                        == content.blocks.air
            })
    });
    drop(player);
    server.stop();

    let world = open_world(&mut content, Some(&path), 0).unwrap();
    assert_eq!(world.world_seed, SEED);
    assert_eq!(
        world
            .main()
            .overrides
            .get(content.block_channel(), hit.voxel),
        content.blocks.air
    );
    assert!(
        !path.with_extension("voxunami.saving").exists(),
        "no temporary file is left behind"
    );
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_hosted_game_has_the_local_player_and_network_players_in_one_world() {
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let listener = TcpServerListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_address().unwrap();
    let mut settings = HostSettings::local(VIEW_RADIUS);
    settings.network = Some(Box::new(listener));
    let host = ServerThread::<Cave>::start(content, world, settings).unwrap();

    let mut local = join(Box::new(host.connect().unwrap()), [16.5, 110.0, 16.5]);
    let mut remote = join(
        Box::new(TcpConnection::connect(address, Duration::from_secs(5)).unwrap()),
        [20.5, 110.0, 20.5],
    );
    settle(&mut local);
    settle(&mut remote);
    local.camera = above_ground(&local, 16, 16, 3.0);
    local.teleport_to_camera();
    settle(&mut local);
    let hit = local.target().unwrap();
    break_block(&mut local);
    wait_until("the remote player to see the local player's edit", || {
        let _ = local.advance();
        let _ = remote.advance();
        let _ = remote.update_view();
        remote.mesher().is_opaque_at(hit.voxel) == Some(false)
    });
    wait_until("each to see the other", || {
        let _ = local.advance();
        let _ = remote.advance();
        local.players().len() == 2 && remote.players().len() == 2
    });
    drop(local);
    drop(remote);
    let (world, _) = host.stop().unwrap();
    assert_eq!(world.main().overrides.brick_count(), 1);
}

#[test]
fn a_recording_made_over_the_network_replays_the_same_view() {
    let directory = scratch_directory("recorded");
    let path = directory.join("remote.voxreplay");
    let world_path = directory.join("world.voxunami");
    write_an_overworld(&world_path);
    let server = DedicatedServer::start(Some(world_path), 60.0);
    let mut player = join(
        record_connection(
            TcpConnection::connect(server.address, Duration::from_secs(5)).unwrap(),
            &path,
        )
        .unwrap(),
        [16.5, 110.0, 16.5],
    );
    settle(&mut player);
    player.camera = above_ground(&player, 16, 16, 3.0);
    player.teleport_to_camera();
    settle(&mut player);
    let hit = player.target().unwrap();
    break_block(&mut player);
    wait_until("the edit to arrive", || {
        let _ = player.advance();
        let _ = player.update_view();
        player.mesher().is_opaque_at(hit.voxel) == Some(false)
    });
    settle(&mut player);
    player.advance().unwrap();
    let live_summary = player.client().world().summary();
    let live_camera = player.camera;
    drop(player);
    server.stop();

    let connection: Box<dyn Connection> = Box::new(open_recording(&path).unwrap());
    let mut replay = Session::<_, Cave>::connect(
        connection,
        &Identity::generate(),
        "player",
        Mode::Replaying,
        VIEW_RADIUS,
        camera_at([0.0; 3], 0.0, 0.0),
        || {},
    )
    .unwrap();
    while replay.advance_one_tick().is_ok() {}
    replay.settle(|| {}).unwrap();
    assert_eq!(replay.client().world().summary(), live_summary);
    assert_eq!(replay.camera.position, live_camera.position);
    assert_eq!(replay.mesher().is_opaque_at(hit.voxel), Some(false));
    std::fs::remove_dir_all(&directory).unwrap();
}

#[test]
fn a_connection_that_speaks_nonsense_is_dropped_without_disturbing_anyone_else() {
    let server = DedicatedServer::start(None, 60.0);
    let mut player = join(server.connect(), [16.5, 110.0, 16.5]);
    settle(&mut player);

    // Not even a frame: random bytes with an absurd length.
    let mut vandal = TcpStream::connect(server.address).unwrap();
    vandal.write_all(&[0xFF; 64]).unwrap();
    // A well-framed message that is not the protocol.
    let mut confused = TcpStream::connect(server.address).unwrap();
    let junk = [1u8, 2, 3];
    confused
        .write_all(&(junk.len() as u32).to_le_bytes())
        .unwrap();
    confused.write_all(&junk).unwrap();
    // Silence: connects and says nothing for a good while.
    let _silent = TcpStream::connect(server.address).unwrap();

    std::thread::sleep(Duration::from_millis(300));
    settle(&mut player);
    assert!(
        player.client().world().tick().get() > 5,
        "the server carried on"
    );
    let mut late = join(server.connect(), [30.5, 110.0, 30.5]);
    settle(&mut late);
    assert!(late.mesher().loaded_brick_count() > 0);
    server.stop();
}

#[test]
fn joining_a_server_that_is_not_there_is_an_error_not_a_hang() {
    // Port 1 is never handed out as a source port, so nothing listens there and the connect cannot reach itself (a dropped listener's port can be: see docs/test-flakes.md).
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], 1));
    let started = Instant::now();
    assert!(TcpConnection::connect(address, Duration::from_secs(3)).is_err());
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_player_who_asks_to_watch_more_than_the_server_allows_is_refused_with_a_reason() {
    let server = DedicatedServer::start(None, 60.0);
    let mut connection = server.connect();
    let identity = Identity::from_secret([200; 32]);
    let game = voxunami_cave::game_id();
    connection
        .send(identity.hello(&game, "player").encode())
        .unwrap();
    let challenge = loop {
        if let Some(frame) = connection.receive().unwrap() {
            break frame;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let proof = identity
        .answer(&game, &challenge)
        .expect("the server answers a hello with a challenge");
    connection.send(proof.encode()).unwrap();
    connection
        .send(
            ClientMessage::SetInterest {
                level: LevelIndex::MAIN,
                region: BrickBox::around(BrickCoordinate::ORIGIN, 40),
                free: Vec::new(),
            }
            .encode(),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let reason = loop {
        match connection.receive() {
            Ok(Some(frame)) => {
                if let ServerMessage::Disconnected { reason } =
                    ServerMessage::decode(&frame).unwrap()
                {
                    break reason;
                }
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => panic!("the connection closed without saying why"),
        }
        assert!(Instant::now() < deadline, "no answer");
    };
    assert!(reason.contains("limit"), "{reason}");
    server.stop();
}

#[test]
fn a_player_over_the_network_goes_to_another_level_with_a_command_and_changes_only_that_level() {
    let content = CaveContent::new();
    let mut world = content.new_overworld_world(SEED);
    let cellar = world
        .add_level(
            "voxunami_cave:cellar".parse().unwrap(),
            content.new_overworld_world(SEED).into_main(),
        )
        .unwrap();
    let listener = TcpServerListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_address().unwrap();
    let mut settings = HostSettings::local(VIEW_RADIUS);
    settings.network = Some(Box::new(listener));
    let host = ServerThread::<Cave>::start(content, world, settings).unwrap();

    let mut remote = join(
        Box::new(TcpConnection::connect(address, Duration::from_secs(5)).unwrap()),
        [16.5, 110.0, 16.5],
    );
    settle(&mut remote);
    remote.send_command("/level go cellar");
    wait_until("the move to the cellar", || {
        let _ = remote.advance();
        let _ = remote.update_view();
        remote.level() == cellar
            && remote.client().world().watched().map(|(level, _)| level) == Some(cellar)
    });
    assert_eq!(
        remote.take_command_replies(),
        ["you are now in voxunami_cave:cellar"]
    );
    settle(&mut remote);
    remote.camera = above_ground(&remote, 16, 16, 3.0);
    remote.teleport_to_camera();
    settle(&mut remote);
    let hit = remote.target().expect("the ground is within reach");
    break_block(&mut remote);
    wait_until("the edit to come back", || {
        let _ = remote.advance();
        let _ = remote.update_view();
        remote.mesher().is_opaque_at(hit.voxel) == Some(false)
    });
    drop(remote);
    let (world, _) = host.stop().unwrap();
    assert_eq!(world.main().overrides.brick_count(), 0);
    assert_eq!(world.level(cellar).unwrap().overrides.brick_count(), 1);
}

#[test]
fn a_dedicated_server_started_with_packs_gives_every_player_the_packs_blocks() {
    let packs = scratch_directory("packs");
    let pack = packs.join("my_pack");
    std::fs::create_dir_all(pack.join("blocks")).unwrap();
    std::fs::write(
        pack.join("pack.json"),
        r#"{ "id": "my_pack", "depends_on": ["base_blocks"] }"#,
    )
    .unwrap();
    std::fs::write(
        pack.join("blocks").join("marble.json"),
        r#"{ "color": [0.9, 0.9, 0.95] }"#,
    )
    .unwrap();

    let server = DedicatedServer::start_with_packs(None, 60.0, Some(packs.clone()));
    let mut player = join(server.connect(), [16.5, 110.0, 16.5]);
    settle(&mut player);
    // This program's own copy of Cave has never heard of marble; the server's package is what draws it.
    let marble = player.content().registries()[0]
        .1
        .raw_id_of(&"my_pack:marble".parse().unwrap())
        .expect("the player knows the block by name");
    assert_eq!(player.block_table().color(marble), [0.9, 0.9, 0.95]);
    server.stop();
    std::fs::remove_dir_all(&packs).unwrap();
}

#[test]
fn a_dedicated_server_does_not_start_when_its_packs_have_problems() {
    let packs = scratch_directory("bad_packs");
    std::fs::create_dir_all(packs.join("my_pack")).unwrap();
    std::fs::write(
        packs.join("my_pack").join("pack.json"),
        r#"{ "id": "other" }"#,
    )
    .unwrap();
    // Already told to stop: if the server did start, it would stop at once and this would fail, not hang.
    let listener = TcpServerListener::bind("127.0.0.1:0").unwrap();
    let options = ServeOptions {
        listen: "127.0.0.1:0".to_owned(),
        seed: SEED,
        world_file: None,
        without_private_file: false,
        material_seed: None,
        packs: Some(packs.clone()),
        watch: false,
        autosave_seconds: 60.0,
        view_radius: VIEW_RADIUS,
        ships: server::ShipSettings::default(),
        roots_file: None,
        ops_file: None,
        rules_file: None,
        root_keys: Vec::new(),
    };
    let error = serve_until::<Cave>(&options, listener, &AtomicBool::new(true)).unwrap_err();
    assert!(
        error.contains(
            "my_pack/pack.json: /id: the folder is called \"my_pack\" but pack.json says \"other\""
        ) && error.contains("nothing was loaded"),
        "{error}"
    );
    std::fs::remove_dir_all(&packs).unwrap();
}

/// A player who is this install, joined over `connection`.
fn join_as(connection: Box<dyn Connection>, identity: &Identity) -> Player {
    let mut player = Session::<_, Cave>::connect(
        connection,
        identity,
        "player",
        Mode::Playing,
        VIEW_RADIUS,
        camera_at([16.5, 110.0, 16.5], 0.0, 0.0),
        || std::thread::sleep(Duration::from_millis(1)),
    )
    .unwrap();
    settle(&mut player);
    player.take_command_replies();
    player
}

/// What the server answers a command with, waited for.
fn answer(player: &mut Player, command: &str) -> Vec<String> {
    player.send_command(command);
    let mut replies = Vec::new();
    wait_until("the answer to a command", || {
        let _ = player.advance();
        replies.extend(player.take_command_replies());
        !replies.is_empty()
    });
    replies
}

#[test]
fn a_dedicated_server_makes_root_of_the_keys_it_is_told_of_and_has_a_console() {
    let owner = Identity::from_secret([201; 32]);
    let listener = TcpServerListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_address().unwrap();
    let folder = scratch_directory("dedicated_ops");
    let op_list = folder.join("ops");
    let rule_file = folder.join("who_may_what");
    std::fs::write(&rule_file, "deny everyone voxunami_cave:fly\n").unwrap();
    let options = ServeOptions {
        listen: address.to_string(),
        seed: SEED,
        world_file: None,
        packs: None,
        watch: false,
        without_private_file: false,
        material_seed: None,
        autosave_seconds: 60.0,
        view_radius: VIEW_RADIUS,
        ships: server::ShipSettings::default(),
        roots_file: None,
        ops_file: Some(op_list.clone()),
        rules_file: Some(rule_file.clone()),
        root_keys: vec![owner.player_key()],
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&stop);
    let (handed, consoles) = std::sync::mpsc::channel::<ServerConsole>();
    let thread = std::thread::spawn(move || {
        serve_with_console::<Cave>(&options, listener, &stopping, |console| {
            handed.send(console).unwrap();
        })
    });
    let console = consoles
        .recv_timeout(Duration::from_secs(60))
        .expect("the server hands its console over");
    let connect = || -> Box<dyn Connection> {
        Box::new(TcpConnection::connect(address, Duration::from_secs(5)).unwrap())
    };
    let mut root = join_as(connect(), &owner);
    let mut other = join_as(connect(), &Identity::from_secret([202; 32]));
    assert_eq!(
        answer(&mut root, "/gamemode"),
        ["this world is in creative mode"]
    );
    assert_eq!(
        answer(&mut other, "/gamemode"),
        ["you may not use /gamemode: it is for ops"]
    );
    let key = Identity::from_secret([202; 32]).player_key();
    let said = console.run(&format!("perm group add op {key}")).unwrap();
    assert!(said[0].ends_with(" is now an op"), "{said:?}");
    // what the console did reaches the player with a tick of its own
    let mut told = Vec::new();
    wait_until("the word that they are an op", || {
        let _ = other.advance();
        told.extend(other.take_command_replies());
        !told.is_empty()
    });
    assert_eq!(told, ["you are now an op"]);
    assert_eq!(
        answer(&mut other, "/gamemode"),
        ["this world is in creative mode"]
    );
    // written at once, in the file that was named
    let written = std::fs::read_to_string(&op_list).unwrap();
    assert!(written.contains(&key.to_string()), "{written}");
    // the rules of the file that was named are the server's, and are written back to it with their log beside it
    assert_eq!(
        answer(&mut other, "/fly"),
        ["you may not use /fly: a rule denies it to everyone"]
    );
    let said = console.run("perm revoke everyone fly").unwrap();
    assert!(said[0].starts_with("taken back from everyone"), "{said:?}");
    let written = std::fs::read_to_string(&rule_file).unwrap();
    assert!(!written.contains("voxunami_cave:fly"), "{written}");
    let log = std::fs::read_to_string(folder.join("who_may_what.log")).unwrap();
    assert!(log.contains("\tconsole\ttaken back from everyone"), "{log}");
    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap().unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_hosted_game_makes_root_of_the_player_who_hosts_it_and_of_nobody_who_joins() {
    let hosting = Identity::from_secret([203; 32]);
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let listener = TcpServerListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_address().unwrap();
    let mut settings = HostSettings::of_the_player(VIEW_RADIUS, hosting.player_key());
    settings.network = Some(Box::new(listener));
    let host = ServerThread::<Cave>::start(content, world, settings).unwrap();
    let mut at_home = join_as(Box::new(host.connect().unwrap()), &hosting);
    let mut remote = join_as(
        Box::new(TcpConnection::connect(address, Duration::from_secs(5)).unwrap()),
        &Identity::from_secret([204; 32]),
    );
    assert_eq!(
        answer(&mut at_home, "/gamemode"),
        ["this world is in creative mode"]
    );
    assert_eq!(
        answer(&mut remote, "/gamemode"),
        ["you may not use /gamemode: it is for ops"]
    );
    drop(at_home);
    drop(remote);
    host.stop().unwrap();
}

#[test]
fn the_ops_of_a_world_are_in_a_list_beside_its_file_and_are_there_at_the_next_start() {
    let folder = scratch_directory("ops_beside");
    let hosting = Identity::from_secret([205; 32]);
    let guest = Identity::from_secret([206; 32]);
    let settings_for = |world_file: PathBuf| {
        let mut settings = HostSettings::of_the_player(VIEW_RADIUS, hosting.player_key());
        settings
            .keep_world_and_lists(Some(world_file), None, None)
            .map(|()| settings)
    };
    let start = |world_file: PathBuf| {
        let content = CaveContent::new();
        let world = content.new_overworld_world(SEED);
        ServerThread::<Cave>::start(content, world, settings_for(world_file).unwrap()).unwrap()
    };
    let join =
        |host: &ServerThread<Cave>, who: &Identity| join_as(Box::new(host.connect().unwrap()), who);
    const REFUSED: &str = "you may not use /gamemode: it is for ops";
    const ALLOWED: &str = "this world is in creative mode";

    let host = start(folder.join("world.vox"));
    let mut at_home = join(&host, &hosting);
    let mut visitor = join(&host, &guest);
    assert_eq!(answer(&mut visitor, "/gamemode"), [REFUSED]);
    let added = answer(
        &mut at_home,
        &format!("/perm group add op {}", guest.player_key()),
    );
    assert!(added[0].ends_with(" is now an op"), "{added:?}");
    drop((at_home, visitor));
    host.stop().unwrap();
    let list = std::fs::read_to_string(folder.join("world.vox.ops")).unwrap();
    assert!(list.contains(&guest.player_key().to_string()), "{list}");

    // the next start of this world has them; a world with no list beside it has none
    for (world_file, answered) in [("world.vox", ALLOWED), ("elsewhere.vox", REFUSED)] {
        let host = start(folder.join(world_file));
        let mut visitor = join(&host, &guest);
        // (a player told that they are an op as they join says so first)
        let replies = answer(&mut visitor, "/gamemode");
        assert_eq!(replies, [answered], "{world_file}");
        drop(visitor);
        host.stop().unwrap();
    }

    // a list that cannot be read whole stops the start
    std::fs::write(folder.join("world.vox.ops"), "not a key\n").unwrap();
    let error = settings_for(folder.join("world.vox")).unwrap_err();
    assert!(error.contains("line 1"), "{error}");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_rules_of_a_world_are_beside_its_file_and_are_there_at_the_next_start() {
    let folder = scratch_directory("rules_beside");
    let hosting = Identity::from_secret([207; 32]);
    let guest = Identity::from_secret([208; 32]);
    let start = || {
        let content = CaveContent::new();
        let world = content.new_overworld_world(SEED);
        let mut settings = HostSettings::of_the_player(VIEW_RADIUS, hosting.player_key());
        settings
            .keep_world_and_lists(Some(folder.join("world.vox")), None, None)
            .unwrap();
        ServerThread::<Cave>::start(content, world, settings).unwrap()
    };
    let join =
        |host: &ServerThread<Cave>, who: &Identity| join_as(Box::new(host.connect().unwrap()), who);

    let host = start();
    let mut at_home = join(&host, &hosting);
    let visitor = join(&host, &guest);
    let key = guest.player_key();
    for command in [
        "/perm group create builders".to_owned(),
        format!("/perm group add builders {key}"),
        "/perm grant builders gamemode for 1h".to_owned(),
    ] {
        let replies = answer(&mut at_home, &command);
        assert!(replies[0].contains(" now "), "{command}: {replies:?}");
    }
    drop((at_home, visitor));
    host.stop().unwrap();
    let written = std::fs::read_to_string(folder.join("world.vox.rules")).unwrap();
    assert!(
        written.contains(&format!("member builders {key}"))
            && written.contains("allow group builders voxunami_cave:gamemode until "),
        "{written}"
    );
    let log = std::fs::read_to_string(folder.join("world.vox.rules.log")).unwrap();
    assert_eq!(log.lines().count(), 3, "{log}");

    let host = start();
    let mut visitor = join(&host, &guest);
    assert_eq!(
        answer(&mut visitor, "/gamemode"),
        ["this world is in creative mode"]
    );
    let mut at_home = join(&host, &hosting);
    let rules = answer(&mut at_home, "/perm rules");
    assert!(
        rules[0].starts_with("group builders may use voxunami_cave:gamemode (for another "),
        "{rules:?}"
    );
    drop((at_home, visitor));
    host.stop().unwrap();

    // rules that cannot be read whole stop the start
    std::fs::write(folder.join("world.vox.rules"), "allow someone\n").unwrap();
    let mut settings = HostSettings::local(VIEW_RADIUS);
    let error = settings
        .keep_world_and_lists(Some(folder.join("world.vox")), None, None)
        .unwrap_err();
    assert!(error.contains("line 1"), "{error}");
    std::fs::remove_dir_all(&folder).unwrap();
}
