//! Running a game's server: inside the game's own process for singleplayer, with a door open to the
//! network for a hosted game, or on its own as a dedicated server.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use plugin_host::{Plugin, PluginHost};
use server::{FarShipSettings, ServedPack, Server, ServerConfig, ServerError, ShipSettings};
use transport::loopback::{LoopbackConnection, LoopbackConnector, loopback_listener};
use transport::tcp::{TcpConnection, TcpServerListener};
use transport::{ConnectionClosed, Listener, ListenerSet};
use world_storage::{DirectoryShipFiles, MemoryShipFiles, ShipFiles, WorldData};

use crate::definition::{GameContent, GameDefinition};
use crate::shared_package::SharedPackage;

/// How far beyond the drawn distance a client watches, so every drawn brick has its neighbours.
pub const WATCH_MARGIN_BRICKS: i128 = 2;

/// The same for a client that draws coarse nodes too (a server allows a client to watch as much as it may need to): the bricks it draws reach less than two bricks beyond its view radius (the cubes of two bricks that touch
/// it), and their neighbours one more.
pub const COARSE_WATCH_MARGIN_BRICKS: i128 = 4;

/// The port servers listen on, and clients connect to, unless told otherwise.
pub const DEFAULT_PORT: u16 = 24816;

/// `counted_challenges` is for servers whose only clients are in this process: their challenges come from a
/// counter, so that a session is the same every time. Anyone who can reach a server over a network must
/// get challenges they cannot predict.
fn server_config<G: GameDefinition>(
    package: Vec<u8>,
    view_radius_bricks: i128,
    counted_challenges: bool,
    ships: ShipSettings,
    packs: Vec<ServedPack>,
    packs_whole: bool,
    far_ships: Option<FarShipSettings>,
) -> ServerConfig {
    let mut config = ServerConfig::new(G::id())
        .with_package(package)
        .with_packs(packs)
        .with_packs_whole(packs_whole);
    config.ships = ships;
    config.far_ships = far_ships;
    if counted_challenges {
        config = config.with_counted_challenges(1);
    }
    config.ticks_per_second = G::ticks_per_second();
    config.gravity = G::gravity();
    config.level_gravity = G::level_gravity();
    let edge = (2 * (view_radius_bricks + COARSE_WATCH_MARGIN_BRICKS) + 1) as u64;
    config.maximum_watched_bricks = edge * edge * edge;
    // (A place kept ready is watched as far as the camera is, and the server allows as many of them as it has regions for.)
    config.maximum_free_bricks = config.maximum_watched_bricks * config.maximum_free_regions as u64;
    config
}

/// Where a server keeps the files of its ships, and how it keeps them.
struct ShipKeeping {
    files: Box<dyn ShipFiles>,
    settings: ShipSettings,
    /// What a test says of far ships instead of the game (`None`: the game's).
    far_ships: Option<FarShipSettings>,
}

fn new_server<G: GameDefinition>(
    content: &G::Content,
    world: WorldData,
    view_radius_bricks: i128,
    listener: Box<dyn Listener>,
    plugins: Vec<Box<dyn Plugin>>,
    counted_challenges: bool,
    ships: ShipKeeping,
) -> Result<Server, ServerError> {
    // A game's plugins are fixed when it is built, so a set that cannot be registered is a mistake in
    // the game that its tests find, not a condition to recover from.
    let logic = PluginHost::new(plugins, &world)
        .unwrap_or_else(|error| panic!("the plugins of {} cannot be registered: {error}", G::id()));
    // Every message the plugins declare is tested on its samples before a client can send one.
    if let Err(errors) = logic.check_messages() {
        panic!("a message of {} does not round-trip: {errors:#?}", G::id());
    }
    let server = Server::new(
        server_config::<G>(
            content.package_data().encode(),
            view_radius_bricks,
            counted_challenges,
            ships.settings,
            content.replicated_packs().to_vec(),
            content.packs_whole(),
            ships.far_ships.or_else(G::far_ships),
        ),
        world,
        &content.registries(),
        Box::new(logic),
        listener,
    )?
    .with_ship_files(ships.files);
    Ok(server)
}

/// A server for `world`, and the way to connect to it from this process. The caller decides when
/// it ticks. Its ships that are put away are kept in memory.
pub fn build_server<G: GameDefinition>(
    content: &G::Content,
    world: WorldData,
    view_radius_bricks: i128,
) -> Result<(Server, LoopbackConnector), ServerError> {
    build_server_with_plugins::<G>(content, world, view_radius_bricks, G::plugins(content))
}

/// Like [`build_server`], keeping the files of its ships in these (the folder beside the world file, for a world that is kept in one).
pub fn build_server_with_ship_files<G: GameDefinition>(
    content: &G::Content,
    world: WorldData,
    view_radius_bricks: i128,
    ship_files: Box<dyn ShipFiles>,
) -> Result<(Server, LoopbackConnector), ServerError> {
    build_server_with::<G>(
        content,
        world,
        view_radius_bricks,
        G::plugins(content),
        ship_files,
    )
}

/// Like [`build_server`], with these plugins instead of the game's own list and the files of its ships in these.
pub fn build_server_with<G: GameDefinition>(
    content: &G::Content,
    world: WorldData,
    view_radius_bricks: i128,
    plugins: Vec<Box<dyn Plugin>>,
    ship_files: Box<dyn ShipFiles>,
) -> Result<(Server, LoopbackConnector), ServerError> {
    let (listener, connector) = loopback_listener();
    let server = new_server::<G>(
        content,
        world,
        view_radius_bricks,
        Box::new(listener),
        plugins,
        true,
        ShipKeeping {
            files: ship_files,
            settings: ShipSettings::default(),
            far_ships: None,
        },
    )?;
    Ok((server, connector))
}

/// Like [`build_server_with_plugins`], telling players of far ships as `far_ships` says whatever the game says: for tests of how they are drawn.
pub fn build_server_telling_of_far_ships<G: GameDefinition>(
    content: &G::Content,
    world: WorldData,
    view_radius_bricks: i128,
    plugins: Vec<Box<dyn Plugin>>,
    far_ships: FarShipSettings,
) -> Result<(Server, LoopbackConnector), ServerError> {
    let (listener, connector) = loopback_listener();
    let server = new_server::<G>(
        content,
        world,
        view_radius_bricks,
        Box::new(listener),
        plugins,
        true,
        ShipKeeping {
            files: Box::new(MemoryShipFiles::new()),
            settings: ShipSettings::default(),
            far_ships: Some(far_ships),
        },
    )?;
    Ok((server, connector))
}

/// Like [`build_server`], with these plugins instead of the game's own list: tests use it to put the same
/// plugins in another order (which must change nothing), or to add one.
pub fn build_server_with_plugins<G: GameDefinition>(
    content: &G::Content,
    world: WorldData,
    view_radius_bricks: i128,
    plugins: Vec<Box<dyn Plugin>>,
) -> Result<(Server, LoopbackConnector), ServerError> {
    build_server_with::<G>(
        content,
        world,
        view_radius_bricks,
        plugins,
        Box::new(MemoryShipFiles::new()),
    )
}

/// Starts accepting players on the network at `address`.
pub fn listen_on(address: &str) -> Result<TcpServerListener, String> {
    let listener = TcpServerListener::bind(address)
        .map_err(|error| format!("cannot listen on {address}: {error}"))?;
    if let Ok(bound) = listener.local_address() {
        println!("accepting players on {bound}");
    }
    Ok(listener)
}

/// Connects to a server on the network.
pub fn connect_to(address: &str) -> Result<TcpConnection, String> {
    TcpConnection::connect(address, Duration::from_secs(10))
        .map_err(|error| format!("cannot connect to {address}: {error}"))
}

/// Saves the world to its file at regular intervals while the server runs.
#[derive(Clone, Copy, Debug)]
pub struct Autosave {
    pub interval: Duration,
}

/// How a server thread is set up beyond its world.
pub struct HostSettings {
    /// How far its players see; it limits how much of the world one player may watch.
    pub view_radius_bricks: i128,
    /// Where players on other machines connect, if anywhere.
    pub network: Option<Box<dyn Listener>>,
    /// The file the world is kept in, if it is kept in one. The files of its ships are in the folder beside it, and an autosave
    /// writes there.
    pub world_file: Option<PathBuf>,
    pub autosave: Option<Autosave>,
    /// Print a line when a player joins or leaves.
    pub announce_players: bool,
    /// How ships are kept: how near a player has to be for them to move, how far off for them to be put in files, and what a pilot's logout
    /// does to them.
    pub ships: ShipSettings,
    /// The folder of data packs the content was made with, if there is one: what `/reload` reads again. Without it a server has nothing to reload.
    pub packs: Option<PathBuf>,
    /// Read `packs` again by itself, between two ticks, when its files change (`--watch`), as `/reload` does by hand.
    pub watch_packs: bool,
}

impl HostSettings {
    /// A server for the player at this computer only.
    pub fn local(view_radius_bricks: i128) -> Self {
        Self {
            view_radius_bricks,
            network: None,
            world_file: None,
            autosave: None,
            announce_players: false,
            ships: ShipSettings::default(),
            packs: None,
            watch_packs: false,
        }
    }
}

impl fmt::Debug for HostSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HostSettings")
            .field("view_radius_bricks", &self.view_radius_bricks)
            .field("network", &self.network.is_some())
            .field("world_file", &self.world_file)
            .field("autosave", &self.autosave)
            .finish_non_exhaustive()
    }
}

/// Why a server stopped when nobody asked it to: something in it panicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFailure {
    reason: String,
}

impl fmt::Display for ServerFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the server failed: {}", self.reason)
    }
}

impl std::error::Error for ServerFailure {}

/// The words of a panic, if it had any.
fn panic_reason(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = panic.downcast_ref::<String>() {
        text.clone()
    } else {
        "a panic with no message".to_owned()
    }
}

type ServerOutcome<G> = Result<(WorldData, <G as GameDefinition>::Content), ServerFailure>;

/// A server ticking on its own thread at the game's tick rate. It owns the game's content while it
/// runs and hands it back, with the world, when it stops.
pub struct ServerThread<G: GameDefinition> {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<ServerOutcome<G>>>,
    connector: LoopbackConnector,
}

impl<G: GameDefinition> fmt::Debug for ServerThread<G> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerThread")
            .field("running", &self.thread.is_some())
            .finish_non_exhaustive()
    }
}

impl<G: GameDefinition> ServerThread<G> {
    pub fn start(
        mut content: G::Content,
        world: WorldData,
        settings: HostSettings,
    ) -> Result<Self, ServerError> {
        let (loopback, connector) = loopback_listener();
        let mut listeners = ListenerSet::new().with(loopback);
        if let Some(network) = settings.network {
            listeners = listeners.with_boxed(network);
        }
        // A game whose rules follow a replaced package is given the one package the host replaces; a game whose rules do not cannot be reloaded.
        let package = SharedPackage::new(content.package_data())
            .unwrap_or_else(|error| panic!("the blocks of {} cannot be used: {error}", G::id()));
        let (plugins, reloading) = match G::following_plugins(&content, &package) {
            Some(plugins) => (plugins, Some(package)),
            None => (G::plugins(&content), None),
        };
        let packs = settings.packs.clone();
        let mut pack_watch = match (&packs, &reloading, settings.watch_packs) {
            (Some(directory), Some(_), true) => match crate::packs::PackWatch::new(directory) {
                Ok(watch) => Some(watch),
                Err(problem) => {
                    eprintln!("watch: {problem}");
                    None
                }
            },
            (_, None, true) => {
                eprintln!(
                    "watch: {} cannot replace its package while it runs, so its packs are not watched",
                    G::title()
                );
                None
            }
            _ => None,
        };
        let ship_files: Box<dyn ShipFiles> = match &settings.world_file {
            Some(path) => Box::new(DirectoryShipFiles::beside(path)),
            None => Box::new(MemoryShipFiles::new()),
        };
        let mut server = new_server::<G>(
            &content,
            world,
            settings.view_radius_bricks,
            Box::new(listeners),
            plugins,
            false,
            ShipKeeping {
                files: ship_files,
                settings: settings.ships,
                far_ships: None,
            },
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (autosave, announce) = (settings.autosave, settings.announce_players);
        let world_file = settings.world_file.clone();
        let thread = std::thread::spawn(move || {
            // (A tick that waits for its turn behind the threads that make terrain is a hitch every player feels.)
            crate::in_the_foreground();
            // A panic in a tick leaves the server half-way through it, so nothing is saved from it: the last save is
            // good, and a file written from half a tick, with the ships' files shared with it, might not be.
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                // The clock only paces the loop; the server itself never reads it.
                let tick_length = Duration::from_secs_f64(1.0 / f64::from(G::ticks_per_second()));
                let mut next_tick = Instant::now();
                let mut last_save = Instant::now();
                while !stopped.load(Ordering::Relaxed) {
                    let report = server.step();
                    if announce {
                        for client in &report.joined {
                            println!("{client} joined");
                        }
                        for (client, reason) in &report.left {
                            println!("{client} left ({reason:?})");
                        }
                    }
                    // (Between two ticks, so that nothing reads the blocks while they are replaced.)
                    let wanted = server.take_requested_blocks();
                    if !wanted.is_empty() {
                        match &reloading {
                            None => eprintln!(
                                "blocks: {} cannot replace its package while it runs",
                                G::title()
                            ),
                            Some(package) => {
                                if let Err(problem) = crate::package_reload::add_blocks(
                                    &mut content,
                                    &wanted,
                                    package,
                                    &mut server,
                                ) {
                                    eprintln!("blocks: {problem}");
                                }
                            }
                        }
                    }
                    if server.take_reload_request() {
                        match (&reloading, &packs) {
                            (None, _) => {
                                eprintln!(
                                    "reload: {} cannot replace its package while it runs",
                                    G::title()
                                );
                            }
                            (Some(_), None) => eprintln!(
                                "reload: this server was started without --packs, so there is nothing to read again"
                            ),
                            (Some(package), Some(directory)) => {
                                match crate::packs::reload_from_directory(
                                    &mut content,
                                    directory,
                                    package,
                                    &mut server,
                                ) {
                                    Ok(done) => println!("reload: {done}"),
                                    Err(problem) => eprintln!("reload: {problem}"),
                                }
                            }
                        }
                    }
                    if let (Some(watch), Some(package)) = (&mut pack_watch, &reloading)
                        && let Some(result) = watch.poll(&mut content, package, &mut server)
                    {
                        match result {
                            Ok(done) => println!("reload: {done}"),
                            Err(problem) => eprintln!("reload: {problem}"),
                        }
                    }
                    if let (Some(autosave), Some(path)) = (&autosave, &world_file)
                        && last_save.elapsed() >= autosave.interval
                    {
                        last_save = Instant::now();
                        match server.save(&content.registries()) {
                            // (The private file, the files of the ships, then the world file: before the next tick, so that what is written is
                            // what was saved.)
                            Ok(save) => {
                                if let Err(error) = save.write(path, server.ship_files_mut()) {
                                    eprintln!("autosave to {} failed: {error}", path.display());
                                }
                            }
                            Err(error) => eprintln!("autosave failed: {error}"),
                        }
                    }
                    next_tick += tick_length;
                    let now = Instant::now();
                    if next_tick > now {
                        std::thread::sleep(next_tick - now);
                    } else if now - next_tick > Duration::from_secs(1) {
                        next_tick = now; // far behind: skip ahead rather than race to catch up
                    }
                }
            }));
            match outcome {
                Ok(()) => Ok((server.into_world(), content)),
                Err(panic) => Err(ServerFailure {
                    reason: panic_reason(panic.as_ref()),
                }),
            }
        });
        Ok(Self {
            stop,
            thread: Some(thread),
            connector,
        })
    }

    /// Connects the player at this computer.
    pub fn connect(&self) -> Result<LoopbackConnection, ConnectionClosed> {
        self.connector.connect()
    }

    /// Whether the server has ended without being asked to: it only ends by failing. A program that runs
    /// beside the server asks this so that it does not wait on a server that is gone.
    pub fn has_failed(&self) -> bool {
        !self.stop.load(Ordering::Relaxed)
            && self.thread.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// Stops ticking and returns the world, to be saved, and the content; or why the server failed, in which
    /// case there is no world to save (what it held was half a tick), and the last save is the world.
    pub fn stop(mut self) -> Result<(WorldData, G::Content), ServerFailure> {
        self.stop.store(true, Ordering::Relaxed);
        let thread = self.thread.take().expect("the thread runs until stopped");
        match thread.join() {
            Ok(outcome) => outcome,
            // The loop catches panics, so this is one outside it (while the server was being handed back).
            Err(panic) => Err(ServerFailure {
                reason: panic_reason(panic.as_ref()),
            }),
        }
    }
}

impl<G: GameDefinition> Drop for ServerThread<G> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ExampleGame, ExamplePanickingGame, ExampleSpaceGame, PANIC_MESSAGE};

    #[test]
    fn the_server_is_configured_with_the_gravity_of_the_game() {
        let plain = server_config::<ExampleGame>(
            Vec::new(),
            3,
            true,
            ShipSettings::default(),
            Vec::new(),
            true,
            None,
        );
        assert_eq!(plain.gravity, voxel_space::GravitySettings::default());
        assert!(plain.level_gravity.is_empty());

        let space = server_config::<ExampleSpaceGame>(
            Vec::new(),
            3,
            true,
            ShipSettings::default(),
            Vec::new(),
            true,
            None,
        );
        assert_eq!(space.gravity.base, [0.0, -9.0, 0.0]);
        assert_eq!(space.gravity.pull_mass_threshold, Some(1.0e20));
        assert_eq!(
            space.level_gravity,
            vec![("example:space".parse().unwrap(), [0.0; 3])]
        );
    }

    /// Waits for `condition`, for at most ten seconds.
    fn wait_for(condition: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    #[test]
    fn a_server_that_fails_is_noticed_and_says_why_instead_of_panicking_its_owner() {
        let content = ExamplePanickingGame::new_content();
        let world = content.new_world(1);
        let host =
            ServerThread::<ExamplePanickingGame>::start(content, world, HostSettings::local(2))
                .unwrap();
        assert!(
            wait_for(|| host.has_failed()),
            "the server's third tick fails, and the thread that runs it ends"
        );
        let crash = host
            .stop()
            .expect_err("a server that failed has no world to give back");
        assert!(crash.to_string().contains(PANIC_MESSAGE), "{crash}");
    }

    #[test]
    fn a_server_that_runs_is_not_failed_and_gives_its_world_back_when_stopped() {
        let content = ExampleGame::new_content();
        let world = content.new_world(1);
        let host =
            ServerThread::<ExampleGame>::start(content, world, HostSettings::local(2)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!host.has_failed());
        assert!(host.stop().is_ok());
    }
}
