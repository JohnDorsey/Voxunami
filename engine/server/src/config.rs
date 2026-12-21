use namespaced_id::NamespacedId;
use voxel_space::GravitySettings;

use crate::far_ship_settings::FarShipSettings;
use crate::packs::ServedPack;
use crate::rail_settings::RailSettings;
use crate::ship_settings::ShipSettings;

/// How a server is set up. Everything here is a property of the game or the host, not of the world.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerConfig {
    /// The game this server runs. Clients of another game are refused.
    pub game: NamespacedId,
    pub ticks_per_second: u32,
    /// The most bricks one client may watch at once. A request for more disconnects the client,
    /// since the server would otherwise spend unbounded time on it.
    pub maximum_watched_bricks: u64,
    /// The most free regions (of viewpoints with no body, such as a map kept ready: `protocol::ClientMessage::SetInterest`) one client may watch, besides the region
    /// round its body, and the most bricks they may hold together. A request for more disconnects the client.
    pub maximum_free_regions: usize,
    pub maximum_free_bricks: u64,
    /// The most bricks of ships that may be in one client's picture. A ship that would take it past this is not sent, and the
    /// client sees nothing of it (levels of detail will fill that gap).
    pub maximum_ship_bricks: u64,
    /// Whether, and how, ships that are not in the region a client watches are told of as far away (no bricks, only nodes of the game's plugins). `None`: they are
    /// not told of.
    pub far_ships: Option<FarShipSettings>,
    /// Whether a client is told the rail of a planet once and works its place out itself, instead of being sent its place in every tick (`docs/specs/rail-messages-spec.md`). On by
    /// default; off, a client is sent places as before, which is how a test compares the two ways.
    pub rails_to_clients: bool,
    /// The most ticks of the sky a tick of play may bring (`/time rate`): a billion by default, which is 31.7 years of the sky in each second. 1 allows no time warp.
    pub max_time_rate: u64,
    /// How near a client's body has to be to a planet, in voxels above the ground that is solid all round, to be told the planet's materials (`ServerMessage::PlanetMaterials`).
    /// The server's to say, whatever a client watches or draws; it should be farther than any client draws a planet's ground in bricks.
    pub material_set_distance: f64,
    /// A client that has connected but not finished logging in (the hello, then the proof of its identity)
    /// within this many ticks is dropped.
    pub handshake_timeout_ticks: u32,
    /// Where the challenges players prove their identity against come from: `None` for the operating
    /// system's randomness, which a real server must use; `Some(seed)` for a counter, so that a test's
    /// stream is the same every time.
    pub challenge_seed: Option<u64>,
    /// What every client is sent in its welcome besides the world's description: the game's package data, which the
    /// server passes on without reading.
    pub package: Vec<u8>,
    /// The packs clients keep as files, in load order: every client is told of them right after its welcome, and sent the archive of each it asks for.
    pub packs: Vec<ServedPack>,
    /// Whether `packs` is every pack the server runs besides the game's own: `false` if some pack says it is not replicated, or was given to the server in some other
    /// way. Clients are told, because only when the list is whole can a client load the packs and check that they make the package the server sent.
    pub packs_whole: bool,
    /// The most bytes of pack archives one client is sent in a tick (a whole piece is sent at a time, so at least one if a client waits for any): a pack is sent
    /// over several ticks and never makes one long.
    pub pack_bytes_per_tick: usize,
    /// What gravity is: the level's pull and which bodies pull besides.
    pub gravity: GravitySettings,
    /// The pull of a level that is not `gravity.base`, by the level's identifier (none in a level in space, say): a level the world does not have is ignored.
    pub level_gravity: Vec<(NamespacedId, [f64; 3])>,
    /// How ships are kept: how near a player has to be for them to move, how far off for them to be put in files, and what a pilot's
    /// logout does to them.
    pub ships: ShipSettings,
    /// How the paths of ships on rails are kept: how wide a number a hand-over from one sphere of influence to the next may make.
    pub rails: RailSettings,
    /// How fast one player may chat: that many lines at once (the burst), and then one line every `chat_ticks_between_lines`
    /// ticks. Counted in ticks, never in time, so that a recording of a session is the same on any machine. A line over the
    /// limit is dropped and its speaker told so.
    pub chat_burst: u32,
    pub chat_ticks_between_lines: u32,
}

impl ServerConfig {
    /// The default tick rate and limits: 20 ticks per second, a 33-brick-wide cube of bricks per
    /// client (and room for two free regions as big), and ten seconds to say hello.
    pub fn new(game: NamespacedId) -> Self {
        Self {
            game,
            ticks_per_second: 20,
            maximum_watched_bricks: 33 * 33 * 33,
            maximum_free_regions: 2,
            maximum_free_bricks: 2 * 33 * 33 * 33,
            maximum_ship_bricks: 16 * 1024,
            far_ships: None,
            rails_to_clients: true,
            max_time_rate: 1_000_000_000,
            material_set_distance: 16_384.0,
            handshake_timeout_ticks: 200,
            challenge_seed: None,
            package: Vec::new(),
            packs: Vec::new(),
            packs_whole: true,
            pack_bytes_per_tick: 256 * 1024,
            gravity: GravitySettings::default(),
            level_gravity: Vec::new(),
            ships: ShipSettings::default(),
            rails: RailSettings::default(),
            chat_burst: 5,
            chat_ticks_between_lines: 10,
        }
    }

    /// The same, sending clients this package data in their welcome.
    pub fn with_package(mut self, package: Vec<u8>) -> Self {
        self.package = package;
        self
    }

    /// The same, with this limit on how fast a player may chat (see [`ServerConfig::chat_burst`]). A burst of 0 is taken as 1.
    pub fn with_chat_limit(mut self, burst: u32, ticks_between_lines: u32) -> Self {
        self.chat_burst = burst.max(1);
        self.chat_ticks_between_lines = ticks_between_lines;
        self
    }

    /// The same, telling clients of these packs and sending them on request.
    pub fn with_packs(mut self, packs: Vec<ServedPack>) -> Self {
        self.packs = packs;
        self
    }

    /// The same, saying that the list of packs is not the whole of what the server runs (see [`ServerConfig::packs_whole`]).
    pub fn with_packs_whole(mut self, whole: bool) -> Self {
        self.packs_whole = whole;
        self
    }

    /// The same, sending a client at most this many bytes of pack archives a tick.
    pub fn with_pack_bytes_per_tick(mut self, bytes: usize) -> Self {
        self.pack_bytes_per_tick = bytes;
        self
    }

    /// The same, with challenges from a counter: for tests, whose streams must not change from run to run.
    pub fn with_counted_challenges(mut self, seed: u64) -> Self {
        self.challenge_seed = Some(seed);
        self
    }
}
