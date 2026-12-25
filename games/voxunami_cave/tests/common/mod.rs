#![allow(dead_code)] // each test file uses a different part of this shared module

//! A server ticked by the test, and players connected to it.

pub mod chains;
pub mod docking;
pub mod joints;
pub mod moving_planet;
pub mod parity;
pub mod rails;
pub mod rocket;

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use block_models::FacePicture;
use game_shell::host::{build_server_with, build_server_with_roots};
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use game_shell::{GameContent, GameDefinition, Identity, KeyCode};
use namespaced_id::NamespacedId;
use player_presence::{PlayerClient, player_kind};
use plugin_host::{Phase, Plugin, Registrar, Roots, SystemSpec};
use protocol::ClientId;
use renderer::Camera;
use server::{GridView, Server, ServerWorld, ShipSettings};
use transport::Connection;
use transport::loopback::LoopbackConnector;
use voxel_meshing::PackedBrickMesh;
use voxel_space::{
    BrickCoordinate, EntityPose, GravitySettings, GridId, GridPose, LevelIndex, Orientation,
    VoxelCoordinate, WorldPosition,
};
use voxunami_cave::aboard::in_voxels;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::Cave;
use world_storage::{MemoryShipFiles, ParsedWorld, ShipFileName, ShipFiles};
use world_view::MeshUpdate;

pub const VIEW_RADIUS: i128 = 3;
pub const SEED: u64 = 2024;

pub type Player = Session<Box<dyn Connection>, Cave>;

thread_local! {
    static BREAKING: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// For a test of something else, in which ships are hit hard and are to stay whole: nothing breaks in the scenes that this test makes after calling it (each test runs on a thread of
/// its own, so it says nothing of the others).
pub fn nothing_breaks() {
    BREAKING.set(false);
}

/// The game's plugins, with the rules that the test has asked for.
fn plugins_and_report(
    content: &CaveContent,
    package: &game_shell::SharedPackage,
) -> (
    Vec<Box<dyn Plugin>>,
    impl Fn() -> grid_bodies::BodiesReport + Send + Sync + 'static + use<>,
) {
    let rules = voxunami_cave::plugins::CaveRules {
        breaking: BREAKING.get(),
    };
    voxunami_cave::plugins::cave_plugins_with(content, package, rules)
}

pub struct Rig {
    pub content: CaveContent,
    pub server: Server,
    pub connector: LoopbackConnector,
    /// The files of the server's ships (the server has a handle to the same ones).
    pub files: MemoryShipFiles,
    /// How many players have joined: each is an identity of its own.
    pub joined: u8,
}

impl Rig {
    pub fn new() -> Self {
        let content = CaveContent::new();
        let world = content.new_overworld_world(SEED);
        Self::with_world(content, world)
    }

    /// A server running these plugins (the game's own, perhaps in another order) for `world`.
    pub fn with_plugins(
        content: CaveContent,
        world: world_storage::WorldData,
        plugins: Vec<Box<dyn plugin_host::Plugin>>,
    ) -> Self {
        Self::with_plugins_and_files(content, world, plugins, MemoryShipFiles::new())
    }

    /// The same, with the files of the ships of `world` in these (a world that was saved, and its ships with it).
    pub fn with_plugins_and_files(
        content: CaveContent,
        world: world_storage::WorldData,
        plugins: Vec<Box<dyn plugin_host::Plugin>>,
        files: MemoryShipFiles,
    ) -> Self {
        let disk = Box::new(files.clone());
        Self::with_plugins_on_disk(content, world, plugins, files, disk)
    }

    /// The same, with the server reading and writing ship files through `disk` (which keeps them in `files`, for the test to look at).
    pub fn with_plugins_on_disk(
        content: CaveContent,
        world: world_storage::WorldData,
        plugins: Vec<Box<dyn plugin_host::Plugin>>,
        files: MemoryShipFiles,
        disk: Box<dyn ShipFiles>,
    ) -> Self {
        let (mut server, connector) =
            build_server_with::<Cave>(&content, world, VIEW_RADIUS, plugins, disk).unwrap();
        // The tests of what ships do have no player near them, and ships are kept moving wherever the players are; the tests of
        // what the distances do say so (with `server.set_ship_settings`).
        server.set_ship_settings(ShipSettings::everywhere());
        Self {
            content,
            server,
            connector,
            files,
            joined: 0,
        }
    }

    /// The usual rig with this said of who is root (the others make every player root).
    pub fn with_roots(roots: Roots) -> Self {
        let content = CaveContent::new();
        let world = content.new_overworld_world(SEED);
        let files = MemoryShipFiles::new();
        let plugins = Cave::plugins(&content);
        let (mut server, connector) = build_server_with_roots::<Cave>(
            &content,
            world,
            VIEW_RADIUS,
            plugins,
            Box::new(files.clone()),
            roots,
        )
        .unwrap();
        server.set_ship_settings(ShipSettings::everywhere());
        Self {
            content,
            server,
            connector,
            files,
            joined: 0,
        }
    }

    pub fn with_world(content: CaveContent, world: world_storage::WorldData) -> Self {
        let plugins = if BREAKING.get() {
            Cave::plugins(&content)
        } else {
            plugins_and_report(&content, &shared_package_of(&content)).0
        };
        Self::with_plugins(content, world, plugins)
    }

    /// A player at `position` (in voxels) looking along the given angles, joined to the server.
    pub fn join(&mut self, position: [f64; 3], yaw: f64, pitch: f64) -> Player {
        let connection = self.connector.connect().unwrap();
        self.join_with(Box::new(connection), position, yaw, pitch)
    }

    pub fn join_with(
        &mut self,
        connection: Box<dyn Connection>,
        position: [f64; 3],
        yaw: f64,
        pitch: f64,
    ) -> Player {
        self.joined += 1;
        self.join_as(connection, self.joined, position, yaw, pitch)
    }

    /// A player who is the install numbered `who` (the same number is the same player, as a key file is),
    /// at `position` if the server has no earlier place for them.
    pub fn join_as(
        &mut self,
        connection: Box<dyn Connection>,
        who: u8,
        position: [f64; 3],
        yaw: f64,
        pitch: f64,
    ) -> Player {
        let start = camera_at(position, yaw, pitch);
        let identity = Identity::from_secret([who; 32]);
        let server = &mut self.server;
        let mut player = Session::<_, Cave>::connect(
            connection,
            &identity,
            "player",
            Mode::Playing,
            VIEW_RADIUS,
            start,
            || {
                server.step();
            },
        )
        .unwrap();
        // Players of these tests fly, so that they stay where they are put (the server moves them;
        // the tests of walking join with `join_walking`).
        player.send_command("/fly");
        player
    }

    /// A player who is walking: they fall, and stand on what is under them.
    pub fn join_walking(&mut self, position: [f64; 3], yaw: f64, pitch: f64) -> Player {
        self.joined += 1;
        self.join_walking_as(self.joined, position, yaw, pitch)
    }

    /// A walking player who is the install numbered `who` (the same number is the same player, as a key file is), at `position` if the
    /// server has no earlier place for them.
    pub fn join_walking_as(&mut self, who: u8, position: [f64; 3], yaw: f64, pitch: f64) -> Player {
        let connection: Box<dyn Connection> = Box::new(self.connector.connect().unwrap());
        self.join_walking_over(connection, who, position, yaw, pitch)
    }

    /// The same over a connection the test made (to record it, say).
    pub fn join_walking_over(
        &mut self,
        connection: Box<dyn Connection>,
        who: u8,
        position: [f64; 3],
        yaw: f64,
        pitch: f64,
    ) -> Player {
        let start = camera_at(position, yaw, pitch);
        let identity = Identity::from_secret([who; 32]);
        let server = &mut self.server;
        Session::<_, Cave>::connect(
            connection,
            &identity,
            "player",
            Mode::Playing,
            VIEW_RADIUS,
            start,
            || {
                server.step();
            },
        )
        .unwrap()
    }

    pub fn step(&mut self) {
        self.server.step();
    }

    /// Ticks the server and lets every player take in the result, until their views are quiet.
    pub fn settle(&mut self, players: &mut [&mut Player]) {
        for player in players.iter_mut() {
            player.send_pose();
        }
        // Two rounds, so what one player's settling causes reaches the others.
        for _ in 0..2 {
            for player in players.iter_mut() {
                let server = &mut self.server;
                player
                    .settle(|| {
                        server.step();
                    })
                    .unwrap();
            }
        }
    }
}

/// The height of the highest solid voxel in the column holding `at`, as the player sees it.
pub fn ground_height(player: &Player, x: i128, z: i128) -> i128 {
    (-100..400)
        .rev()
        .find(|&y| player.mesher().is_opaque_at(VoxelCoordinate::new(x, y, z)) == Some(true))
        .expect("the column has ground")
}

/// The number the server has for a block, by its identifier.
pub fn raw_in(content: &CaveContent, block: &str) -> u32 {
    content.registries()[0]
        .1
        .raw_id_of(&block.parse().expect("an identifier"))
        .unwrap_or_else(|| panic!("no block {block}"))
}

/// A player hovering above the ground at the column (16, 16), and the voxel above that ground.
pub fn above_the_ground(
    rig: &mut Rig,
    connection: Option<Box<dyn Connection>>,
) -> (Player, VoxelCoordinate) {
    let mut player = match connection {
        Some(connection) => rig.join_with(connection, [16.5, 110.0, 16.5], 0.0, 0.0),
        None => rig.join([16.5, 110.0, 16.5], 0.0, 0.0),
    };
    rig.settle(&mut [&mut player]);
    player.camera = above_ground(&player, 16, 16, 2.0);
    player.teleport_to_camera();
    rig.settle(&mut [&mut player]);
    let ground = ground_height(&player, 16, 16);
    (player, VoxelCoordinate::new(16, ground + 1, 16))
}

/// A camera `height` voxels above the ground of a column, looking straight down.
pub fn above_ground(player: &Player, x: i128, z: i128, height: f64) -> Camera {
    let ground = ground_height(player, x, z) as f64 + 1.0;
    let mut camera = camera_at(
        [x as f64 + 0.5, (ground + height), z as f64 + 0.5],
        0.0,
        0.0,
    );
    camera.look_by(0.0, -std::f64::consts::FRAC_PI_2); // clamped to just short of straight down
    camera
}

pub fn position_of(camera: &Camera) -> WorldPosition {
    camera.position
}

/// A position in voxels, as plain numbers.
pub fn voxels_of(camera: &Camera) -> [f64; 3] {
    let position = position_of(camera);
    [
        position.brick().x() as f64 * 32.0 + position.offset()[0],
        position.brick().y() as f64 * 32.0 + position.offset()[1],
        position.brick().z() as f64 * 32.0 + position.offset()[2],
    ]
}

/// What a test can do to a player that the server moves: put them where their camera is.
pub trait PlayerExt {
    /// Asks the server to put the player's eyes where their camera is (`/tp`).
    fn teleport_to_camera(&mut self);

    /// Says what the keys held ask of the player's body, as the window does: from now on, until
    /// this is said again.
    fn hold(&mut self, keys: &[KeyCode]);
}

impl PlayerExt for Player {
    fn teleport_to_camera(&mut self) {
        let [x, y, z] = voxels_of(&self.camera);
        self.send_command(&format!("/tp {x} {y} {z}"));
    }

    fn hold(&mut self, keys: &[KeyCode]) {
        let keys: std::collections::HashSet<KeyCode> = keys.iter().copied().collect();
        let (kind, payload) =
            <Cave as game_shell::GameDefinition>::movement_message(&keys, &self.camera)
                .expect("Cave moves players by messages");
        self.send_game_message(kind, payload);
    }
}

/// Something to do to the server's world, inside the server.
pub type Action = Box<dyn FnOnce(&mut ServerWorld) + Send>;

/// Something a test has shown the world in each tick, once the bodies have moved and what depends on that has settled, and before the world puts the ships on their rails for the
/// second time and tells anyone what it is: it can look and not touch.
pub type Watcher = Box<dyn FnMut(&ServerWorld) + Send>;

/// A plugin that runs the actions it is given, one in each tick, before the rules, and shows the world to the watchers after the bodies.
struct Script {
    actions: Arc<Mutex<VecDeque<Action>>>,
    watchers: Arc<Mutex<Vec<Watcher>>>,
}

impl Plugin for Script {
    fn id(&self) -> NamespacedId {
        "test:script".parse().unwrap()
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        let actions = Arc::clone(&self.actions);
        registrar.system(
            SystemSpec::new("test:run_the_script", Phase::Decide),
            move |context| {
                let next = actions.lock().unwrap().pop_front();
                if let Some(action) = next {
                    action(context.world());
                }
            },
        );
        let watchers = Arc::clone(&self.watchers);
        registrar.system(
            SystemSpec::new("test:watch_the_world", Phase::Settle),
            move |context| {
                for watcher in watchers.lock().unwrap().iter_mut() {
                    watcher(context.world());
                }
            },
        );
    }
}

/// The height of the top of the floor `flat_floor` makes.
pub const FLOOR: f64 = 201.0;

/// A flat floor of stone three voxels thick, from 0 to 64 along x and z, above the hills of the terrain: ground that is the same everywhere,
/// since the terrain of Cave is bumpy and a ship on a slope rolls.
pub fn flat_floor(scene: &mut Scene) {
    let content = CaveContent::new();
    scene.run(move |world| {
        for x in 0..64 {
            for z in 0..64 {
                for y in 198..201 {
                    world
                        .grid(GridId::root(LevelIndex::MAIN))
                        .unwrap()
                        .set(
                            content.block_channel(),
                            VoxelCoordinate::new(x, y, z),
                            content.blocks.stone,
                        )
                        .unwrap();
                }
            }
        }
    });
}

/// A deck of stone `length` along x, 8 along z and 2 thick, held, with its origin at `(x, height above the floor, 20)`: its top is
/// `height + 2` above the floor.
pub fn deck(scene: &mut Scene, x: f64, height: f64, length: i128) {
    make_ship(
        scene,
        pose_at(x, FLOOR + height, 20.0),
        true,
        [length, 2, 8],
        |_| true,
    );
}

/// The entity of the player who joined `number`th (counting from 1).
pub fn player_pose(scene: &Scene, number: u32) -> EntityPose {
    let client = PlayerClient(ClientId::new(number));
    scene
        .rig
        .server
        .world()
        .entities()
        .iter()
        .find(|entity| {
            entity.kind == player_kind()
                && entity.components.get::<PlayerClient>() == Ok(Some(client))
        })
        .expect("the player has an entity")
        .pose
}

pub fn ship_pose(scene: &Scene, number: u64) -> GridPose {
    scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(number))
        .expect("the ship exists")
        .pose
}

/// Where the player's eyes are in the world, as plain numbers.
pub fn eyes_in_the_world(scene: &Scene, number: u32) -> [f64; 3] {
    let pose = player_pose(scene, number);
    match pose.grid.root_level() {
        Some(_) => in_voxels(pose.position),
        None => {
            let ship = scene
                .rig
                .server
                .world()
                .grids()
                .get(pose.grid)
                .expect("the ship they are in exists");
            in_voxels(ship.pose.local_to_world(pose.position).unwrap())
        }
    }
}

pub fn eyes_in_their_frame(scene: &Scene, number: u32) -> [f64; 3] {
    in_voxels(player_pose(scene, number).position)
}

/// A raft of stone, one thick and `size` by `size` voxels, built in the air with its lowest corner at the voxel `(x, y, z)`: blocks
/// that were built and are joined to nothing else, which `/ship create` makes a ship of.
pub fn build_raft(scene: &mut Scene, x: i128, y: i128, z: i128, size: i128) {
    let content = CaveContent::new();
    scene.run(move |world| {
        for across in 0..size {
            for along in 0..size {
                world
                    .grid(GridId::root(LevelIndex::MAIN))
                    .unwrap()
                    .set(
                        content.block_channel(),
                        VoxelCoordinate::new(x + across, y, z + along),
                        content.blocks.stone,
                    )
                    .unwrap();
            }
        }
    });
}

/// Lets the server tick `count` times, the player taking in what it says after each.
pub fn tick_and_follow(scene: &mut Scene, player: &mut Player, count: usize) {
    for _ in 0..count {
        scene.rig.step();
        player.advance().unwrap();
    }
}

/// How long a test waits for a worker thread before it gives up and says what it waited for.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

/// How many bricks the worker that makes terrain ahead has made so far. (It runs a tick of the server to ask.)
pub fn bricks_prefetched(scene: &mut Scene) -> u64 {
    let found = Arc::new(Mutex::new(0));
    let slot = Arc::clone(&found);
    scene.run(move |world| *slot.lock().unwrap() = world.bricks_prefetched());
    std::mem::take(&mut *found.lock().unwrap())
}

/// Ticks the server (by `step`, which may also move a player) until `done` says so. A worker is a thread and the ticks of a test take microseconds, so each is
/// given a few milliseconds of a server's time, and the wait is for what the test needs and not for a time: a busy machine (a build server with two cores)
/// takes longer, and a test that waited a fixed time failed there. Gives up after thirty seconds.
pub fn tick_until(
    scene: &mut Scene,
    what: &str,
    mut step: impl FnMut(&mut Scene),
    mut done: impl FnMut(&mut Scene) -> bool,
) {
    let deadline = std::time::Instant::now() + PATIENCE;
    while !done(scene) {
        assert!(
            std::time::Instant::now() < deadline,
            "gave up waiting for {what}"
        );
        step(scene);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Ticks until `count` has not changed for twenty looks in a row (a worker that has made everything it was asked for), and gives that count.
pub fn tick_until_quiet(
    scene: &mut Scene,
    what: &str,
    mut step: impl FnMut(&mut Scene),
    mut count: impl FnMut(&mut Scene) -> u64,
) -> u64 {
    let deadline = std::time::Instant::now() + PATIENCE;
    let (mut last, mut steady) = (count(scene), 0);
    while steady < 20 {
        assert!(
            std::time::Instant::now() < deadline,
            "gave up waiting for {what} to be quiet"
        );
        step(scene);
        std::thread::sleep(std::time::Duration::from_millis(30));
        let now = count(scene);
        steady = if now == last { steady + 1 } else { 0 };
        last = now;
    }
    last
}

/// The updates for the renderer that the player's view makes in the ticks that follow, until it is quiet.
pub fn view_after(scene: &mut Scene, player: &mut Player) -> Vec<world_view::MeshUpdate> {
    let mut updates = Vec::new();
    for _ in 0..6 {
        updates.extend(player.update_view());
        let server = &mut scene.rig.server;
        updates.extend(
            player
                .settle(|| {
                    server.step();
                })
                .unwrap(),
        );
    }
    updates
}

/// Runs `count` ticks, in each of which `act` is run in the server with the number of the tick (from 0).
pub fn each_tick(
    scene: &mut Scene,
    player: &mut Player,
    count: usize,
    act: impl Fn(&mut server::ServerWorld, usize) + Clone + Send + 'static,
) {
    for tick in 0..count {
        let act = act.clone();
        scene.run(move |world| act(world, tick));
        player.advance().unwrap();
    }
}

/// A flat floor, and a deck of 30 along x and 8 along z held 3 above it (its top is 5 above the floor) from x = 5, z = 20.
pub fn scene_with_a_deck() -> Scene {
    let mut scene = Scene::new();
    flat_floor(&mut scene);
    deck(&mut scene, 5.0, 3.0, 30);
    scene
}

/// A walker who falls onto the middle of the deck from 8 above it and is aboard it, standing still.
pub fn walker_on_the_deck(scene: &mut Scene) -> Player {
    let mut player = scene
        .rig
        .join_walking([20.0, FLOOR + 5.0 + 8.0, 24.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(scene, &mut player, 60);
    player
}

/// What a player is told after typing a command, once the server has had two ticks to answer.
pub fn say(scene: &mut Scene, player: &mut Player, command: &str) -> String {
    player.send_command(command);
    tick_and_follow(scene, player, 2);
    player.take_command_replies().join(" | ")
}

/// The pose that puts the middle of a ship (its origin plus `half`, in its own coordinates) at `centre` in the world, turned as
/// `orientation` says: what a ship that turns about its middle is at each moment.
pub fn about_the_middle(centre: [f64; 3], half: [f64; 3], orientation: Orientation) -> GridPose {
    let origin = WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]);
    let turned = GridPose::new(origin, orientation).direction_to_world(half);
    GridPose::new(
        WorldPosition::new(
            BrickCoordinate::ORIGIN,
            [0, 1, 2].map(|axis| centre[axis] - turned[axis]),
        ),
        orientation,
    )
}

/// A turn of `angle` radians about the z axis.
pub fn roll(angle: f64) -> Orientation {
    Orientation::from_components([0.0, 0.0, libm::sin(angle / 2.0), libm::cos(angle / 2.0)])
        .unwrap()
}

/// The middle of the cabin of these tests, in the air high above the floor.
pub const CABIN_MIDDLE: [f64; 3] = [24.0, FLOOR + 20.0, 24.0];

/// A hollow cabin of stone, 8 along each edge with walls a voxel thick, held, with its middle at `CABIN_MIDDLE`; and a walker who falls
/// onto its floor from a little way up inside it, and is aboard it standing still.
pub fn walker_in_a_cabin(scene: &mut Scene) -> Player {
    flat_floor(scene);
    make_ship(
        scene,
        about_the_middle(CABIN_MIDDLE, [4.0; 3], Orientation::IDENTITY),
        true,
        [8, 8, 8],
        |[x, y, z]| [x, y, z].iter().any(|&edge| edge == 0 || edge == 7),
    );
    // The floor inside is at the middle's height less 3; the walker's eyes start half a voxel above where they will be standing.
    let mut player =
        scene
            .rig
            .join_walking([24.0, CABIN_MIDDLE[1] - 3.0 + 1.62 + 0.5, 24.0], 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(scene, &mut player, 60);
    player
}

/// Runs `ticks` ticks in which `act` is run in the server (with the number of the tick from 0), with the player buckled to the ship they are aboard, and lets them go after.
/// It is for a test that makes a ship go at a speed **by hand**, which a walker who stood free would feel as a blow (a change of the ship's speed in a tick is an acceleration, and
/// what is aboard is pulled by it): buckled, the ship carries the walker however it goes, and the speed they are let go with is the ship's.
pub fn carried_through(
    scene: &mut Scene,
    player: &mut Player,
    ticks: usize,
    act: impl Fn(&mut server::ServerWorld, usize) + Clone + Send + 'static,
) {
    let reply = say(scene, player, "/ship buckle");
    assert!(reply.contains("you are buckled"), "{reply}");
    each_tick(scene, player, ticks, act);
    let reply = say(scene, player, "/ship unbuckle");
    assert!(reply.starts_with("you are let go"), "{reply}");
}

/// Puts the walker aboard a ship, at rest in it, with their eyes at this place in its coordinates.
pub fn put_aboard(scene: &mut Scene, ship: u64, eyes_in_the_ship: [f64; 3]) {
    scene.run(move |world| {
        let entity = world
            .entities()
            .iter()
            .find(|entity| entity.kind == player_kind())
            .expect("the player has an entity")
            .id;
        world
            .set_entity_pose(
                entity,
                EntityPose::new(
                    ship_id(ship),
                    WorldPosition::from_voxels(eyes_in_the_ship),
                    Orientation::IDENTITY,
                ),
            )
            .unwrap();
    });
}

/// The block in a voxel of the main level, as the server has it (this takes a tick).
pub fn block_at(scene: &mut Scene, at: [i128; 3]) -> u32 {
    let content = CaveContent::new();
    let found = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&found);
    scene.run(move |world| {
        let block = world
            .grid(GridId::root(LevelIndex::MAIN))
            .unwrap()
            .get(
                content.block_channel(),
                VoxelCoordinate::new(at[0], at[1], at[2]),
            )
            .unwrap();
        *slot.lock().unwrap() = Some(block);
    });
    found.lock().unwrap().expect("the tick ran the action")
}

/// Stone at a voxel of the main level (this takes a tick).
pub fn put_stone(scene: &mut Scene, at: [i128; 3]) {
    let content = CaveContent::new();
    scene.run(move |world| {
        world
            .grid(GridId::root(LevelIndex::MAIN))
            .unwrap()
            .set(
                content.block_channel(),
                VoxelCoordinate::new(at[0], at[1], at[2]),
                content.blocks.stone,
            )
            .unwrap();
    });
}

/// The files of ships that fail to be written while `failing` is set (and are otherwise those of `inner`).
#[derive(Clone, Debug)]
pub struct FlakyFiles {
    pub inner: MemoryShipFiles,
    pub failing: Arc<AtomicBool>,
}

impl ShipFiles for FlakyFiles {
    fn read(&self, name: &ShipFileName) -> io::Result<Vec<u8>> {
        self.inner.read(name)
    }

    fn write(&mut self, name: &ShipFileName, bytes: &[u8]) -> io::Result<()> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(io::Error::other("the disk is full"));
        }
        self.inner.write(name, bytes)
    }

    fn write_private(&mut self, file: &world_storage::PrivateFile) -> io::Result<()> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(io::Error::other("the disk is full"));
        }
        self.inner.write_private(file)
    }

    fn remove(&mut self, name: &ShipFileName) -> io::Result<()> {
        self.inner.remove(name)
    }

    fn names(&self) -> io::Result<Vec<ShipFileName>> {
        self.inner.names()
    }
    fn far_files_mut(&mut self) -> &mut dyn world_storage::far_nodes::FarFiles {
        self.inner.far_files_mut()
    }
}

/// The id of the ship made `number`th (counting from 0) in a world with no ships before.
pub fn ship_id(number: u64) -> GridId {
    GridId::new(GridId::FIRST_ALLOCATED + number)
}

/// A pose in the main level, unturned, with the origin at this place in voxels.
pub fn pose_at(x: f64, y: f64, z: f64) -> GridPose {
    GridPose::new(
        WorldPosition::new(BrickCoordinate::ORIGIN, [x, y, z]),
        Orientation::IDENTITY,
    )
}

/// Makes a ship of stone at `pose`, held still from the tick it is made in if `held`: the voxels of the box of `size` (from the ship's
/// origin) that `solid` says are stone, set in order of x, then y, then z.
pub fn make_ship(
    scene: &mut Scene,
    pose: GridPose,
    held: bool,
    size: [i128; 3],
    solid: impl Fn([i128; 3]) -> bool + Send + 'static,
) {
    let content = CaveContent::new();
    scene.run(move |world| {
        let grid = world.create_grid(LevelIndex::MAIN, pose).unwrap();
        world.set_grid_held(grid, held).unwrap();
        let mut view = world.grid(grid).unwrap();
        for x in 0..size[0] {
            for y in 0..size[1] {
                for z in 0..size[2] {
                    if solid([x, y, z]) {
                        view.set(
                            content.block_channel(),
                            VoxelCoordinate::new(x, y, z),
                            content.blocks.stone,
                        )
                        .unwrap();
                    }
                }
            }
        }
    });
}

pub fn length(vector: [f64; 3]) -> f64 {
    (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt()
}

pub fn minus(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [
        first[0] - second[0],
        first[1] - second[1],
        first[2] - second[2],
    ]
}

/// Where the middle of a ship is, in voxels.
pub fn ship_voxels(scene: &Scene, number: u64) -> [f64; 3] {
    ship_pose(scene, number).position.in_voxels()
}

/// The highest voxel of the ground of ship `planet` (a body with terrain) in the column (`x`, `z`) of its own voxels, looked for from the top of `heights` down: the ground is where
/// its generator puts it (a planet of radius 10,000 with hills 20 high has it between 9,980 and 10,020 over its pole).
pub fn top_of_the_ground(
    scene: &mut Scene,
    planet: u64,
    x: i128,
    z: i128,
    heights: std::ops::Range<i128>,
) -> i128 {
    let found = Arc::new(Mutex::new(0i128));
    let slot = Arc::clone(&found);
    let channel = CaveContent::new().block_channel();
    scene.run(move |world| {
        let mut grid = world.grid(ship_id(planet)).unwrap();
        for y in heights.rev() {
            if grid.get(channel, VoxelCoordinate::new(x, y, z)).unwrap() != 0 {
                *slot.lock().unwrap() = y;
                return;
            }
        }
    });
    scene.ticks(1);
    std::mem::take(&mut *found.lock().unwrap())
}

/// A raft of stone, 6 by 1 by 6, made `offset` voxels (in the world's axes) from the middle of ship `planet`, free or held, going `against` the ground there: at
/// rest on it for no `against`, as a ship made by someone who stands on it would be. (It is put there in the tick after it is made, from the planet where the
/// planet is in that tick, so that it is where it is said to be from the planet however far the planet has gone since the test looked.) Its number.
pub fn raft_over(
    scene: &mut Scene,
    planet: u64,
    offset: [f64; 3],
    held: bool,
    against: [f64; 3],
) -> u64 {
    ship_over(scene, planet, offset, held, against, [6, 1, 6])
}

/// As [`raft_over`], for a ship of stone of any size (from its origin, which is the place `offset` says).
pub fn ship_over(
    scene: &mut Scene,
    planet: u64,
    offset: [f64; 3],
    held: bool,
    against: [f64; 3],
    size: [i128; 3],
) -> u64 {
    let number = scene.rig.server.world().grids().iter().count() as u64;
    let middle = ship_voxels(scene, planet);
    make_ship(
        scene,
        GridPose::new(
            WorldPosition::from_voxels([0, 1, 2].map(|axis| middle[axis] + offset[axis])),
            Orientation::IDENTITY,
        ),
        held,
        size,
        |_| true,
    );
    scene.run(move |world| {
        let planet = world
            .data()
            .grids()
            .get(ship_id(planet))
            .expect("the planet is there");
        let place = planet.pose.position.translated(offset.map(|part| part));
        // The ground goes at the planet's velocity and the turn of the planet about its middle: omega cross offset.
        let turn = planet.angular_velocity.map(f64::from);
        let round = [
            turn[1] * offset[2] - turn[2] * offset[1],
            turn[2] * offset[0] - turn[0] * offset[2],
            turn[0] * offset[1] - turn[1] * offset[0],
        ];
        let speed =
            [0, 1, 2].map(|axis| planet.linear_velocity[axis] + round[axis] + against[axis]);
        world
            .set_grid_pose(ship_id(number), GridPose::new(place, Orientation::IDENTITY))
            .unwrap();
        world
            .set_grid_velocity(ship_id(number), speed, [0.0; 3])
            .unwrap();
    });
    number
}

/// The greatest change from one tick to the next of the step something takes between them, in voxels. Something that goes on straight has none; the pull of a planet bends
/// its path by a few hundredths of a voxel a tick; something whose speed was taken wrong when it came into or went out of a frame has the planet's own, 6.3.
pub fn greatest_kink(path: &[[f64; 3]]) -> f64 {
    path.windows(3)
        .map(|three| length(minus(minus(three[2], three[1]), minus(three[1], three[0]))))
        .fold(0.0, f64::max)
}

/// The speed of a circle round ship `planet` (a body with terrain) at this distance from its middle, as the world's pull has it.
pub fn circular_speed(scene: &Scene, planet: u64, distance: f64) -> f64 {
    let settings = Cave::gravity();
    let planet = scene
        .rig
        .server
        .world()
        .grids()
        .get(ship_id(planet))
        .expect("the planet is there");
    let mass = planet.terrain.expect("it has terrain").mass;
    let gravitational_parameter = settings.pull_strength * mass;
    (gravitational_parameter * distance
        / (distance * distance + settings.softening * settings.softening))
        .sqrt()
}

/// The planet most of the ship tests were written for: it pulls at 32 metres a second a second, six times as hard as Cave's (5, the owner's
/// choice of 2026-10-22). Those tests are about ships that fall fast, stop on thin ground, and are found where the numbers put them in a few ticks,
/// and not about the planet; one test says what the default planet does (`ships_fall_at_the_pull_of_cave`).
pub fn heavy_planet(scene: &mut Scene) {
    scene.run(|world| {
        world.set_gravity_settings(GravitySettings {
            base: [0.0, -32.0, 0.0],
            ..*world.gravity_settings()
        });
    });
}

/// The package of Cave as it is made, for putting back.
pub fn original_package() -> game_shell::PackageData {
    CaveContent::new().package_data()
}

/// The package of Cave with `change` made to every block that has a definition, by the block's identifier.
pub fn changed_package(
    change: impl Fn(&str, &mut block_models::BlockDefinition),
) -> game_shell::PackageData {
    let mut package = original_package();
    for (identifier, definition) in &mut package.blocks {
        if let Some(definition) = definition {
            change(identifier.as_str(), definition);
        }
    }
    package
}

/// The package of the content, as the rules of a server read it.
fn shared_package_of(content: &CaveContent) -> game_shell::SharedPackage {
    game_shell::SharedPackage::new(content.package_data())
        .expect("the blocks of the game can make a table")
}

/// A server with Cave's plugins and a script, in which a test can do things to the world that no player can: make a ship, move it, remove
/// it.
pub struct Scene {
    pub rig: Rig,
    /// The package of the server's rules, which every rule that reads the blocks reads: replace it, and they are to follow.
    pub package: game_shell::SharedPackage,
    actions: Arc<Mutex<VecDeque<Action>>>,
    watchers: Arc<Mutex<Vec<Watcher>>>,
    /// What the plugin that moves ships reports, for a scene that was made to report (`reporting`, `reporting_in`): the scene itself can then tell whether a ship is still being made.
    bodies_report: Option<Arc<dyn Fn() -> grid_bodies::BodiesReport + Send + Sync>>,
    /// Whether the rails of every level are put in every tick (see [`Scene::place_every_level`]); a restart keeps it.
    every_level: bool,
}

impl Scene {
    pub fn new() -> Self {
        Self::with_disk(|files| Box::new(files))
    }

    /// A scene, and a way to ask what the plugin that moves ships has done with the colliders of terrain.
    pub fn reporting() -> (Self, impl Fn() -> grid_bodies::BodiesReport) {
        let content = CaveContent::new();
        let world = content.new_overworld_world(SEED);
        Self::reporting_in(content, world)
    }

    /// The same, in the world a new game starts in (space with the planet, and the overworld second), without the bodies of the level of the solar system (see
    /// [`CaveContent::new_world_without_the_solar_system`]).
    pub fn reporting_in_a_new_world() -> (Self, impl Fn() -> grid_bodies::BodiesReport) {
        let content = CaveContent::new();
        let world = content.new_world_without_the_solar_system(SEED);
        Self::reporting_in(content, world)
    }

    pub fn reporting_in(
        content: CaveContent,
        world: world_storage::WorldData,
    ) -> (Self, impl Fn() -> grid_bodies::BodiesReport) {
        let actions: Arc<Mutex<VecDeque<Action>>> = Arc::default();
        let watchers: Arc<Mutex<Vec<Watcher>>> = Arc::default();
        let package = shared_package_of(&content);
        let (mut plugins, report) = plugins_and_report(&content, &package);
        plugins.push(Box::new(Script {
            actions: Arc::clone(&actions),
            watchers: Arc::clone(&watchers),
        }));
        let files = MemoryShipFiles::new();
        let disk = Box::new(files.clone());
        let rig = Rig::with_plugins_on_disk(content, world, plugins, files, disk);
        let shared: Arc<dyn Fn() -> grid_bodies::BodiesReport + Send + Sync> = Arc::new(report);
        let asked = Arc::clone(&shared);
        (
            Self {
                rig,
                package,
                actions,
                watchers,
                bodies_report: Some(shared),
                every_level: false,
            },
            move || asked(),
        )
    }

    /// How many ships are being made now, if the scene reports (a ship that comes into memory with more bricks than a tick's budget is held while its bricks are made:
    /// `grid_bodies::SHIP_BRICKS_PER_TICK`, all the ships together), and `None` if it does not.
    pub fn ships_being_made(&self) -> Option<u64> {
        self.bodies_report
            .as_ref()
            .map(|report| report().ships_being_made)
    }

    /// A scene in the world a new game starts in: space with the planet in it, and the overworld second, **without the bodies of the level of the solar system**, so that the first ship a
    /// test makes is the next after the home planet, as it was before there was one ([`CaveContent::new_world_without_the_solar_system`]). The tests of the solar system are in
    /// [`Scene::in_the_world_of_the_game`].
    pub fn in_a_new_world() -> Self {
        let content = CaveContent::new();
        let world = content.new_world_without_the_solar_system(SEED);
        Self::in_world(content, world, |files| Box::new(files))
    }

    /// A scene in the world a new game starts in, as the game makes it: the home planet is the first ship, and the bodies of the level of the solar system are the last ten.
    pub fn in_the_world_of_the_game() -> Self {
        let content = CaveContent::new();
        let world = content.new_world(SEED);
        Self::in_world(content, world, |files| Box::new(files))
    }

    /// Has the rails of every level put in every tick, as a level with something in it has them, for a test that reads where a planet is in a level that nothing is in (a level that
    /// nothing is in is not put: `ServerWorld::levels_with_something_in_them`). The tests of what is put and when are `lazy_levels.rs`.
    pub fn place_every_level(&mut self) {
        self.every_level = true;
        self.rig.server.set_placing_every_level(true);
    }

    /// A scene in this world of this content.
    pub fn in_this_world(content: CaveContent, world: world_storage::WorldData) -> Self {
        Self::in_world(content, world, |files| Box::new(files))
    }

    /// A scene in the overworld alone, whose server keeps ship files through the disk `disk` makes of the memory they are in.
    pub fn with_disk(disk: impl FnOnce(MemoryShipFiles) -> Box<dyn ShipFiles>) -> Self {
        let content = CaveContent::new();
        let world = content.new_overworld_world(SEED);
        Self::in_world(content, world, disk)
    }

    fn in_world(
        content: CaveContent,
        world: world_storage::WorldData,
        disk: impl FnOnce(MemoryShipFiles) -> Box<dyn ShipFiles>,
    ) -> Self {
        let actions: Arc<Mutex<VecDeque<Action>>> = Arc::default();
        let watchers: Arc<Mutex<Vec<Watcher>>> = Arc::default();
        let package = shared_package_of(&content);
        let mut plugins = plugins_and_report(&content, &package).0;
        plugins.push(Box::new(Script {
            actions: Arc::clone(&actions),
            watchers: Arc::clone(&watchers),
        }));
        let files = MemoryShipFiles::new();
        let disk = disk(files.clone());
        Self {
            rig: Rig::with_plugins_on_disk(content, world, plugins, files, disk),
            package,
            actions,
            watchers,
            bodies_report: None,
            every_level: false,
        }
    }

    /// Has `watcher` shown the world in each tick from now on, after the bodies have moved (see [`Watcher`]).
    pub fn watch(&mut self, watcher: impl FnMut(&ServerWorld) + Send + 'static) {
        self.watchers.lock().unwrap().push(Box::new(watcher));
    }

    /// Has the server run this in its next tick, and runs that tick.
    pub fn run(&mut self, action: impl FnOnce(&mut ServerWorld) + Send + 'static) {
        self.actions.lock().unwrap().push_back(Box::new(action));
        self.rig.step();
    }

    pub fn ticks(&mut self, count: usize) {
        for _ in 0..count {
            self.rig.step();
        }
    }

    /// What a restart of the program does, without the program: the world is saved as a server that goes on running saves it (a world
    /// file and a file for each ship that is in memory), and another server is made from what was written, with the same ship files. The
    /// players are not connected to the new one: they join again.
    pub fn restarted(self) -> Self {
        self.restarted_with(|content, package| (plugins_and_report(content, package).0, ()))
            .0
    }

    /// The same, with a way to ask what the plugin that moves ships has done in the new server.
    pub fn restarted_reporting(self) -> (Self, impl Fn() -> grid_bodies::BodiesReport) {
        self.restarted_with(plugins_and_report)
    }

    fn restarted_with<T>(
        self,
        plugins_for: impl FnOnce(&CaveContent, &game_shell::SharedPackage) -> (Vec<Box<dyn Plugin>>, T),
    ) -> (Self, T) {
        let Scene {
            rig, every_level, ..
        } = self;
        let Rig {
            mut content,
            mut server,
            files,
            ..
        } = rig;
        let save = server.save(&content.registries()).unwrap();
        let mut world_file = Vec::new();
        save.write_with(server.ship_files_mut(), |bytes| {
            world_file = bytes.to_vec();
            Ok(())
        })
        .unwrap();
        drop(server);
        let parsed = ParsedWorld::parse(&world_file).unwrap();
        let seed = parsed.world_seed();
        let (world, _) = parsed.load(content.load_context(seed)).unwrap();
        let actions: Arc<Mutex<VecDeque<Action>>> = Arc::default();
        let watchers: Arc<Mutex<Vec<Watcher>>> = Arc::default();
        let package = shared_package_of(&content);
        let (mut plugins, extra) = plugins_for(&content, &package);
        plugins.push(Box::new(Script {
            actions: Arc::clone(&actions),
            watchers: Arc::clone(&watchers),
        }));
        let mut scene = Self {
            rig: Rig::with_plugins_and_files(content, world, plugins, files),
            package,
            actions,
            watchers,
            bodies_report: None,
            every_level: false,
        };
        if every_level {
            scene.place_every_level();
        }
        (scene, extra)
    }
}

/// The height, in the planet's own coordinates, of the highest block that is not air in the column of voxels at `x` and `z`, as the planet's generator makes it
/// (caves and all).
pub fn top_of_the_column(x: i128, z: i128) -> i128 {
    let content = CaveContent::new();
    let world = content.new_overworld_world(SEED);
    let layout = Arc::clone(world.main().overrides.layout());
    let generator = voxunami_cave::generators::terrain_generators(
        &content.blocks,
        SEED,
        content.block_channel(),
    );
    let id = generator
        .runtime_id(&voxunami_cave::generators::small_planet_generator_identifier())
        .unwrap();
    let generator = generator.entry(id).unwrap().content().unwrap();
    for brick_y in (1900..2010).rev() {
        let coordinate = BrickCoordinate::new(x.div_euclid(32), brick_y, z.div_euclid(32));
        let brick = generator.generate_brick(&layout, coordinate);
        for local_y in (0..32).rev() {
            let local = voxel_space::LocalVoxelIndex::new(
                x.rem_euclid(32) as u8,
                local_y,
                z.rem_euclid(32) as u8,
            );
            if brick.get(content.block_channel(), local) != content.blocks.air {
                return brick_y * 32 + i128::from(local_y);
            }
        }
    }
    panic!("no ground in the column");
}

/// What the host of a running server does between two ticks: makes the blocks the rules asked for. Returns how many were new.
pub fn host_between_ticks(scene: &mut Scene) -> usize {
    let wanted = scene.rig.server.take_requested_blocks();
    let Scene { rig, package, .. } = scene;
    game_shell::add_blocks(&mut rig.content, &wanted, package, &mut rig.server)
        .expect("the server takes the new package")
}

/// Ticks the server until the player's view is quiet; returns what the renderer was told on the way.
pub fn updates_of_settling(scene: &mut Scene, player: &mut Player) -> Vec<MeshUpdate> {
    player.send_pose();
    let server = &mut scene.rig.server;
    player
        .settle(|| {
            server.step();
        })
        .unwrap()
}

/// The updates that take down or make the picture of something: not where a ship is, or which grid is the ground of a planet.
pub fn pictures_made_or_taken_down(updates: &[MeshUpdate]) -> Vec<&MeshUpdate> {
    updates
        .iter()
        .filter(|update| {
            !matches!(
                update,
                MeshUpdate::GridPose { .. } | MeshUpdate::GridIsGround(_)
            )
        })
        .collect()
}

/// How many faces of the whole cubes in `mesh` the player's palette draws with the picture of the block numbered `number`.
pub fn faces_drawn_with_the_picture_of(
    player: &Player,
    mesh: &PackedBrickMesh,
    number: u32,
) -> usize {
    let block = player.package().blocks[number as usize]
        .1
        .as_ref()
        .expect("the client has its definition");
    let tile = block.pictures().expect("the client drew its picture").top;
    let words = player.block_table().palette_pictures();
    mesh.quads
        .iter()
        .filter(|quad| {
            words
                .get(quad.unpack().material as usize)
                .and_then(|&word| FacePicture::from_word(word))
                .is_some_and(|picture| picture.tile == tile)
        })
        .count()
}

/// Where JPL Horizons has the bodies of the solar system at thirteen dates from 3000 BC to 3000 AD (`data/horizons.txt`): the body, the Julian day and where it is in km on the ecliptic of J2000 (a planet from the Sun, the Moon from the Earth), in the level's axes.
pub fn horizons_places() -> Vec<(String, f64, [f64; 3])> {
    include_str!("../data/horizons.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut words = line.split_whitespace();
            let name = words.next().expect("a body").to_owned();
            let mut number = || -> f64 {
                words
                    .next()
                    .and_then(|word| word.parse().ok())
                    .expect("a number")
            };
            let day = number();
            let (x, y, z) = (number(), number(), number());
            (name, day, [x, z, -y])
        })
        .collect()
}
