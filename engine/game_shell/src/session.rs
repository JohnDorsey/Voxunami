//! A player's side of a game, without a window: the client, the meshes of what it sees, the camera,
//! and the messages the player's actions turn into. Windows and headless runs both drive one.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use block_models::BlockTable;
use client::{Client, ClientError, ClientEvent, Handshake, HandshakeProgress};
use coarse_streaming::{CoarseNodes, DetailPlace, MAXIMUM_PLACES, SetDetail};
use identity::Identity;
use line_language::{Sigil, Step, WindowLine};
use namespaced_id::NamespacedId;
use player_presence::{
    LevelChange, PlayerClient, PlayerLook, PlayerPlaced, PlayerPose, PlayerState, PoseReport,
    player_kind,
};
use plugin_host::{
    FormId, HoleAnswer, HoleRequest, Prompt, PromptClosed, UiAction, UiClose, UiResponse, UiShow,
};
use protocol::{ClientId, Message, PlayerKey, ShownMaterial};
use renderer::{Camera, DistantBody, SunOccluder};
use transport::Connection;
use voxel_grid::Grid;
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LevelIndex, Orientation, VoxelCoordinate,
    WorldPosition,
};
use winit::keyboard::KeyCode;
use world_view::{
    GridMesher, LodConfig, LodSettings, LodView, MeshUpdate, OccupancyChange, OccupancyStatistics,
    OrthographicCut, RayHit, ShipTerrainMesher, ShipTerrainSource, ViewChannels, ViewSettings,
    Viewpoint, WorldMesher,
};

mod surface;
pub use surface::{PictureTarget, SurfaceTarget, VoxelContent};

use crate::client_commands::ClientSettings;
use crate::client_plugin::{
    ClientContext, ClientHost, ClientPlugin, MouseButton, Outgoing, SessionView,
};
use crate::coarse_overrides::CoarseOverrides;
use crate::definition::{CoarseDetail, GameContent, GameDefinition, MaterialTraits};
use crate::distant;
use crate::host::{COARSE_WATCH_MARGIN_BRICKS, WATCH_MARGIN_BRICKS};
use crate::orthographic_cut::{MapPicture, orthographic_cut};
use crate::pack_check::{PackCheck, differences};
use crate::package_data::{PackageData, PackageError, check_materials};
use crate::sun::{SunView, in_a_sunset, position_of_voxels, sun_view, sun_view_from};
use protocol::PackListing;

mod view_modes;
use view_modes::ViewRig;
pub use view_modes::{MAP_RESELECT_TOLERANCE, MAP_WARM_TICKS, ViewCommand, ViewMode};

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("the server did not answer in time")]
    NoWelcome,
    #[error("the world around the camera did not finish loading in time")]
    LoadingTimedOut,
}

/// How many threads make the meshes of a far ship: the nodes it is drawn from are made by the server, and each is meshed here as it comes, so one thread does it (not measured:
/// the number of threads was the worry, not the speed), where a planet's view has as many as the machine can spare for its generators.
const FAR_SHIP_WORKERS: usize = 1;

/// Whether the player controls the camera, or the camera follows what a recording captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Playing,
    /// Watching a replay: the camera is wherever the recorded player was.
    Replaying,
}

/// How many bricks of ships are meshed in one update of the view: a ship is meshed on the thread that asks, so this bounds the time.
const SHIP_BRICKS_PER_UPDATE: usize = 16;

/// How many times farther than anything of a planet is drawn the viewer must be from its ground before the planet is let go of: more than once, so that a viewer who stays
/// about that far off does not have it made and dropped again and again.
const PLANET_LET_GO_BEYOND: f64 = 1.25;

/// How far a place in a planet's own coordinates is from the box of bricks the planet's ground may be in, in voxels (0 inside it).
fn voxels_from(extent: BrickBox, place: WorldPosition) -> f64 {
    let edge = voxel_space::BRICK_EDGE_LENGTH as f64;
    let (brick, offset) = (place.brick(), place.offset());
    let (at, low, high) = (
        [brick.x(), brick.y(), brick.z()],
        [extent.min().x(), extent.min().y(), extent.min().z()],
        [extent.max().x(), extent.max().y(), extent.max().z()],
    );
    let squared: f64 = [0, 1, 2]
        .map(|axis| {
            let voxel = at[axis] as f64 * edge + offset[axis];
            let outside = (low[axis] as f64 * edge - voxel)
                .max(voxel - (high[axis] as f64 + 1.0) * edge)
                .max(0.0);
            outside * outside
        })
        .iter()
        .sum();
    libm::sqrt(squared)
}

/// How the terrain around the camera is drawn.
#[derive(Debug)]
enum TerrainView {
    /// Bricks around the camera and nothing beyond.
    Bricks(Box<WorldMesher>),
    /// Bricks near and coarse nodes beyond, as the game asks.
    Coarse(Box<CoarseTerrain>),
}

/// How many bricks of each kind the renderer has been told of (empty, full and mixed, as `world_view::OccupancyStatistics` counts them), by where they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OccupancyReport {
    /// The terrain of the level watched.
    pub terrain: OccupancyStatistics,
    /// Each planet.
    pub planets: Vec<(GridId, OccupancyStatistics)>,
    /// The ships, all together.
    pub ships: OccupancyStatistics,
}

#[derive(Debug)]
struct CoarseTerrain {
    view: LodView,
    detail: CoarseDetail,
}

impl TerrainView {
    fn mesher(&self) -> &WorldMesher {
        match self {
            Self::Bricks(mesher) => mesher.as_ref(),
            Self::Coarse(coarse) => coarse.view.mesher(),
        }
    }

    fn mesher_mut(&mut self) -> &mut WorldMesher {
        match self {
            Self::Bricks(mesher) => mesher.as_mut(),
            Self::Coarse(coarse) => coarse.view.mesher_mut(),
        }
    }

    fn reset(&mut self) -> Vec<MeshUpdate> {
        match self {
            Self::Bricks(mesher) => mesher.reset(),
            Self::Coarse(coarse) => coarse.view.reset(),
        }
    }

    /// Whether there is nothing more to make or to put on the screen.
    fn is_settled(&self) -> bool {
        match self {
            Self::Bricks(mesher) => mesher.is_settled(),
            Self::Coarse(coarse) => coarse.view.is_settled(),
        }
    }
}

/// What a view of levels of detail is asked to show: as fine as the request says, to as far as the game draws.
fn lod_settings_of(request: &SetDetail, detail: &CoarseDetail) -> LodSettings {
    LodSettings {
        detail: request.settings(),
        zoom: request.zoom(),
        maximum_distance: detail.maximum_distance,
        orthographic: None,
    }
}

/// How many times as wide as high a picture is taken to be until its width is said: wider than screens commonly are.
const WIDEST_ASSUMED_ASPECT: f64 = 2.5;

/// The height of the picture, in pixels, until a window or a screenshot says otherwise.
const DEFAULT_VIEWPORT_HEIGHT: f32 = 1080.0;

/// How many bytes of the pictures of nodes that have left the screen a view of terrain keeps on the graphics card in the game ([`Session::hold_hidden_pictures`]): the cut of
/// a ship's view near the ground is about 23 MB (`docs/specs/viewpoints-spec.md`, section 3), so this holds that and what a map adds to it.
pub const HELD_PICTURE_BUDGET: usize = 64 << 20;

#[derive(Debug)]
pub struct Session<C: Connection, G: GameDefinition> {
    client: Client<C>,
    content: G::Content,
    /// What the server said the world looks like, with the pictures this client draws itself added (`GameContent::draw_pictures`), and the
    /// table made from it in this client's numbering.
    package: PackageData,
    /// The same as the server sent it, which is what the check of the packs compares.
    sent_package: PackageData,
    /// The visible traits the server has told of materials, which their pictures are drawn with.
    material_traits: MaterialTraits,
    /// Whether traits were told that the pictures are not yet drawn with.
    materials_to_redraw: bool,
    block_table: Arc<BlockTable>,
    /// The seed of the world, which the program's content needs to grow its registries (`GameContent::load_context`).
    world_seed: u64,
    /// Whether the package was replaced since the program last asked ([`Session::take_package_replaced`]).
    package_replaced: bool,
    /// How many times the package has been replaced, which says whether a check of the packs against it is still the check of this package.
    package_version: u64,
    /// What loading the packs this client holds made of the package the server sent (`pack_check.rs`), and what it was made for, so that it is made again only when that
    /// changes.
    pack_check: PackCheck,
    pack_check_for: Option<(Vec<pack_archive::Hash>, bool, u64)>,
    /// Whether a disagreement of the check has been handed to the program ([`Session::take_pack_check_report`]).
    pack_check_reported: bool,
    /// What the renderer must change that no update of the view has said yet: the meshes taken down when the package was replaced by one that draws the
    /// blocks otherwise.
    pending_updates: Vec<MeshUpdate>,
    /// The channels the view reads, before the client plugins have their say.
    view_channels: ViewChannels,
    terrain: TerrainView,
    /// What the mesher of the bricks was made with, for making it again when terrain is drawn farther.
    view_settings: ViewSettings,
    /// How many pixels high the picture is, which says how big a pixel is and so how fine the terrain has to be.
    viewport_height: f32,
    /// The width of the picture in pixels, if it has been said.
    viewport_width: Option<f64>,
    /// The meshes of the ships the server has told this client of, and what the renderer was last told of where each is.
    grid_mesher: GridMesher,
    /// The bricks around the camera of each planet (a ship with terrain), which the client generates, and the nodes beyond them if the game asks for that; the
    /// stored bricks of such a ship are not meshed by `grid_mesher`.
    planets: BTreeMap<GridId, ShipTerrainMesher>,
    /// What the planets that were let go of since the renderer last asked said of the sun's occluders: that they are gone.
    let_go_occupancy: Vec<(GridId, BrickCoordinate, OccupancyChange)>,
    /// Where each ship and planet is drawn, by what carries it on between the ticks ([`Session::set_drawn_grid_pose`]).
    drawn_grid_poses: BTreeMap<GridId, GridPose>,
    /// How far, and how fine, the terrain of a planet is drawn beyond its bricks, if the game says.
    grid_detail: Option<CoarseDetail>,
    /// How many bytes of pictures of nodes that have left the screen each view of terrain keeps, hidden, to show again without making them again (0: none).
    held_picture_budget: usize,
    /// The places the terrain of a grid (a level's root grid, or a planet) is kept ready to be drawn from, besides the camera's, in that grid's coordinates
    /// ([`Session::keep_ready`]).
    warm_places: BTreeMap<GridId, WorldPosition>,
    /// What the picture is made from: the player's eyes, the map, or a camera that flies (`view_modes.rs`).
    rig: ViewRig,
    /// The nodes the server has told this session of, which it does not tell again: a view of the terrain that is made again is given them.
    coarse_overrides: CoarseOverrides,
    /// What the server was last asked about how the terrain is drawn (or would have been, in a replay).
    asked: Option<SetDetail>,
    /// Whether the meshers say which voxels of their bricks block the sun (`Session::enable_occupancy`).
    occupancy_wanted: bool,
    /// Whether the terrain follows what the game says for each level (`GameDefinition::level_detail`): coarse nodes in a level it draws so, bricks only in another.
    follows_level_detail: bool,
    sent_poses: BTreeMap<GridId, GridPose>,
    /// The grids the renderer was told are the ground of a planet (a ship with terrain).
    sent_ground: BTreeSet<GridId>,
    /// The ships that were far (no brick, drawn from nodes) when the renderer was last told of them: a ship that is told of again in the other tier is one the renderer is
    /// told to drop and is told of afresh.
    sent_far: BTreeSet<GridId>,
    /// The ships that were told of again in the other tier since the renderer was last told of them: what was kept of each is gone, and the renderer is told to drop it
    /// the next time the ships are drawn.
    changed_tier: BTreeSet<GridId>,
    pub camera: Camera,
    /// The client halves of the game's plugins, and what they registered.
    client_plugins: Vec<Box<dyn ClientPlugin>>,
    client_host: ClientHost,
    /// What the window's own commands change.
    settings: ClientSettings,
    /// The players the client knows of, by connection: those among the entities it was told of.
    players: BTreeMap<ClientId, PlayerState>,
    /// The questions the server has asked and not closed, the oldest first.
    prompts: Vec<Prompt>,
    /// The forms the server has shown and not closed, in the order they were first shown: what the screen has besides the world.
    forms: Vec<crate::screen::ShownForm>,
    /// The screens and looks of the package.
    interface: ui::Interface,
    /// The screens the server shows as they came, to be drawn again in another language or with other looks.
    shown: BTreeMap<FormId, UiShow>,
    /// The language the shown screens were last drawn in.
    drawn_language: Option<String>,
    /// The command a button of the open screen asked for, until the player says whether to send it.
    command_to_confirm: Option<String>,
    /// The player's own interface folder (`--interface`), over what the server sends.
    own_folder: Option<std::path::PathBuf>,
    mode: Mode,
    view_radius_bricks: i128,
    /// The level the player is in, and so the one they ask to watch.
    level: LevelIndex,
    /// Where and in which level the server was last asked to send what the player sees.
    watched_center: Option<(LevelIndex, BrickCoordinate, Vec<BrickCoordinate>)>,
    /// The level the meshes are of: the one the server last confirmed watching.
    meshed_level: Option<LevelIndex>,
    command_replies: Vec<String>,
    /// The public key this session logged in with.
    own_key: PlayerKey,
    /// Lines that wait for the server to run a command of a hole, by the number of the request sent for it.
    waiting_lines: BTreeMap<u32, WindowLine>,
    next_hole_request: u32,
    /// The lines of chat that have arrived, as they read on the screen, not yet taken.
    chat_lines: Vec<String>,
    last_pose_sent: Option<PlayerPose>,
    /// What a server that moves the player was last told they are asking of their body.
    last_movement_sent: Option<(NamespacedId, Vec<u8>)>,
}

/// How a line of chat reads on the screen: `<Alex> hello` for a player, the text as it is for the server.
fn chat_text(speaker: Option<&protocol::Speaker>, text: &str) -> String {
    match speaker {
        Some(speaker) => format!("<{}> {text}", speaker.nickname),
        None => text.to_owned(),
    }
}

/// A turn as the camera holds it.
fn frame_of(turn: Orientation) -> glam::Quat {
    glam::Quat::from_array(turn.components_single())
}

impl<C: Connection, G: GameDefinition> Session<C, G> {
    /// Connects and builds the player's picture of the world, proving to the server that the player is
    /// `identity` and asking to be called `nickname` (the server may call them something else: see
    /// `ServerInfo::nickname`). `wait` is called between attempts to hear the server's welcome, and is where a program
    /// that ticks its own server steps it.
    pub fn connect(
        connection: C,
        identity: &Identity,
        nickname: &str,
        mode: Mode,
        view_radius_bricks: i128,
        start: Camera,
        wait: impl FnMut(),
    ) -> Result<Self, SessionError> {
        Self::connect_with_packs(
            connection,
            identity,
            nickname,
            mode,
            view_radius_bricks,
            start,
            wait,
            Box::new(client::NoPackStore),
        )
    }

    /// As [`Session::connect`], keeping the packs the server replicates in `packs`: what it has of them it does not ask for again, and what it is sent it keeps there.
    // (one argument over the lint's seven: what `connect` takes, and where to keep the packs)
    #[allow(clippy::too_many_arguments)]
    pub fn connect_with_packs(
        connection: C,
        identity: &Identity,
        nickname: &str,
        mode: Mode,
        view_radius_bricks: i128,
        start: Camera,
        mut wait: impl FnMut(),
        packs: Box<dyn client::PackStore>,
    ) -> Result<Self, SessionError> {
        let mut handshake = Handshake::start(connection, G::id(), identity, nickname)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        let welcomed = loop {
            match handshake.poll()? {
                HandshakeProgress::Welcomed(welcomed) => break welcomed,
                HandshakeProgress::Waiting(waiting) => handshake = waiting,
            }
            if Instant::now() > deadline {
                return Err(SessionError::NoWelcome);
            }
            wait();
        };
        let mut content = G::new_content();
        let seed = welcomed.world_seed()?;
        let sent_package =
            PackageData::decode(&welcomed.welcome().package).map_err(PackageError::from)?;
        let (client, _report) = welcomed.finish_with_packs(content.load_context(seed), packs)?;
        let mut package = sent_package.clone();
        content.draw_pictures(&mut package, &MaterialTraits::new());

        let join = G::join_message(start.position);
        let client_plugins = G::client_plugins(&content);
        let client_host = ClientHost::new(&client_plugins).unwrap_or_else(|error| {
            panic!(
                "the client plugins of {} cannot be registered: {error}",
                G::id()
            )
        });
        // What blocks look like comes from the server, not from this program's copy of the game.
        let registries = content.registries();
        let numbering = registries
            .iter()
            .find(|(kind, _)| *kind == package.block_registry)
            .map(|(_, registry)| *registry)
            .ok_or_else(|| PackageError::NoBlockRegistry(package.block_registry.clone()))?;
        let block_table = package
            .block_table_numbered_by(numbering)
            .map_err(PackageError::from)?;
        check_materials(&block_table)?;
        let block_table = Arc::new(block_table);
        let view_channels =
            package.view_channels(client.world().world().main().overrides.layout())?;
        let settings = ClientSettings::new(package.ambient_light);
        let interface =
            data_packs::read_interface(&package.interface).map_err(PackageError::Screens)?;
        let worker_count = std::thread::available_parallelism()
            .map_or(2, |count| count.get().saturating_sub(1).max(2));
        let view_settings = ViewSettings {
            view_radius_bricks,
            worker_count,
        };
        let mesher = WorldMesher::new(
            view_settings,
            view_channels.clone(),
            Arc::clone(&block_table),
        );
        let terrain = TerrainView::Bricks(Box::new(mesher));
        let grid_mesher = GridMesher::new(view_channels.clone(), Arc::clone(&block_table));
        let mut session = Self {
            client,
            content,
            package,
            sent_package,
            material_traits: MaterialTraits::new(),
            materials_to_redraw: false,
            block_table,
            world_seed: seed,
            package_replaced: false,
            package_version: 0,
            pack_check: PackCheck::Waiting,
            pack_check_for: None,
            pack_check_reported: false,
            pending_updates: Vec::new(),
            view_channels,
            terrain,
            view_settings,
            viewport_height: DEFAULT_VIEWPORT_HEIGHT,
            viewport_width: None,
            grid_mesher,
            planets: BTreeMap::new(),
            let_go_occupancy: Vec::new(),
            drawn_grid_poses: BTreeMap::new(),
            grid_detail: None,
            held_picture_budget: 0,
            warm_places: BTreeMap::new(),
            rig: ViewRig::default(),
            coarse_overrides: CoarseOverrides::default(),
            asked: None,
            occupancy_wanted: false,
            follows_level_detail: false,
            sent_poses: BTreeMap::new(),
            sent_ground: BTreeSet::new(),
            sent_far: BTreeSet::new(),
            changed_tier: BTreeSet::new(),
            camera: start,
            client_plugins,
            client_host,
            settings,
            players: BTreeMap::new(),
            prompts: Vec::new(),
            forms: Vec::new(),
            interface,
            shown: BTreeMap::new(),
            drawn_language: None,
            command_to_confirm: None,
            own_folder: None,
            mode,
            view_radius_bricks,
            level: LevelIndex::MAIN,
            watched_center: None,
            meshed_level: None,
            own_key: identity.player_key(),
            command_replies: Vec::new(),
            waiting_lines: BTreeMap::new(),
            next_hole_request: 0,
            chat_lines: Vec::new(),
            last_pose_sent: None,
            last_movement_sent: None,
        };
        // A server that moves players is told where this one joins.
        if let Some((kind, payload)) = join {
            session.send_game_message(kind, payload);
        }
        Ok(session)
    }

    /// The level the player is in: while playing, the one they asked for, which the view follows
    /// once the server has confirmed it; while replaying, the one the recording watches.
    pub fn level(&self) -> LevelIndex {
        match self.mode {
            Mode::Playing => self.level,
            Mode::Replaying => self
                .client
                .world()
                .watched()
                .map_or(LevelIndex::MAIN, |(level, _)| level),
        }
    }

    /// Moves the player's view to another level of the world. The picture changes when the server
    /// has sent the new level's bricks.
    pub fn change_level(&mut self, level: LevelIndex) {
        self.level = level;
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn client(&self) -> &Client<C> {
        &self.client
    }

    pub fn content(&self) -> &G::Content {
        &self.content
    }

    /// The forms the server has shown and not closed, in the order they were first shown.
    pub fn forms(&self) -> &[crate::screen::ShownForm] {
        &self.forms
    }

    /// Tells the server what the player did with a form, of the edition they saw. A replay sends nothing.
    pub fn respond_to_form(&mut self, id: FormId, version: u32, action: UiAction) {
        use protocol::Message;
        let response = UiResponse {
            id,
            version,
            action,
        };
        self.send_game_message(UiResponse::kind(), response.encode());
    }

    /// Opens the first of the screens of other players that wait: whether there was one.
    pub fn open_waiting_screen(&mut self) -> bool {
        let waiting = self.forms.iter_mut().find(|form| form.waits());
        waiting.map(|form| form.opened = true).is_some()
    }

    /// Draws the screens the server shows again, as they came: in another language, or with other looks.
    fn draw_screens_again(&mut self) {
        self.drawn_language.clone_from(&self.settings.language);
        for show in self.shown.clone().into_values() {
            self.screen_shown(show);
        }
    }

    /// Takes in a screen the server shows, or a new edition of one.
    fn screen_shown(&mut self, mut show: UiShow) {
        self.shown.insert(show.id, show.clone());
        let language = &self.settings.language;
        if let Some(words) = language
            .as_ref()
            .and_then(|language| self.interface.languages.get(language))
        {
            show.screen = show.screen.translated(words);
        }
        let package = &self.package;
        let color = |block: &namespaced_id::NamespacedId| package.swatch_color(block);
        match self.forms.iter_mut().find(|form| form.id == show.id) {
            Some(form) => form.replace(show, &self.interface.styles, &color),
            None => self.forms.push(crate::screen::ShownForm::new(
                show,
                &self.interface.styles,
                &color,
            )),
        }
    }

    /// What the server said the world looks like.
    pub fn package(&self) -> &PackageData {
        &self.package
    }

    /// The entities the server has told this session of, in order of id.
    pub fn entities(&self) -> &client::ClientEntities {
        self.client.world().entities()
    }

    pub fn mesher(&self) -> &WorldMesher {
        self.terrain.mesher()
    }

    /// Makes the meshers of the terrain, of the planets and of the ships say which voxels of each brick block the sun (`docs/specs/contact-trace-spec.md`), for
    /// [`Session::take_occupancy_updates`]. Done before anything is drawn: the planets that are already made are made again.
    pub fn enable_occupancy(&mut self) {
        self.occupancy_wanted = true;
        self.terrain.mesher_mut().enable_occupancy();
        self.grid_mesher.enable_occupancy();
        self.planets.clear();
    }

    /// What has changed in the occupancy of the bricks since the last call: the terrain of the level watched (the root grid of the level), the planets and the
    /// ships, each brick in the coordinates of its grid. Nothing unless [`Session::enable_occupancy`] was called.
    pub fn take_occupancy_updates(&mut self) -> Vec<(GridId, BrickCoordinate, OccupancyChange)> {
        let root = GridId::root(self.level);
        let mut changes: Vec<_> = self
            .terrain
            .mesher_mut()
            .take_occupancy_updates()
            .into_iter()
            .map(|(coordinate, change)| (root, coordinate, change))
            .collect();
        changes.append(&mut self.let_go_occupancy);
        for (&id, planet) in &mut self.planets {
            changes.extend(
                planet
                    .take_occupancy_updates()
                    .into_iter()
                    .map(|(coordinate, change)| (id, coordinate, change)),
            );
        }
        changes.extend(
            self.grid_mesher
                .take_occupancy_updates()
                .into_iter()
                .map(|((grid, coordinate), change)| (grid, coordinate, change)),
        );
        changes
    }

    /// The grid that is the terrain of the level watched: its root grid, which [`Session::take_occupancy_updates`] names it by.
    pub fn terrain_grid(&self) -> GridId {
        GridId::root(self.level)
    }

    /// Whether the grid is a planet that the session draws the terrain of.
    pub fn is_planet(&self, grid: GridId) -> bool {
        self.planets.contains_key(&grid)
    }

    /// How many bricks of each kind the renderer has been told of (see [`Session::take_occupancy_updates`]), for the terrain of the level, for each planet and for
    /// the ships together.
    pub fn occupancy_statistics(&self) -> OccupancyReport {
        OccupancyReport {
            terrain: self.terrain.mesher().occupancy_statistics(),
            planets: self
                .planets
                .iter()
                .map(|(&id, planet)| (id, planet.occupancy_statistics()))
                .collect(),
            ships: self.grid_mesher.occupancy_statistics(),
        }
    }

    /// Makes the session draw terrain beyond the bricks round the camera, as coarse nodes (`docs/specs/lod-spec.md`), and ask the server for the ones it must
    /// correct. Done before anything is drawn, or what has been is made again.
    pub fn enable_coarse_detail(&mut self, detail: CoarseDetail) {
        if matches!(self.terrain, TerrainView::Coarse(_)) {
            return;
        }
        self.terrain = self.coarse_terrain(detail);
        self.watched_center = None;
        self.meshed_level = None;
    }

    /// Makes the session draw each level as the game says (`GameDefinition::level_detail`): beyond its bricks in coarse nodes for a level it draws so, and bricks only
    /// for another, changing over when the player goes from one to the other. Done before anything is drawn.
    pub fn enable_level_detail(&mut self) {
        self.follows_level_detail = true;
    }

    /// Makes each view of terrain (the level's, and each planet's) keep the pictures of the nodes that leave the screen, up to `budget_bytes` of them, hidden on the graphics
    /// card, so that a node that comes back is shown by a move and not made again (`docs/specs/viewpoints-spec.md`, phase 2). Done before anything is drawn.
    pub fn hold_hidden_pictures(&mut self, budget_bytes: usize) {
        self.held_picture_budget = budget_bytes;
        self.planets.clear();
        if let TerrainView::Coarse(coarse) = &mut self.terrain {
            coarse.view.hold_hidden_pictures(budget_bytes);
        }
    }

    /// Keeps the terrain of a grid (the root grid of a level, or a planet) ready to be drawn from `place`, in that grid's own coordinates, besides the camera's place: what is
    /// drawn from there is made, after what the camera needs, and held hidden on the graphics card (`docs/specs/viewpoints-spec.md`, phase 3), so that the camera going there is
    /// a move of pictures. It reads the same detail settings as the camera. The server is told of a place in the level's own terrain, and sends the edited bricks round it as
    /// it does round the camera (`docs/specs/viewpoints-spec.md`, 6.3; a planet's bricks are known whole whenever the planet is), and **the coarse nodes** that an edit
    /// changes round the place, as it does for the camera (the place is named in the [`SetDetail`] the session sends, phase 4b: so is a place in a planet, or in a far ship).
    /// Needs [`Session::hold_hidden_pictures`]. `None`, the default, keeps nothing ready.
    pub fn keep_ready(&mut self, grid: GridId, place: Option<WorldPosition>) {
        match place {
            Some(place) => {
                self.warm_places.insert(grid, place);
            }
            None => {
                self.warm_places.remove(&grid);
            }
        }
    }

    /// Where the camera is, in the coordinates of a grid: the same place in the level's root grid, and in a ship or planet its own coordinates (for [`Session::keep_ready`]).
    /// `None` if the session does not know the grid, or it is not placed.
    pub fn camera_place_in(&self, grid: GridId) -> Option<WorldPosition> {
        if grid.root_level().is_some() {
            return Some(self.camera.position);
        }
        self.client
            .world()
            .grids()
            .get(grid)?
            .pose
            .world_to_local(self.camera.position)
    }

    /// Pins the sun at a time of day, in minutes from midnight, for this player (what `.time` does), or lets the world's clock move it again.
    pub fn pin_time(&mut self, minutes: Option<u16>) {
        self.settings.pinned_time = minutes;
    }

    /// Says whether the pictures made for a map that is kept ready ([`Session::keep_ready`]) are let go of when it is taken away, or left held until the room is needed (what
    /// `.maprelease` does; on by default).
    pub fn set_release_map_pictures(&mut self, release: bool) {
        self.settings.release_map_pictures = release;
    }

    /// Makes every pixel of a block's picture wholly lit or wholly shaded, or not, for this player (what `.pixelshadows` does).
    pub fn set_pixelated_shadows(&mut self, on: bool) {
        self.settings.pixelated_shadows = on;
    }

    /// Turns the shadows of the terrain on or off for this player (what `.shadows` does).
    pub fn set_shadows(&mut self, on: bool) {
        self.settings.shadows = on;
    }

    /// Whether the terrain of the level being watched is drawn beyond its bricks, in coarse nodes.
    pub fn draws_coarse_terrain(&self) -> bool {
        matches!(self.terrain, TerrainView::Coarse(_))
    }

    /// A view of terrain in coarse nodes beyond the bricks.
    fn coarse_terrain(&mut self, detail: CoarseDetail) -> TerrainView {
        // (The server is told the radius as a byte.)
        self.view_radius_bricks = self.view_radius_bricks.min(i128::from(u8::MAX));
        self.view_settings.view_radius_bricks = self.view_radius_bricks;
        let mut mesher = WorldMesher::new(
            self.view_settings,
            self.client_host.view(self.view_channels.clone()),
            Arc::clone(&self.block_table),
        );
        if self.occupancy_wanted {
            mesher.enable_occupancy();
        }
        let mut view = LodView::new(
            mesher,
            LodConfig {
                unlit: detail.unlit,
                worker_count: self.view_settings.worker_count,
            },
        );
        view.hold_hidden_pictures(self.held_picture_budget);
        // (What the server said before this view was made, of the root grids of levels: it says nothing twice.)
        for (grid, cube, node) in self.coarse_overrides.in_order() {
            if grid.root_level().is_some() {
                view.set_override(grid, cube, Some(node.clone()));
            }
        }
        TerrainView::Coarse(Box::new(CoarseTerrain { view, detail }))
    }

    /// A view of the terrain as the game says (`None`: bricks and nothing beyond), made with this session's table.
    fn terrain_view(&mut self, detail: Option<CoarseDetail>) -> TerrainView {
        match detail {
            Some(detail) => self.coarse_terrain(detail),
            None => {
                let mut mesher = WorldMesher::new(
                    self.view_settings,
                    self.view_channels.clone(),
                    Arc::clone(&self.block_table),
                );
                if self.occupancy_wanted {
                    mesher.enable_occupancy();
                }
                TerrainView::Bricks(Box::new(mesher))
            }
        }
    }

    /// Makes the view of the terrain what the game says for this level, if it is not that: what the old one drew is taken down (the updates are returned).
    fn follow_level_detail(&mut self, level: LevelIndex) -> Vec<MeshUpdate> {
        let wanted = self
            .client
            .world()
            .world()
            .level_id(level)
            .and_then(G::level_detail);
        let unchanged = match (&self.terrain, &wanted) {
            (TerrainView::Bricks(_), None) => true,
            (TerrainView::Coarse(coarse), Some(detail)) => coarse.detail == *detail,
            _ => false,
        };
        if unchanged {
            return Vec::new();
        }
        let taken_down = self.terrain.reset();
        self.terrain = self.terrain_view(wanted);
        self.watched_center = None;
        self.meshed_level = None;
        taken_down
    }

    /// Makes the session draw the terrain of a planet beyond the bricks round the camera, as the nodes of the planet's generator (`docs/specs/planet-spec.md`, 39e). Done
    /// before anything is drawn, or the planets that are already are made again.
    pub fn enable_grid_detail(&mut self, detail: CoarseDetail) {
        self.grid_detail = Some(detail);
        self.planets.clear();
    }

    /// How far beyond the radius of the view the player watches, so that what is drawn has its neighbours.
    fn watch_margin_bricks(&self) -> i128 {
        match self.terrain {
            TerrainView::Bricks(_) => WATCH_MARGIN_BRICKS,
            TerrainView::Coarse(_) => COARSE_WATCH_MARGIN_BRICKS,
        }
    }

    /// Says how wide the picture is, in pixels (a map is chosen for what the picture sees).
    pub fn set_viewport_width(&mut self, pixels: u32) {
        self.viewport_width = Some(f64::from(pixels.max(1)));
    }

    /// How many pixels high the picture is: a bigger one has smaller pixels, and terrain is drawn finer to match.
    pub fn set_viewport_height(&mut self, pixels: u32) {
        self.viewport_height = pixels.max(1) as f32;
    }

    /// The radius, in bricks, the fog is set for: the distance terrain is drawn to.
    pub fn fog_radius_bricks(&self) -> i128 {
        let distance_in_bricks =
            |detail: &CoarseDetail| (detail.maximum_distance / 32.0).ceil() as i128;
        let terrain = match &self.terrain {
            TerrainView::Bricks(_) => self.view_radius_bricks,
            TerrainView::Coarse(coarse) => {
                distance_in_bricks(&coarse.detail).max(self.view_radius_bricks)
            }
        };
        terrain.max(self.grid_detail.as_ref().map_or(0, distance_in_bricks))
    }

    /// Drops what is kept of a ship that the server has told of again in the other tier since it was drawn (far, or near): its bricks, its nodes and its mesher. The server
    /// does not send a node again that it has sent, and it forgot them when the ship stopped being what it was; and what it sends of the ship now is sent in this tick
    /// or a later one. So it is done as each tick's events are taken in, not when the ships are drawn (which may be after several ticks), or what arrived in between
    /// would be lost with the rest. The nodes held of a ship that is gone are dropped too.
    fn forget_ships_that_changed_tier(&mut self) {
        let ships = self.client.world().grids();
        let changed: Vec<GridId> = self
            .sent_poses
            .keys()
            .copied()
            .filter(|grid| {
                ships
                    .get(*grid)
                    .is_some_and(|ship| ship.far.is_some() != self.sent_far.contains(grid))
            })
            .collect();
        for grid in changed {
            self.coarse_overrides.forget_grid(grid);
            self.grid_mesher.forget_grid(grid);
            self.planets.remove(&grid);
            self.changed_tier.insert(grid);
        }
        for grid in self.coarse_overrides.ships() {
            if ships.get(grid).is_none() {
                self.coarse_overrides.forget_grid(grid);
            }
        }
    }

    /// How many times the cubes the level's terrain is drawn from were chosen again, since the session began (0 where the level is drawn in bricks only): a measure of how
    /// much a moving camera asks of the view.
    pub fn coarse_selections(&self) -> u64 {
        match &self.terrain {
            TerrainView::Coarse(coarse) => coarse.view.selections(),
            TerrainView::Bricks(_) => 0,
        }
    }

    /// What the server is asked for, and what the terrain is drawn with: how fine, as far as the camera sees and the picture is high.
    fn coarse_request(&self, detail: &CoarseDetail) -> SetDetail {
        let tangent = libm::tanf(self.camera.vertical_field_of_view * 0.5);
        SetDetail {
            cell_pixels: detail.cell_pixels,
            pixel_size: (2.0 * tangent / self.viewport_height).clamp(1.0e-6, 1.0),
            bytes_per_second: detail.bytes_per_second,
            fine_radius: u8::try_from(self.view_radius_bricks).unwrap_or(u8::MAX),
            zoom: None,
            places: self.detail_places(),
        }
    }

    /// The cut of the drawn map when it is orthographic ([`Session::map_is_orthographic`]): see [`crate::orthographic_cut`].
    fn orthographic_cut(&self, detail: &CoarseDetail) -> Option<OrthographicCut> {
        let orbit = self.orbit().filter(|_| self.map_is_orthographic())?;
        let aspect = self.viewport_width.map_or(WIDEST_ASSUMED_ASPECT, |width| {
            width / f64::from(self.viewport_height)
        });
        let picture = MapPicture {
            height: orbit.orthographic_height(&self.camera),
            viewport_height: f64::from(self.viewport_height),
            aspect,
            elevation: orbit.elevation,
        };
        Some(orthographic_cut(
            picture,
            detail.cell_pixels,
            detail.maximum_distance,
        ))
    }

    /// The places that are kept ready ([`Session::keep_ready`]) in a grid whose nodes this session draws, in each grid's own coordinates: the server is asked for the nodes
    /// that an edit changes round each, as it is round the camera (`docs/specs/viewpoints-spec.md`, 6.3). A place in another level's terrain, or in a ship that has no
    /// terrain of its own and is not far, is a place nothing is drawn from, and is not asked for.
    pub(crate) fn detail_places(&self) -> Vec<DetailPlace> {
        let ships = self.client.world().grids();
        let draws_the_terrain_of_the_level = matches!(self.terrain, TerrainView::Coarse(_));
        let mut places: Vec<DetailPlace> = Vec::new();
        // (The places kept ready, and where the nodes drawn from the camera that is not the player's own were chosen: the server chooses from those bricks, as the views did.)
        for (grid, brick) in self
            .warm_places_now()
            .into_iter()
            .map(|(grid, place)| (grid, place.brick()))
            .chain(self.drawn_nodes_were_chosen_for())
        {
            let wanted = if grid.root_level().is_some() {
                draws_the_terrain_of_the_level && grid == GridId::root(self.level)
            } else {
                ships
                    .get(grid)
                    .is_some_and(|ship| ship.terrain.is_some() || ship.far.is_some())
            };
            let place = DetailPlace { grid, brick };
            if wanted && !places.contains(&place) {
                places.push(place);
            }
        }
        places.truncate(MAXIMUM_PLACES);
        places
    }

    /// What every block and state of this game looks like and how it fills its cell.
    pub fn block_table(&self) -> &BlockTable {
        &self.block_table
    }

    /// Where every player is, and in which level, as far as the server has said.
    pub fn players(&self) -> &BTreeMap<ClientId, PlayerState> {
        &self.players
    }

    /// Every player in the same level as this one but this one, as the server last said where they
    /// are.
    pub fn other_players(&self) -> impl Iterator<Item = (ClientId, &PlayerPose)> {
        let own = self.client.world().server_info().client;
        let level = self.level();
        self.players
            .iter()
            .filter(move |(client, state)| **client != own && state.level == level)
            .map(|(client, state)| (*client, &state.pose))
    }

    /// Applies the next complete tick the server has sent, if any. Returns whether there was one.
    pub fn advance_one_tick(&mut self) -> Result<bool, ClientError> {
        // (The program's registries grow, if the server appended entries to them in this tick.)
        let seed = self.world_seed;
        let content = &mut self.content;
        let Some(update) = self.client.poll_tick_with(&mut |registry, identifiers| {
            grow_registry::<G>(content, seed, registry, identifiers)
        })?
        else {
            return Ok(false);
        };
        // The players are among the entities and, aboard a ship, where the ship puts them: they are made again when either changed.
        let mut players_changed = false;
        // The lines that were waiting go on after everything else of the tick has been taken in: what the commands they asked
        // for replied is part of it, and is shown before what the lines say now.
        let mut hole_answers: Vec<HoleAnswer> = Vec::new();
        for event in update.events {
            match event {
                ClientEvent::BrickChanged { grid, brick } if grid.root_level().is_some() => {
                    self.terrain.mesher_mut().brick_changed(brick);
                }
                ClientEvent::BrickChanged { grid, brick } => {
                    match self.planets.get_mut(&grid) {
                        // The mesher of a planet makes the bricks from the stored ones and the generator.
                        Some(planet) => planet.brick_changed(brick),
                        None => self.grid_mesher.brick_changed(grid, brick),
                    }
                }
                // Where ships are and which are gone is read from the client's picture when the view is updated.
                ClientEvent::GridsChanged => {
                    players_changed = true;
                    self.forget_ships_that_changed_tier();
                }
                ClientEvent::CommandReply { text } => self.command_replies.push(text),
                ClientEvent::Chat { speaker, text } => {
                    self.chat_lines.push(chat_text(speaker.as_ref(), &text));
                }
                ClientEvent::GameMessage { kind, payload } if kind == LevelChange::kind() => {
                    // The server moved the player. A recording shows the level by what it watches.
                    if self.mode == Mode::Playing
                        && let Ok(LevelChange(id)) = LevelChange::decode(&payload)
                        && let Some(level) = self.client.world().world().level_index(&id)
                    {
                        self.change_level(level);
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == PlayerPlaced::kind() => {
                    // The server says where the player is (they came back to somewhere other than where their program starts the view):
                    // the view goes there, and watches around it. A recording shows where the recorded player was by their entity.
                    if self.mode == Mode::Playing
                        && let Ok(PlayerPlaced(position)) = PlayerPlaced::decode(&payload)
                    {
                        self.camera.position = position;
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == Prompt::kind() => {
                    // A question the server asks. One that cannot be read is dropped (nothing can answer it).
                    if let Ok(prompt) = Prompt::decode(&payload) {
                        self.prompts.push(prompt);
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == UiShow::kind() => {
                    // A screen the server shows, or a new edition of one it showed. One that cannot be read is dropped.
                    if let Ok(show) = UiShow::decode(&payload) {
                        self.screen_shown(show);
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == UiClose::kind() => {
                    if let Ok(UiClose(id)) = UiClose::decode(&payload) {
                        self.forms.retain(|form| form.id != id);
                        self.shown.remove(&id);
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == PromptClosed::kind() => {
                    if let Ok(PromptClosed(id)) = PromptClosed::decode(&payload) {
                        self.prompts.retain(|waiting| waiting.id != id);
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == CoarseNodes::kind() => {
                    // Nodes the server says differ from what the generators make. A message that cannot be read is dropped. They are kept by the session, and given to
                    // the view that draws them, now or when there is one: the server does not say them again.
                    if let Ok(CoarseNodes(updates)) = CoarseNodes::decode(&payload) {
                        for update in updates {
                            self.coarse_overrides.apply(&update);
                            if update.grid.root_level().is_some() {
                                if let TerrainView::Coarse(coarse) = &mut self.terrain {
                                    coarse
                                        .view
                                        .set_override(update.grid, update.cube, update.node);
                                }
                            } else if let Some(planet) = self.planets.get_mut(&update.grid) {
                                planet.set_override(update.cube, update.node);
                            }
                        }
                    }
                }
                ClientEvent::GameMessage { kind, payload } if kind == HoleAnswer::kind() => {
                    // What came of a command a line is waiting for. One that cannot be read is dropped.
                    if let Ok(answer) = HoleAnswer::decode(&payload) {
                        hole_answers.push(answer);
                    }
                }
                ClientEvent::GameMessage { kind, payload } => {
                    // A kind no client plugin handles is another game's, or a message only a server needs.
                    self.client_host.message(&kind, &payload);
                }
                ClientEvent::EntitiesChanged => players_changed = true,
                ClientEvent::WatchedRegionChanged { .. } => {}
                ClientEvent::PackageReplaced { appended, package } => {
                    self.replace_package(&appended, &package)?;
                }
                ClientEvent::PlanetMaterials { planet, materials } => {
                    self.learn_materials(&materials);
                    let ids: Vec<NamespacedId> =
                        materials.into_iter().map(|shown| shown.material).collect();
                    self.place_planet_materials(&planet, &ids);
                }
                ClientEvent::MaterialsMet { materials } => self.learn_materials(&materials),
            }
        }
        if players_changed {
            self.players = self.players_among_the_entities();
        }
        for answer in hole_answers {
            self.hole_answered(answer);
        }
        // (Once, however many messages told of materials.)
        if std::mem::take(&mut self.materials_to_redraw) {
            self.redraw_materials()?;
        }
        let channels = self.client_host.view(self.view_channels.clone());
        self.terrain.mesher_mut().set_channels(channels.clone());
        for planet in self.planets.values_mut() {
            planet.set_channels(channels.clone());
        }
        self.grid_mesher.set_channels(channels);
        if self.mode == Mode::Replaying {
            self.follow_recorded_player();
        } else if G::server_moves_players() {
            self.follow_own_pose();
        }
        self.refresh_pack_check();
        Ok(true)
    }

    /// What loading the packs this client holds made of the package the server sent: see [`PackCheck`]. It is made once the client holds every pack the server listed,
    /// at the end of a tick, and again when the list or the package changes. The client draws with the server's package whatever it says.
    pub fn pack_check(&self) -> &PackCheck {
        &self.pack_check
    }

    /// The words to tell the player if the check of the packs found that they do not make the package the server sent, once for each time it found that, else `None`.
    /// A program prints it where the player will see it: a mismatch is a loader, a schema or an order that differs between this program and the server's, or a server
    /// whose package is not what its packs make, and it is **not hidden**.
    pub fn take_pack_check_report(&mut self) -> Option<String> {
        if self.pack_check_reported {
            return None;
        }
        let PackCheck::Disagrees(lines) = &self.pack_check else {
            return None;
        };
        self.pack_check_reported = true;
        Some(format!(
            "the packs of this server do not make the package it sent, which is drawn as it sent it: {}",
            lines.join("; ")
        ))
    }

    fn refresh_pack_check(&mut self) {
        let packs = self.client.packs();
        if !packs.is_complete() {
            self.pack_check = PackCheck::Waiting;
            self.pack_check_for = None;
            return;
        }
        let key = (
            packs
                .listed()
                .iter()
                .map(PackListing::root)
                .collect::<Vec<_>>(),
            packs.whole(),
            self.package_version,
        );
        if self.pack_check_for.as_ref() == Some(&key) {
            return;
        }
        self.pack_check = if packs.whole() {
            self.load_the_packs_held()
        } else {
            PackCheck::NotApplicable
        };
        self.pack_check_reported = false;
        self.pack_check_for = Some(key);
    }

    /// Loads the packs this client holds, over its own copy of the game, and compares what that makes with the package the server sent.
    fn load_the_packs_held(&self) -> PackCheck {
        let mut raw = Vec::new();
        for held in self.client.packs().held() {
            match data_packs::read_archive(&held.id, &held.archive) {
                Ok(pack) => raw.push(pack),
                Err(errors) => {
                    return PackCheck::Disagrees(vec![format!(
                        "the pack {} cannot be read here: {errors}",
                        held.id
                    )]);
                }
            }
        }
        let mut local = G::new_content();
        if !raw.is_empty()
            && let Err(errors) = local.apply_packs(&raw)
        {
            return PackCheck::Disagrees(vec![format!(
                "the packs cannot be loaded here: {errors}"
            )]);
        }
        // Blocks the game makes from their names (materials) are in no pack.
        let names: Vec<NamespacedId> = self
            .sent_package
            .blocks
            .iter()
            .map(|(identifier, _)| identifier.clone())
            .collect();
        local.define_blocks(&names);
        let lines = differences(&self.sent_package, &local.package_data());
        if lines.is_empty() {
            PackCheck::Agrees
        } else {
            PackCheck::Disagrees(lines)
        }
    }

    /// What the program must do after the package was replaced: draw with the new palette and pictures (`view::configure_renderer`). True once for each replacement.
    pub fn take_package_replaced(&mut self) -> bool {
        std::mem::take(&mut self.package_replaced)
    }

    /// Keeps the visible traits the server told, to draw the materials with.
    fn learn_materials(&mut self, materials: &[ShownMaterial]) {
        for shown in materials {
            if !shown.traits.is_empty()
                && self.material_traits.get(&shown.material) != Some(&shown.traits)
            {
                self.material_traits
                    .insert(shown.material.clone(), shown.traits.clone());
                self.materials_to_redraw = true;
            }
        }
    }

    /// Draws the pictures again, from the package as the server sent it and the traits there are now.
    fn redraw_materials(&mut self) -> Result<(), ClientError> {
        let mut package = self.sent_package.clone();
        self.content
            .draw_pictures(&mut package, &self.material_traits);
        self.draw_with(package)
    }

    /// The server told the materials of a planet: this program's copy of the planet's generator is told which blocks to put in its slots, so that the ground made
    /// here is the server's, and what was meshed of the planet is dropped to be made again. Materials whose blocks this program does not have, and a planet it
    /// cannot place them in, are said and left: the ground is drawn without them.
    fn place_planet_materials(&mut self, planet: &NamespacedId, materials: &[NamespacedId]) {
        let blocks: Option<Vec<u32>> = self
            .content
            .registries()
            .iter()
            .find(|(kind, _)| *kind == self.package.block_registry)
            .and_then(|(_, registry)| {
                materials
                    .iter()
                    .map(|material| registry.raw_id_of(material))
                    .collect()
            });
        let placed =
            blocks.is_some_and(|blocks| self.client.place_planet_materials(planet, &blocks));
        if !placed {
            eprintln!(
                "warning: the materials of {planet} cannot be placed in this program's copy of it"
            );
            return;
        }
        // The ground of the planet was made without them, if it was made at all: it is taken down, as a ship that changed tier is, and made again.
        let world = self.client.world();
        let generators = world.world().main().terrain.generators();
        let ground: Vec<GridId> = world
            .grids()
            .iter()
            .filter(|(_, ship)| {
                ship.terrain.is_some_and(|terrain| {
                    generators
                        .entry(terrain.generator)
                        .is_some_and(|entry| entry.identifier() == planet)
                })
            })
            .map(|(id, _)| id)
            .collect();
        for grid in ground {
            if self.planets.remove(&grid).is_some() {
                self.changed_tier.insert(grid);
            }
        }
    }

    /// The server replaced the package (`ServerMessage::PackageReplaced`, `docs/specs/package-replacement-spec.md`): the table and the settings that follow the game are made
    /// again from the new one, and the meshes too unless the new table draws every block there was as the old did (blocks were appended, or only colours changed).
    /// Everything is built beside what there is and swapped in only if all of it is good; if not, the session is as it was and the error says why (the server checks a
    /// reload before it sends it, so this is a bug, and the session stops).
    fn replace_package(
        &mut self,
        appended: &[protocol::RegistryAdditions],
        bytes: &[u8],
    ) -> Result<(), ClientError> {
        let refuse = |reason: String| ClientError::PackageReplacement(reason);
        let sent_package = PackageData::decode(bytes)
            .map_err(|error| refuse(format!("the package cannot be read: {error}")))?;
        let mut package = sent_package.clone();
        self.content
            .draw_pictures(&mut package, &self.material_traits);
        if package.block_registry != self.package.block_registry {
            return Err(refuse(format!(
                "the package is for the block registry {}, and the world's is {}",
                package.block_registry, self.package.block_registry
            )));
        }
        // Appended only: every block there was is still there, and the new ones are exactly the ones appended to the block registry.
        let old: BTreeSet<&NamespacedId> = self.package.blocks.iter().map(|(id, _)| id).collect();
        let new: BTreeSet<&NamespacedId> = package.blocks.iter().map(|(id, _)| id).collect();
        if let Some(gone) = old.difference(&new).next() {
            return Err(refuse(format!(
                "the new package no longer lists the block {gone}, and a registry only grows"
            )));
        }
        let listed: BTreeSet<&NamespacedId> = appended
            .iter()
            .filter(|additions| additions.registry == package.block_registry)
            .flat_map(|additions| &additions.identifiers)
            .collect();
        let added: BTreeSet<&NamespacedId> = new.difference(&old).copied().collect();
        if let Some(difference) = listed.symmetric_difference(&added).next() {
            return Err(refuse(format!(
                "the blocks the new package adds are not the ones appended to the registry ({difference} is in one and not the other)"
            )));
        }
        let ambient_light = package.ambient_light;
        self.draw_with(package)?;
        if self.settings.ambient_light == self.settings.default_ambient_light {
            self.settings.ambient_light = ambient_light;
        }
        self.settings.default_ambient_light = ambient_light;
        self.sent_package = sent_package;
        self.package_version += 1;
        Ok(())
    }

    /// Draws with `package` (a server's, with this program's pictures in it) from now on: the table and the channels the meshes are made with are made from it, and
    /// the meshes are made again unless it draws every block there was as before. Nothing changes if it cannot be drawn with.
    fn draw_with(&mut self, package: PackageData) -> Result<(), ClientError> {
        let refuse = |reason: String| ClientError::PackageReplacement(reason);
        let table = {
            let registries = self.content.registries();
            let numbering = registries
                .iter()
                .find(|(kind, _)| *kind == package.block_registry)
                .map(|(_, registry)| *registry)
                .ok_or_else(|| {
                    refuse(
                        PackageError::NoBlockRegistry(package.block_registry.clone()).to_string(),
                    )
                })?;
            package
                .block_table_numbered_by(numbering)
                .map_err(|error| refuse(PackageError::from(error).to_string()))?
        };
        check_materials(&table).map_err(|error| refuse(error.to_string()))?;
        let view_channels = package
            .view_channels(self.client.world().world().main().overrides.layout())
            .map_err(|error| refuse(error.to_string()))?;

        let interface = self
            .interface_of(&package)
            .map_err(|error| refuse(PackageError::Screens(error).to_string()))?;

        // All of it is good: swap.
        self.interface = interface;
        self.package = package;
        self.draw_screens_again();
        let keeps_the_meshes =
            view_channels == self.view_channels && table.keeps_the_meshes_of(&self.block_table);
        self.block_table = Arc::new(table);
        self.view_channels = view_channels;
        if keeps_the_meshes {
            self.give_the_meshers_the_table();
        } else {
            self.make_the_meshes_again();
        }
        self.package_replaced = true;
        Ok(())
    }

    /// The meshes there are stay: they are what the new table would make (`BlockTable::keeps_the_meshes_of`). What is meshed from now on is meshed with it.
    fn give_the_meshers_the_table(&mut self) {
        let table = &self.block_table;
        self.terrain.mesher_mut().set_block_table(Arc::clone(table));
        for planet in self.planets.values_mut() {
            planet.set_block_table(Arc::clone(table));
        }
        self.grid_mesher.set_block_table(Arc::clone(table));
    }

    /// The meshes were made with a table that draws otherwise than the new one: the terrain's are taken down and made again around the camera, and the ships and planets
    /// are told to the renderer again.
    fn make_the_meshes_again(&mut self) {
        let detail = match &self.terrain {
            TerrainView::Bricks(_) => None,
            TerrainView::Coarse(coarse) => Some(coarse.detail),
        };
        let mut taken_down = self.terrain.reset();
        self.terrain = self.terrain_view(detail);
        let known: BTreeSet<GridId> = self
            .sent_poses
            .keys()
            .chain(self.planets.keys())
            .copied()
            .collect();
        taken_down.extend(known.into_iter().map(MeshUpdate::RemoveGrid));
        self.sent_poses.clear();
        self.sent_ground.clear();
        self.planets.clear();
        self.grid_mesher =
            GridMesher::new(self.view_channels.clone(), Arc::clone(&self.block_table));
        if self.occupancy_wanted {
            self.grid_mesher.enable_occupancy();
        }
        // (A new mesher knows no brick: the ones the client holds of each ship are told to it.)
        for (id, ship) in self.client.world().grids().iter() {
            if ship.terrain.is_none() {
                for (brick, _) in ship.voxels.bricks() {
                    self.grid_mesher.brick_changed(id, brick);
                }
            }
        }
        self.pending_updates.extend(taken_down);
    }

    /// The players among the entities the client was told of: the ones whose entity says whose it is, where
    /// it is and which way it looks.
    fn players_among_the_entities(&self) -> BTreeMap<ClientId, PlayerState> {
        let kind = player_kind();
        self.client
            .world()
            .entities()
            .iter()
            .filter(|entity| entity.kind == kind)
            .filter_map(|entity| {
                let PlayerClient(client) = entity.component().ok()??;
                let PlayerLook { yaw, pitch } = entity.component().ok()??;
                // Where they are in the world: aboard a ship, where the ship puts them (a ship the client has not been told of puts
                // them nowhere it knows, and they are left out).
                let (level, position, orientation) =
                    self.client.world().entity_in_the_world(entity)?;
                let pose = PlayerPose {
                    position,
                    yaw,
                    pitch,
                };
                Some((
                    client,
                    PlayerState {
                        pose,
                        level,
                        frame_rotation: pose.frame_rotation_of(orientation),
                    },
                ))
            })
            .collect()
    }

    /// The entities the plugins draw as boxes, as the renderer is told of them: those of the player's level
    /// the server has told of, in order of identifier.
    pub fn entity_boxes(&self) -> Vec<renderer::EntityBox> {
        self.client
            .world()
            .entities()
            .iter()
            .filter_map(|entity| {
                let appearance = self.client_host.appearance_of(entity)?;
                // (Aboard a ship an entity is where the ship puts it; a box or a ball stays upright in the world, and a cylinder, which has a length, is turned as its ship and it are.)
                let (position, orientation) = match self.drawn_grid_poses.get(&entity.pose.grid) {
                    Some(pose) => {
                        pose.place_in_world(entity.pose.position, entity.pose.orientation)?
                    }
                    None => {
                        let (_, position, orientation) =
                            self.client.world().entity_in_the_world(entity)?;
                        (position, orientation)
                    }
                };
                Some(renderer::EntityBox {
                    position: position.translated(appearance.centre_offset),
                    size: appearance.size,
                    material: appearance.material,
                    shape: appearance.shape,
                    orientation: match appearance.shape {
                        renderer::EntityShape::Cylinder => orientation,
                        renderer::EntityShape::Box | renderer::EntityShape::Ball => {
                            Orientation::IDENTITY
                        }
                    },
                })
            })
            .collect()
    }

    /// Where the server last said this player is, if it has said.
    pub fn own_server_position(&self) -> Option<WorldPosition> {
        let own = self.client.world().server_info().client;
        self.players.get(&own).map(|state| state.pose.position)
    }

    /// The turn of the room the server last said this player's angles are measured in (the ship they are aboard, turned as they are in it), if it has said.
    pub fn own_server_frame_rotation(&self) -> Option<Orientation> {
        let own = self.client.world().server_info().client;
        self.players.get(&own).map(|state| state.frame_rotation)
    }

    /// Where the server last said this player is and which way they look, if it has said.
    pub fn own_server_pose(&self) -> Option<PlayerPose> {
        let own = self.client.world().server_info().client;
        self.players.get(&own).map(|state| state.pose)
    }

    /// In a game where the server moves players, the camera is where the server says the player is, in the room the server says their
    /// angles are measured in (the way they face is their own, unless the server sets the view too).
    fn follow_own_pose(&mut self) {
        let own = self.client.world().server_info().client;
        if let Some(state) = self.players.get(&own) {
            self.camera.position = state.pose.position;
            self.camera.frame_rotation = frame_of(state.frame_rotation);
            if G::server_sets_view() {
                self.camera.yaw = state.pose.yaw;
                self.camera.pitch = state.pose.pitch;
            }
        }
    }

    /// Sends the server a line of text as a command; its answer arrives with a later tick (see
    /// [`Session::take_command_replies`]). A replay asks for nothing, so it sends nothing.
    pub fn send_command(&mut self, text: &str) {
        if self.mode != Mode::Playing {
            return;
        }
        let _ = self.client.send_command(text);
    }

    /// Sends the server a line of chat, for every player to read (it comes back, to the speaker too, with a later tick: see
    /// [`Session::take_chat_lines`]). A replay says nothing to anyone.
    pub fn send_chat(&mut self, text: &str) {
        if self.mode != Mode::Playing {
            return;
        }
        let _ = self.client.send_chat(text);
    }

    /// The lines of chat that have arrived since this was last called, oldest first, as they read on the screen.
    pub fn take_chat_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.chat_lines)
    }

    /// The answers to commands that have arrived since this was last called, oldest first.
    pub fn take_command_replies(&mut self) -> Vec<String> {
        std::mem::take(&mut self.command_replies)
    }

    /// Applies every tick that has arrived. Returns how many.
    pub fn advance(&mut self) -> Result<usize, ClientError> {
        let mut ticks = 0;
        while self.advance_one_tick()? {
            ticks += 1;
        }
        Ok(ticks)
    }

    fn follow_recorded_player(&mut self) {
        let own = self.client.world().server_info().client;
        if let Some(state) = self.players.get(&own) {
            self.camera.position = state.pose.position;
            self.camera.frame_rotation = frame_of(state.frame_rotation);
            self.camera.yaw = state.pose.yaw;
            self.camera.pitch = state.pose.pitch;
        }
    }

    /// Keeps the watched region around the camera, and the meshes around it up to date. Returns what
    /// the renderer must change.
    pub fn update_view(&mut self) -> Vec<MeshUpdate> {
        // What the picture is made from is the drawn camera's; what the server is told of is the player's body. A camera that is not the player's eyes may go a way from where
        // the cubes were chosen before they are chosen again (it crosses a brick every frame when it goes round a map).
        let drawn = self.drawn_camera();
        let drawn_place = self.drawn_viewer();
        let tolerance = if self.view_mode() == ViewMode::Body {
            0.0
        } else {
            MAP_RESELECT_TOLERANCE
        };
        let center = self.camera.position.brick();
        let warm = self.warm_places_now();
        // The places that are not the body's but are drawn or kept ready, in the level's own terrain, are watched as well, as free regions (a planet's bricks are all known of
        // whenever it is: see `docs/specs/viewpoints-spec.md`, 6.3): the one kept ready, and the one that is drawn when it is not the player's own.
        let mut free_centres: Vec<BrickCoordinate> = Vec::new();
        let beside_the_body = warm
            .get(&GridId::root(self.level))
            .map(|place| place.brick())
            .into_iter()
            .chain((self.view_mode() != ViewMode::Body).then(|| drawn_place.brick()));
        for place in beside_the_body {
            if place != center && !free_centres.contains(&place) {
                free_centres.push(place);
            }
        }
        if self.mode == Mode::Playing
            && self.watched_center.as_ref() != Some(&(self.level, center, free_centres.clone()))
        {
            let radius = (self.view_radius_bricks + self.watch_margin_bricks()) as u32;
            // A closed connection shows up in the next `advance`, which reports it.
            let _ = self.client.watch_with_free(
                self.level,
                BrickBox::around(center, radius),
                free_centres
                    .iter()
                    .map(|&place| BrickBox::around(place, radius))
                    .collect(),
            );
            self.watched_center = Some((self.level, center, free_centres));
        }
        let mut updates = std::mem::take(&mut self.pending_updates);
        if self.follows_level_detail
            && let Some((level, _)) = self.client.world().watched_level()
        {
            updates.extend(self.follow_level_detail(level));
        }
        let Some((level, data)) = self.client.world().watched_level() else {
            return updates;
        };
        if self.meshed_level != Some(level) {
            // Another level's bricks have nothing to do with the ones the meshes are of.
            updates.extend(self.terrain.reset());
            self.meshed_level = Some(level);
        }
        let request = match &self.terrain {
            TerrainView::Coarse(coarse) => Some(self.coarse_request(&coarse.detail)),
            TerrainView::Bricks(_) => None,
        };
        let orthographic = match &self.terrain {
            TerrainView::Coarse(coarse) => self.orthographic_cut(&coarse.detail),
            TerrainView::Bricks(_) => None,
        };
        match (&mut self.terrain, &request) {
            (TerrainView::Coarse(coarse), Some(request)) => {
                let settings = lod_settings_of(request, &coarse.detail);
                // (What is drawn of an orthographic map is chosen by the cut; what is kept ready is the body's, by distance, as it was.)
                let drawn_settings = LodSettings {
                    orthographic,
                    ..settings
                };
                coarse
                    .view
                    .set_release_warm_pictures(self.settings.release_map_pictures);
                coarse.view.set_reselect_tolerance(tolerance);
                coarse.view.set_warm_viewpoint(
                    warm.get(&GridId::root(level))
                        .map(|&viewer| Viewpoint { viewer, settings }),
                );
                updates.extend(coarse.view.update(
                    GridId::root(level),
                    data,
                    drawn_place,
                    &drawn_settings,
                ));
                if let Some(report) = coarse.view.take_stall_report() {
                    eprintln!("warning: {report}");
                }
            }
            (terrain, _) => {
                updates.extend(terrain.mesher_mut().update(data, drawn.position.brick()))
            }
        }
        // What the server is asked is how the level is drawn if it is drawn in nodes, and otherwise how the planets are, if they are.
        let planets = self.grid_detail.map(|detail| self.coarse_request(&detail));
        if let Some(request) = request.or(planets) {
            self.ask_for_coarse_nodes(request);
        }
        updates.extend(self.ship_updates());
        updates
    }

    /// Tells the server how the terrain is drawn, when that is not what it was told last. A replay asks for nothing.
    fn ask_for_coarse_nodes(&mut self, request: SetDetail) {
        if self.asked.as_ref() == Some(&request) {
            return;
        }
        if self.mode == Mode::Playing {
            self.send_game_message(SetDetail::kind(), request.encode());
        }
        self.asked = Some(request);
    }

    /// What the renderer must change for the ships: the ones that are gone, the ones that moved, and the bricks that were meshed.
    fn ship_updates(&mut self) -> Vec<MeshUpdate> {
        let drawn = self.drawn_camera();
        let tolerance = if self.view_mode() == ViewMode::Body {
            0.0
        } else {
            MAP_RESELECT_TOLERANCE
        };
        let warm = self.warm_places_now();
        let ships = self.client.world().grids();
        let mut updates = Vec::new();
        // (A ship that is told of again as far, or near, is another picture of it: taken down whole and made afresh.)
        let gone: Vec<GridId> = self
            .sent_poses
            .keys()
            .filter(|id| ships.get(**id).is_none())
            .chain(self.changed_tier.iter())
            .copied()
            .collect();
        self.changed_tier.clear();
        for id in gone {
            self.sent_poses.remove(&id);
            self.sent_ground.remove(&id);
            self.sent_far.remove(&id);
            self.drawn_grid_poses.remove(&id);
            // (A ship that changed tier had its bricks forgotten as the events came in, and those that came after are the new ones.)
            if ships.get(id).is_none() {
                self.grid_mesher.forget_grid(id);
            }
            // (Dropping its mesher ends its threads; the renderer drops the ship whole.)
            self.planets.remove(&id);
            updates.push(MeshUpdate::RemoveGrid(id));
        }
        for (id, ship) in ships.iter() {
            // (Before its pose: the renderer holds a grid that is ground as it holds terrain, whatever else it is told of it.)
            if ship.terrain.is_some() && self.sent_ground.insert(id) {
                updates.push(MeshUpdate::GridIsGround(id));
            }
            if ship.far.is_some() {
                self.sent_far.insert(id);
            }
            if self.sent_poses.get(&id) != Some(&ship.pose) {
                self.sent_poses.insert(id, ship.pose);
                updates.push(MeshUpdate::GridPose {
                    grid: id,
                    pose: ship.pose,
                });
            }
        }
        // The planets: the bricks around the camera, in the planet's own coordinates, made from its generator and the bricks the server stored; and the nodes of
        // its generator beyond them, if the game draws them.
        let detail = self.grid_detail.map(|detail| {
            let request = self.coarse_request(&detail);
            (detail, lod_settings_of(&request, &detail))
        });
        let world = self.client.world().world();
        for (id, ship) in ships.iter() {
            // A planet is drawn from its generator, and a far ship (no brick, no generator) from the nodes the server sends, and from them only: none without a game that
            // draws in detail.
            if ship.terrain.is_none() && (ship.far.is_none() || detail.is_none()) {
                continue;
            }
            // (Where the ship is drawn and not where it was last told to be: the camera it is compared with is carried on between the ticks too.)
            let pose = self.drawn_grid_poses.get(&id).copied().unwrap_or(ship.pose);
            let Some(local) = pose.world_to_local(drawn.position) else {
                continue;
            };
            // A planet too far off for anything of it to be drawn has no mesher: the work of one is the same however far it is.
            if let Some(terrain) = ship.terrain {
                let nearest = warm
                    .get(&id)
                    .into_iter()
                    .chain([&local])
                    .map(|&place| voxels_from(terrain.extent, place))
                    .fold(f64::INFINITY, f64::min);
                let drawn_to = detail
                    .map_or(0.0, |(detail, _)| detail.maximum_distance)
                    .max(
                        (self.view_radius_bricks + 1) as f64
                            * voxel_space::BRICK_EDGE_LENGTH as f64,
                    );
                let held = self.planets.contains_key(&id);
                let out_of_reach = drawn_to * if held { PLANET_LET_GO_BEYOND } else { 1.0 };
                if nearest > out_of_reach {
                    if let Some(mut planet) = self.planets.remove(&id) {
                        updates.extend(planet.reset());
                        self.let_go_occupancy.extend(
                            planet
                                .take_occupancy_updates()
                                .into_iter()
                                .map(|(coordinate, change)| (id, coordinate, change)),
                        );
                    }
                    continue;
                }
            }
            // (No brick of a far ship is ever drawn: the ball of bricks round the viewer has no radius. And it is meshed from nodes the server made, a few at a time: one
            // thread, not a pool for each of up to sixteen ships.)
            let view_settings = if ship.far.is_some() {
                ViewSettings {
                    view_radius_bricks: 0,
                    worker_count: FAR_SHIP_WORKERS,
                }
            } else {
                self.view_settings
            };
            let planet = self.planets.entry(id).or_insert_with(|| {
                let mesher = match detail {
                    Some((detail, settings)) => ShipTerrainMesher::with_detail(
                        id,
                        view_settings,
                        self.view_channels.clone(),
                        Arc::clone(&self.block_table),
                        LodConfig {
                            unlit: detail.unlit,
                            worker_count: view_settings.worker_count,
                        },
                        settings,
                    ),
                    None => ShipTerrainMesher::new(
                        id,
                        view_settings,
                        self.view_channels.clone(),
                        Arc::clone(&self.block_table),
                    ),
                };
                let mut mesher = if self.occupancy_wanted {
                    mesher.with_occupancy()
                } else {
                    mesher
                };
                mesher.hold_hidden_pictures(self.held_picture_budget);
                // (What the server said of the planet before its mesher was made: it says nothing twice.)
                // (The cubes it said are empty too: a far ship waits to be told.)
                self.coarse_overrides
                    .tell_of_a_grid(id, |cube, node| mesher.set_override(cube, node));
                mesher
            });
            if let Some((_, settings)) = detail {
                planet.set_detail(settings);
            }
            planet.set_release_warm_pictures(self.settings.release_map_pictures);
            planet.set_reselect_tolerance(tolerance);
            planet.keep_ready(warm.get(&id).copied());
            let source = match (ship.terrain, ship.far) {
                (Some(terrain), _) => {
                    let generator = world
                        .main()
                        .terrain
                        .generators()
                        .entry(terrain.generator)
                        .and_then(|entry| entry.content().cloned());
                    ShipTerrainSource::new(&ship.voxels, generator, terrain.extent)
                }
                (None, Some(bounds)) => ShipTerrainSource::far(&ship.voxels, bounds),
                (None, None) => unreachable!("a ship that is neither was left out above"),
            };
            updates.extend(planet.update(&source, local));
            if let Some(report) = planet.take_stall_report() {
                eprintln!("warning: the planet {id:?}: {report}");
            }
        }
        // (The stored bricks of a planet are meshed with the rest of it, by its own mesher.)
        updates.extend(self.grid_mesher.update(
            |id| {
                ships
                    .get(id)
                    .filter(|ship| ship.terrain.is_none())
                    .map(|ship| &ship.voxels)
            },
            SHIP_BRICKS_PER_UPDATE,
        ));
        updates
    }

    /// Runs until the world around the camera is fully loaded and meshed (the places of ships are no part of that: they may change in every tick), returning every
    /// mesh change on the way. `step_server` is called between rounds, and is where a program that ticks
    /// its own server steps it. A replay is not advanced: it stays at the tick it is at.
    pub fn settle(
        &mut self,
        mut step_server: impl FnMut(),
    ) -> Result<Vec<MeshUpdate>, SessionError> {
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut all_updates = Vec::new();
        let mut quiet_rounds = 0;
        loop {
            step_server();
            if self.mode == Mode::Playing {
                self.advance()?;
            }
            let updates = self.update_view();
            let loaded = match self.mode {
                Mode::Replaying => true,
                Mode::Playing => self
                    .client
                    .world()
                    .watched()
                    .is_some_and(|(level, _)| level == self.level),
            };
            // (A ship that moves, or a planet on a rail, is told of in every tick: where something is says nothing of whether the world around the camera is loaded.)
            let only_poses = updates
                .iter()
                .all(|update| matches!(update, MeshUpdate::GridPose { .. }));
            if only_poses
                && loaded
                && self.terrain.is_settled()
                && self.planets.values().all(ShipTerrainMesher::is_settled)
            {
                quiet_rounds += 1;
            } else {
                quiet_rounds = 0;
            }
            all_updates.extend(updates);
            if quiet_rounds >= 5 {
                return Ok(all_updates);
            }
            if Instant::now() > deadline {
                return Err(SessionError::LoadingTimedOut);
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Says where a ship (or a planet) is drawn, which while a window carries it on between the ticks ([`crate::following`]) is not where the server last said it was. What is
    /// compared with the camera, which is carried on too, goes by it: what the crosshair meets, where the bricks and nodes of a planet are made from, what the map goes round.
    pub fn set_drawn_grid_pose(&mut self, grid: GridId, pose: GridPose) {
        self.drawn_grid_poses.insert(grid, pose);
    }

    /// Where a ship is drawn: where it was said to be (`told`), if nothing carries it on.
    fn drawn_grid_pose(&self, grid: GridId, told: GridPose) -> GridPose {
        self.drawn_grid_poses.get(&grid).copied().unwrap_or(told)
    }

    /// Tells the server where the player is, if that changed since the last time.
    pub fn send_pose(&mut self) {
        if self.mode != Mode::Playing {
            return;
        }
        // A server that moves players is the one that says where they are; the player says which way
        // they face, with no keys held (the window sends what is held itself).
        if G::server_moves_players() {
            if let Some(message) = G::movement_message(&HashSet::new(), &self.camera)
                && self.last_movement_sent.as_ref() != Some(&message)
            {
                let _ = self
                    .client
                    .send_game_message(message.0.clone(), message.1.clone());
                self.last_movement_sent = Some(message);
            }
            return;
        }
        let pose = PlayerPose {
            position: self.camera.position,
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
        };
        if self.last_pose_sent != Some(pose) {
            let _ = self
                .client
                .send_game_message(PoseReport::kind(), PoseReport(pose).encode());
            self.last_pose_sent = Some(pose);
        }
    }

    /// Whether a voxel of a ship holds anything that fills any part of it. What was not sent is empty.
    fn ship_voxel_is_solid(&self, voxels: &Grid, voxel: VoxelCoordinate) -> bool {
        let block = voxels.get(self.view_channels.blocks, voxel);
        let state = self
            .view_channels
            .states
            .map_or(0, |channel| voxels.get(channel, voxel));
        let orientation = self
            .view_channels
            .orientations
            .map_or(0, |channel| voxels.get(channel, voxel));
        let model = self.block_table.model_of(block, state, orientation);
        self.block_table.is_solid(model)
    }

    /// How many planets (ships with terrain) the session is making the bricks of.
    #[cfg(test)]
    pub(crate) fn planet_count(&self) -> usize {
        self.planets.len()
    }

    /// The block and state in the voxel a target is of, if the client knows them.
    pub(crate) fn target_content_of(&self, hit: &RayHit) -> Option<(u32, u32)> {
        if hit.grid.root_level().is_some() {
            return Some((
                self.mesher().material_at(hit.voxel)?,
                self.mesher().state_at(hit.voxel)?,
            ));
        }
        if let Some(planet) = self.planets.get(&hit.grid) {
            return Some((planet.material_at(hit.voxel)?, planet.state_at(hit.voxel)?));
        }
        let voxels = &self.client.world().grids().get(hit.grid)?.voxels;
        Some((
            voxels.get(self.view_channels.blocks, hit.voxel),
            self.view_channels
                .states
                .map_or(0, |channel| voxels.get(channel, hit.voxel)),
        ))
    }

    /// Sends the server a message for the game. A replay asks for nothing, so it sends nothing.
    pub fn send_game_message(&mut self, kind: NamespacedId, payload: Vec<u8>) {
        if self.mode != Mode::Playing {
            return;
        }
        // A closed connection shows up in the next `advance`, which reports it.
        let _ = self.client.send_game_message(kind, payload);
    }

    /// The client half of a plugin, if the game has one of this type.
    pub fn client_plugin<P: ClientPlugin>(&self) -> Option<&P> {
        self.client_plugins
            .iter()
            .find_map(|plugin| (&**plugin as &dyn std::any::Any).downcast_ref::<P>())
    }

    /// What the window's own commands change.
    pub fn settings(&self) -> &ClientSettings {
        &self.settings
    }

    /// What the window's own commands change, for the shell to put right (a reload gives it the packs read again).
    pub fn settings_mut(&mut self) -> &mut ClientSettings {
        &mut self.settings
    }

    /// What `.reload` asked for since the last time this was called (see [`ClientSettings::reload_requested`]).
    pub fn take_reload_request(&mut self) -> Option<Option<String>> {
        self.settings.reload_requested.take()
    }

    /// What `.paint` asked for since the last time this was called (see [`ClientSettings::paint_requested`]).
    pub fn take_paint_request(&mut self) -> Option<crate::client_commands::PaintRequest> {
        self.settings.paint_requested.take()
    }

    /// Tells the session which shader packs the player has (`.shader` chooses among them), which is chosen to start with (`None`: the game's own), and what the player chose of
    /// the settings of each (read from the files next to them).
    pub fn offer_shader_packs(
        &mut self,
        packs: Vec<crate::shader_packs::ShaderPackName>,
        chosen: Option<String>,
        choices: crate::shader_pack_settings::PackChoices,
    ) {
        self.settings.shader_packs = packs;
        self.settings.shader_pack = chosen;
        self.settings.pack_settings = choices;
    }

    /// Goes back to the game's own shader, for a pack or a value the graphics card did not take (which of them it was is not known), and forgets what was chosen of the settings of
    /// the shader that was refused ([`ClientSettings::forget_the_refused_shader`]; the shell's files forget it too). The game's own shader at its defaults is known to draw.
    pub fn reject_shader_pack(&mut self) {
        self.settings.forget_the_refused_shader();
    }

    /// The sun of the level the player is in and the time of day by the world's clock, if the game has a sun there.
    fn sun_by_the_clock(&self) -> Option<(crate::sun::Sun, f64)> {
        let world = self.client.world();
        let sun = G::sun(world.world().level_id(self.level())?)?;
        let hours = sun.hours_at(world.sky_date(), world.server_info().ticks_per_second);
        Some((sun, hours))
    }

    /// The balls the sun is hidden by, in the level the player is in: the solid core of each planet the client knows of (a ship with terrain whose generator has one),
    /// where the planet is now.
    fn planet_cores(&self) -> Vec<SunOccluder> {
        let level = self.level();
        let world = self.client.world();
        world
            .grids()
            .iter()
            .filter(|(_, grid)| grid.level == level)
            .filter_map(|(id, grid)| {
                let terrain = grid.terrain?;
                let entry = world
                    .world()
                    .main()
                    .terrain
                    .generators()
                    .entry(terrain.generator)?;
                // (A star is not in the way of its own light.)
                if self
                    .package
                    .body_looks
                    .get(entry.identifier())
                    .is_some_and(|look| look.shines)
                {
                    return None;
                }
                let core = entry.content()?.solid_core()?;
                let centre = self
                    .drawn_grid_pose(id, grid.pose)
                    .local_to_world(position_of_voxels(core.centre))?;
                Some(SunOccluder::Ball {
                    centre,
                    radius: core.radius as f32,
                })
            })
            .collect()
    }

    /// The bodies of the level watched, as they are drawn now: the ships with terrain whose generator is that of a body the server told of.
    fn bodies_of_the_level(&self) -> Vec<distant::Body> {
        let level = self.level();
        let world = self.client.world();
        let generators = world.world().main().terrain.generators();
        world
            .grids()
            .iter()
            .filter(|(_, grid)| grid.level == level)
            .filter_map(|(id, grid)| {
                let terrain = grid.terrain?;
                let entry = generators.entry(terrain.generator)?;
                let look = *self.package.body_looks.get(entry.identifier())?;
                let core = entry.content()?.solid_core()?;
                let pose = self.drawn_grid_pose(id, grid.pose);
                let centre = pose.local_to_world(position_of_voxels(core.centre))?;
                // Where a point one radius along its +y is, from its middle: the way its axis points.
                let [x, y, z] = core.centre;
                let along = pose
                    .local_to_world(position_of_voxels([x, y + core.radius, z]))?
                    .relative_to(centre)
                    .map(|part| part / core.radius);
                Some(distant::Body {
                    centre,
                    axis: along,
                    radius: core.radius,
                    look,
                    ground_is_drawn: self
                        .planets
                        .get(&id)
                        .is_some_and(ShipTerrainMesher::has_shown_the_planet),
                })
            })
            .collect()
    }

    /// The bodies to paint on the sky of the next picture, farthest first: those of the level whose ground is not drawn. None in a view without perspective, where every
    /// pixel looks the same way.
    pub fn distant_bodies(&self) -> Vec<DistantBody> {
        let camera = self.drawn_camera();
        if camera.is_orthographic() {
            return Vec::new();
        }
        let view = self.sun_view();
        let sun = view.as_ref().map_or([0.0, 1.0, 0.0], |view| view.direction);
        let mut painted = distant::to_paint(camera.position, &self.bodies_of_the_level(), sun);
        let sunset = view.map_or(0.0, |view| view.sunset);
        for body in painted.iter_mut().filter(|body| body.shines) {
            body.color = in_a_sunset(body.color, sunset);
        }
        painted
    }

    /// What the sun does to the next picture, if the game has a sun in this level: the colour of the sky for where the camera is, what is in the sun's way, and its
    /// direction. In a level with a star among its bodies the light comes from the star; else from where the world's clock has the level's sun. Either way the player may
    /// have pinned the time with `.time`.
    pub fn sun_view(&self) -> Option<SunView> {
        let (sun, by_the_clock) = self.sun_by_the_clock()?;
        let pinned = self
            .settings
            .pinned_time
            .map(|minutes| f64::from(minutes) / 60.0);
        let camera = self.drawn_camera().position;
        let bodies = self.bodies_of_the_level();
        let Some(light) = distant::starlight(camera, &bodies, pinned) else {
            let hours = pinned.unwrap_or(by_the_clock);
            return Some(sun_view(&sun, hours, camera, self.planet_cores()));
        };
        let mut view = sun_view_from(
            &sun,
            // (In space there is no time of day, and nothing is worked out from the number.)
            light.hours.unwrap_or(12.0),
            light.direction.map(|part| part as f32),
            // (The stars stand still in the level: it is the planet that turns under them.)
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            camera,
            self.planet_cores(),
        );
        // (The star is painted in the sky as a body: no second disc is drawn where the light comes from.)
        view.heavens.sun_color = [0.0; 3];
        Some(view)
    }

    /// The time of day for `.time` to tell, from 0 up to 24: that of the world's clock, or in a level with a star, that of the place the camera is at (none in space).
    fn time_of_day(&self) -> Option<f64> {
        let (_, by_the_clock) = self.sun_by_the_clock()?;
        let camera = self.drawn_camera().position;
        match distant::starlight(camera, &self.bodies_of_the_level(), None) {
            Some(light) => light.hours,
            None => Some(by_the_clock),
        }
    }

    /// How many payloads of messages the client plugins handle did not decode, and were ignored.
    pub fn malformed_messages(&self) -> u64 {
        self.client_host.malformed_messages()
    }

    /// Runs `with` on the client host with a context made of the session, then sends what the hooks asked
    /// for. A replay asks for nothing, so it sends nothing.
    fn with_client_context<R>(
        &mut self,
        with: impl FnOnce(&mut ClientHost, &mut ClientContext<'_>) -> R,
    ) -> R {
        let target = self.target();
        let target_content = target.and_then(|hit| self.target_content_of(&hit));
        let tick = self.client.world().tick();
        let own_client = self.client.world().server_info().client;
        self.settings.time_of_day = self
            .time_of_day()
            .map(|hours| (hours * 60.0) as u16 % (24 * 60));
        let drawn = self.drawn_camera();
        let mut context = ClientContext::new(SessionView {
            camera: &drawn,
            block_table: &self.block_table,
            package: &self.package,
            interface: &self.interface,
            players: &self.players,
            entities: self.client.world().entities(),
            prompts: &self.prompts,
            settings: &mut self.settings,
            target,
            target_content,
            tick,
            mode: self.mode,
            own_client,
            own_key: self.own_key,
        });
        let result = with(&mut self.client_host, &mut context);
        let outgoing = context.into_outgoing();
        for item in outgoing {
            match item {
                Outgoing::Command(text) => self.send_command(&text),
                Outgoing::Message(kind, payload) => self.send_game_message(kind, payload),
                Outgoing::View(command) => self.apply_view_command(command),
            }
        }
        result
    }

    /// A key other than the movement keys went down: runs the actions on it.
    pub fn key_pressed(&mut self, key: KeyCode) {
        if self.mode != Mode::Playing {
            return;
        }
        // The game's own keys win; a key that is free opens, or puts away, the screen that names it.
        if !self.client_host.has_action_on(key) {
            let named = format!("{key:?}");
            let screen = self
                .interface
                .screens
                .iter()
                .find(|(_, file)| file.key.as_deref() == Some(named.as_str()));
            if let Some((name, _)) = screen {
                let open = self.settings.opened_screen.as_ref() == Some(name);
                self.settings.opened_screen = (!open).then(|| name.clone());
                return;
            }
        }
        self.with_client_context(|host, context| host.press_key(key, context));
    }

    /// A mouse button went down while the mouse is captured: runs the actions on it.
    pub fn mouse_pressed(&mut self, button: MouseButton) {
        if self.mode == Mode::Playing {
            self.with_client_context(|host, context| host.press_mouse(button, context));
        }
    }

    /// Runs a line typed with a period (`.ambient 20`) and returns what to tell the player now. `None` is a line that holds a
    /// command of the server (`.ambient {/light}`) and waits for it: what it says comes later, with the answers to commands
    /// ([`Session::take_command_replies`]).
    pub fn client_command(&mut self, line: &str) -> Option<String> {
        let text = line.trim().trim_start_matches('.');
        match WindowLine::new(Sigil::Client, text) {
            Ok(line) => self.go_on_with(line),
            Err(error) => Some(error.to_string()),
        }
    }

    /// Sends the server a line typed with a slash (`/tp 1 2 {.where}`), after running the `{.}` holes in it, which only this window
    /// can run (see [`line_language`]). If one fails nothing is sent and the error is what to tell the player. A line in which a
    /// `{.}` hole holds a command of the server is sent when that command has been run and answered; a failure then comes with
    /// the answers to commands.
    pub fn send_command_line(&mut self, line: &str) -> Result<(), String> {
        let line = line.trim_start();
        let Some(sigil) = line.chars().next().and_then(Sigil::from_character) else {
            self.send_command(line);
            return Ok(());
        };
        let line = WindowLine::new(sigil, &line[sigil.character().len_utf8()..])
            .map_err(|error| error.to_string())?;
        self.go_on_with(line).map_or(Ok(()), Err)
    }

    /// Goes on with a typed line: sends it if it is the server's and is ready, asks the server if it must wait, and returns
    /// what to tell the player now, if anything.
    fn go_on_with(&mut self, mut line: WindowLine) -> Option<String> {
        let step = self.with_client_context(|host, context| host.go_on(&mut line, context));
        match step {
            Ok(Step::Send(text)) => {
                self.send_command(&text);
                None
            }
            Ok(Step::Show(value)) => Some(value.to_text()),
            Ok(Step::Ask(question)) => {
                if self.mode != Mode::Playing {
                    return Some("a replay cannot ask the server anything".to_owned());
                }
                let request = self.next_hole_request;
                self.next_hole_request = request.wrapping_add(1);
                self.waiting_lines.insert(request, line);
                self.send_game_message(
                    HoleRequest::kind(),
                    HoleRequest {
                        request,
                        line: question.line,
                    }
                    .encode(),
                );
                None
            }
            Err(failure) => Some(failure.to_string()),
        }
    }

    /// The server answered for a hole. The line that waited goes on; in a replay, where no line waits, a failure the recorded
    /// player was told of is shown.
    fn hole_answered(&mut self, answer: HoleAnswer) {
        let said = match self.waiting_lines.remove(&answer.request) {
            Some(mut line) => match line.answer(answer.outcome) {
                Ok(()) => self.go_on_with(line),
                Err(failure) => Some(failure.to_string()),
            },
            None if self.mode == Mode::Replaying => answer.outcome.err(),
            None => None,
        };
        self.command_replies.extend(said);
    }

    /// The HUD lines of the client plugins, one each (the question the server is waiting on is not among them: it is on the
    /// screen as a panel).
    pub fn hud_lines(&mut self) -> Vec<String> {
        self.with_client_context(|host, context| host.hud_lines(context))
    }

    /// The questions the server is waiting for the player to answer, the oldest first.
    pub fn questions(&self) -> &[Prompt] {
        &self.prompts
    }

    /// The names of the live values screen files may ask this window for.
    pub fn live_value_names(&self) -> Vec<String> {
        self.client_host.value_names()
    }

    /// A live value as it is now.
    pub fn live_value(&mut self, name: &str) -> Option<ui::Data> {
        self.with_client_context(|host, context| host.value_of(name, context))
    }

    /// What is on the screen besides the world: see [`crate::screen`]. `text` is what the window knows (where the player is,
    /// what they are typing).
    pub fn screen(&mut self, text: &crate::screen::ScreenText) -> crate::screen::Screen {
        if self.drawn_language != self.settings.language {
            self.draw_screens_again();
        }
        let overlays = self.with_client_context(|host, context| host.overlays(context));
        let opened = self.with_client_context(|host, context| {
            let name = context.settings().opened_screen.clone()?;
            let file = context.openable_screen(&name)?;
            host.package_screen(&name, &file, context, &mut BTreeMap::new())
        });
        let mut screen = crate::screen::build(&self.prompts, &self.forms, &overlays, text);
        match opened {
            Some((ui, buttons)) => screen.show_opened(ui, buttons),
            // (a screen that a new package no longer has, or has nothing to show of, is put away)
            None => self.settings.opened_screen = None,
        }
        if let Some(line) = &self.command_to_confirm {
            screen.ask_to_send(line);
        }
        screen
    }

    /// What a window draws of `package`: its screens and looks, with the player's own folder over them. A folder with
    /// something wrong in it is left out whole, and each problem is printed.
    fn interface_of(&self, package: &PackageData) -> Result<ui::Interface, String> {
        let Some(folder) = &self.own_folder else {
            return data_packs::read_interface(&package.interface);
        };
        match data_packs::own_interface(folder, &package.interface, &self.content.live_values()) {
            Ok((files, warnings)) => {
                for warning in warnings {
                    println!("your interface folder: {warning}");
                }
                data_packs::read_interface(&files)
            }
            Err(problems) => {
                for problem in problems {
                    eprintln!("your interface folder: {problem}");
                }
                eprintln!("your interface folder is not used until that is put right");
                data_packs::read_interface(&package.interface)
            }
        }
    }

    /// Draws with the player's own interface folder over what the server sends, from now on: its screens, additions,
    /// looks and words (`--interface`). Reading it again (calling this again) takes up what was changed.
    pub fn use_interface_folder(&mut self, folder: Option<std::path::PathBuf>) {
        self.own_folder = folder;
        // (the package's own files were read when it came)
        if let Ok(interface) = self.interface_of(&self.package) {
            self.interface = interface;
            self.draw_screens_again();
        }
    }

    /// The player's own folder over what the server sends, read now and not yet put in use: what a reload loads.
    pub(crate) fn read_own_interface(
        &self,
        folder: &std::path::Path,
    ) -> Result<ui::Interface, String> {
        let (files, _) =
            data_packs::own_interface(folder, &self.package.interface, &self.content.live_values())
                .map_err(|problems| {
                    problems
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ")
                })?;
        data_packs::read_interface(&files)
    }

    /// Draws with what [`Session::read_own_interface`] read. Returns whether anything is different.
    pub(crate) fn put_interface(&mut self, interface: ui::Interface) -> bool {
        if interface == self.interface {
            return false;
        }
        self.interface = interface;
        self.draw_screens_again();
        true
    }

    /// Does what a button of the open screen of the package's says.
    fn press_on_the_opened_screen(&mut self, action: &str) {
        let does = self
            .settings
            .opened_screen
            .as_ref()
            .and_then(|name| self.interface.screens.get(name))
            .and_then(|file| file.does.get(action));
        match does {
            Some(ui::Does::Close) => self.settings.opened_screen = None,
            Some(ui::Does::Open(other)) => self.settings.opened_screen = Some(other.clone()),
            Some(ui::Does::Command(line)) => self.command_to_confirm = Some(line.clone()),
            None => {}
        }
    }

    /// Does what the player's input on the screen asked: answers the question, or tells the server what they did with a
    /// form. A replay sends nothing.
    pub fn apply_screen_action(&mut self, action: crate::screen::ScreenAction) {
        use crate::screen::ScreenAction;
        match action {
            ScreenAction::Answer { question, choice } => {
                self.send_game_message(
                    plugin_host::PromptAnswer::kind(),
                    plugin_host::PromptAnswer {
                        id: question,
                        choice,
                    }
                    .encode(),
                );
            }
            ScreenAction::Form {
                form,
                version,
                action,
            } => self.respond_to_form(form, version, action),
            ScreenAction::Opened { action } => {
                if self.mode == Mode::Playing {
                    self.press_on_the_opened_screen(&action);
                }
            }
            ScreenAction::CloseOpened => self.settings.opened_screen = None,
            ScreenAction::Confirm { send } => {
                let line = self.command_to_confirm.take();
                if let Some(line) = line.filter(|_| send && self.mode == Mode::Playing) {
                    // (as it was shown: the file's reading let nothing into it that would run anything else)
                    self.send_command(&line);
                }
            }
        }
    }

    /// The HUD lines of the client plugins, joined; the old place for them was the window title.
    pub fn hud_text(&mut self) -> String {
        self.with_client_context(|host, context| host.hud(context))
    }

    /// The line that says the sky is not going at the pace of play, while it is not: the rate and the date. It is on the screen so that no one is left to wonder why the
    /// planets go round (`docs/specs/time-warp-spec.md`).
    pub fn time_line(&self) -> Option<String> {
        let world = self.client.world();
        let rate = world.sky_rate();
        if rate == 1 {
            return None;
        }
        let date = world_storage::describe_date(
            world.sky_date(),
            world.server_info().ticks_per_second,
            world.sky_calendar(),
        );
        Some(match rate {
            0 => format!("the sky stands | {date}"),
            _ => format!("time x{rate} | {date}"),
        })
    }

    /// Leaves the server politely.
    pub fn say_goodbye(&mut self) {
        let _ = self.client.say_goodbye();
    }
}

/// Gives the program's registry of this kind an entry for each identifier the server appended to its own (the entry the program has for it, or a new one that holds the
/// name), and says their numbers, in order.
fn grow_registry<G: GameDefinition>(
    content: &mut G::Content,
    seed: u64,
    registry: &NamespacedId,
    identifiers: &[NamespacedId],
) -> Result<Vec<u32>, String> {
    let context = content.load_context(seed);
    let (_, entries) = context
        .registries
        .into_iter()
        .find(|(kind, _)| kind == registry)
        .ok_or_else(|| format!("this program has no registry {registry}"))?;
    Ok(identifiers
        .iter()
        .map(|identifier| entries.register_missing_raw(identifier.clone()))
        .collect())
}

/// What a session makes of the package a server sends, with servers whose package is not the client's own.
#[cfg(test)]
mod package_tests {
    use block_models::{BlockDefinition, MISSING_BLOCK_COLOR, PropertySchema};
    use plugin_host::PluginHost;
    use server::{Server, ServerConfig};
    use transport::Connection;
    use transport::loopback::loopback_listener;
    use world_storage::test_support::id;

    use super::*;
    use crate::package_data::PackageError;
    use crate::test_support::{ExampleContent, ExampleGame};
    use crate::view::camera_at;

    fn content() -> ExampleContent {
        ExampleGame::new_content()
    }

    /// A session joined to a server that sends `package`, and the server's own content.
    fn joined_with(
        package: &PackageData,
    ) -> Result<Session<Box<dyn Connection>, ExampleGame>, SessionError> {
        joined_with_bytes(package.encode())
    }

    fn joined_with_bytes(
        package: Vec<u8>,
    ) -> Result<Session<Box<dyn Connection>, ExampleGame>, SessionError> {
        joined_as("player", package)
    }

    /// A session joined asking to be called `nickname`.
    fn joined_as(
        nickname: &str,
        package: Vec<u8>,
    ) -> Result<Session<Box<dyn Connection>, ExampleGame>, SessionError> {
        let served = content();
        let world = served.new_world(7);
        let (listener, connector) = loopback_listener();
        let logic = PluginHost::new(Vec::new(), &world).unwrap();
        let mut server = Server::new(
            ServerConfig::new(ExampleGame::id())
                .with_counted_challenges(1)
                .with_package(package),
            world,
            &served.registries(),
            Box::new(logic),
            Box::new(listener),
        )
        .unwrap();
        let connection: Box<dyn Connection> = Box::new(connector.connect().unwrap());
        Session::<_, ExampleGame>::connect(
            connection,
            &Identity::from_secret([1; 32]),
            nickname,
            Mode::Playing,
            3,
            camera_at([16.0, 110.0, 16.0], 0.0, 0.0),
            || {
                server.step();
            },
        )
    }

    #[test]
    fn a_session_asks_the_server_for_the_name_the_player_chose_and_learns_what_it_was_given() {
        let session = joined_as("Alex Smith", compiled_in().encode()).unwrap();
        assert_eq!(
            session.client().world().server_info().nickname.as_str(),
            "Alex_Smith"
        );
    }

    #[test]
    fn chat_reads_as_the_name_in_angle_brackets_and_the_text_and_the_servers_own_words_as_they_are()
    {
        let speaker = protocol::Speaker {
            key: protocol::PlayerKey::new([1; 32]),
            nickname: protocol::Nickname::parse("Bo_2").unwrap(),
        };
        assert_eq!(chat_text(Some(&speaker), "hi {>1+1}"), "<Bo_2> hi {>1+1}");
        assert_eq!(
            chat_text(None, "you are chatting too fast"),
            "you are chatting too fast"
        );
    }

    /// The package the client's own copy of the game would make.
    fn compiled_in() -> PackageData {
        content().package_data()
    }

    fn raw(session: &Session<Box<dyn Connection>, ExampleGame>, block: &str) -> u32 {
        session.content().game.raw_block(block)
    }

    #[test]
    fn a_client_with_no_changes_of_its_own_draws_what_its_own_copy_of_the_game_says() {
        let session = joined_with(&compiled_in()).unwrap();
        assert_eq!(session.package(), &compiled_in());
        let stone = raw(&session, "base_blocks:stone");
        assert_eq!(session.block_table().color(stone), [0.5; 3]);
    }

    #[test]
    fn what_the_server_says_blocks_look_like_wins_over_the_clients_own_copy() {
        let mut package = compiled_in();
        let stone = package
            .blocks
            .iter_mut()
            .find(|(identifier, _)| *identifier == id("base_blocks:stone"))
            .unwrap();
        stone.1 = Some(BlockDefinition::cube([0.9, 0.1, 0.2]));
        package.ambient_light = 77;
        let session = joined_with(&package).unwrap();
        let stone = raw(&session, "base_blocks:stone");
        let dirt = raw(&session, "base_blocks:dirt");
        assert_eq!(session.block_table().color(stone), [0.9, 0.1, 0.2]);
        assert_eq!(session.block_table().color(dirt), [0.5; 3]);
        assert_eq!(session.package().ambient_light, 77);
        assert_eq!(session.settings().ambient_light, 77);
    }

    #[test]
    fn blocks_are_matched_by_identifier_not_by_the_order_the_server_lists_them() {
        let mut package = compiled_in();
        // Different colours for each, listed in the opposite order.
        for (index, (_, definition)) in package.blocks.iter_mut().enumerate() {
            if index > 0 {
                *definition = Some(BlockDefinition::cube([index as f32 / 10.0; 3]));
            }
        }
        let expected: Vec<(NamespacedId, [f32; 3])> = package
            .blocks
            .iter()
            .skip(1)
            .map(|(identifier, definition)| {
                (identifier.clone(), definition.as_ref().unwrap().color)
            })
            .collect();
        package.blocks.reverse();
        let session = joined_with(&package).unwrap();
        for (identifier, color) in expected {
            let block = session.content().game.raw_block(identifier.as_str());
            assert_eq!(session.block_table().color(block), color, "{identifier}");
        }
    }

    #[test]
    fn a_block_the_server_has_no_definition_for_is_unknown_to_the_client() {
        let mut package = compiled_in();
        for (identifier, definition) in &mut package.blocks {
            if *identifier == id("base_blocks:dirt") {
                *definition = None;
            }
        }
        let session = joined_with(&package).unwrap();
        let dirt = raw(&session, "base_blocks:dirt");
        let stone = raw(&session, "base_blocks:stone");
        assert_eq!(session.block_table().color(dirt), MISSING_BLOCK_COLOR);
        assert_eq!(session.block_table().color(stone), [0.5; 3]);
    }

    #[test]
    fn a_package_that_cannot_be_used_is_an_error_naming_why_and_never_a_panic() {
        let refused = |package: &PackageData| match joined_with(package) {
            Err(SessionError::Package(error)) => error,
            other => panic!("expected the package to be refused, got {other:?}"),
        };

        let mut no_channel = compiled_in();
        no_channel.light_channel = Some(id("core:no_such_light"));
        assert_eq!(
            refused(&no_channel),
            PackageError::NoChannel(id("core:no_such_light"))
        );

        let mut no_registry = compiled_in();
        no_registry.block_registry = id("other:block");
        assert_eq!(
            refused(&no_registry),
            PackageError::NoBlockRegistry(id("other:block"))
        );

        let mut undeclared = compiled_in();
        undeclared.properties =
            PropertySchema::decode(&mut binary_codec::ByteReader::new(&[0])).unwrap();
        undeclared.blocks[1].1 =
            Some(BlockDefinition::cube([0.5; 3]).with_property(&block_models::engine::DENSITY, 5));
        assert!(matches!(refused(&undeclared), PackageError::Blocks(_)));

        // More colours than the renderer can draw would be a panic when a window opens: refuse them here.
        let mut too_many = compiled_in();
        too_many.blocks[1].1 = Some(
            BlockDefinition::cube([0.5; 3])
                .with_state_colors(vec![[0.1; 3]; renderer::MAXIMUM_GAME_MATERIALS]),
        );
        assert_eq!(
            refused(&too_many),
            PackageError::TooManyMaterials {
                // (The state colours come after the room for blocks.)
                materials: block_models::BLOCK_COLOR_ROOM + renderer::MAXIMUM_GAME_MATERIALS,
                limit: renderer::MAXIMUM_GAME_MATERIALS
            }
        );

        for damaged in [Vec::new(), vec![1, 2, 3], vec![0xFF; 40]] {
            assert!(
                matches!(
                    joined_with_bytes(damaged),
                    Err(SessionError::Package(PackageError::Damaged(_)))
                ),
                "damaged bytes are refused"
            );
        }
    }

    // ---------------------------------------------------------------------------------------
    // A package replaced while the world runs (`docs/specs/package-replacement-spec.md`)
    // ---------------------------------------------------------------------------------------

    use protocol::{
        ClientId, ClientMessage, PROTOCOL_VERSION, RegistryAdditions, ServerMessage, Tick, Welcome,
    };
    use transport::loopback::{LoopbackConnection, loopback_pair};

    /// A session joined to a pretend server that the test plays by hand: the handshake is answered (a challenge, then a welcome with `package`), and the server's end is
    /// given back to send what the test wants the session to follow.
    fn joined_scripted(
        package: &PackageData,
    ) -> (
        Session<Box<dyn Connection>, ExampleGame>,
        LoopbackConnection,
    ) {
        let welcome = scripted_welcome(package);
        let (client_end, mut server) = loopback_pair();
        let connection: Box<dyn Connection> = Box::new(client_end);
        let session = Session::<_, ExampleGame>::connect(
            connection,
            &Identity::from_secret([1; 32]),
            "player",
            Mode::Playing,
            3,
            camera_at([16.0, 110.0, 16.0], 0.0, 0.0),
            || {
                while let Some(frame) = server.receive().unwrap() {
                    match ClientMessage::decode(&frame).unwrap() {
                        ClientMessage::Hello { .. } => server
                            .send(ServerMessage::Challenge { nonce: [1; 32] }.encode())
                            .unwrap(),
                        ClientMessage::Prove { .. } => server.send(welcome.encode()).unwrap(),
                        _ => {}
                    }
                }
            },
        )
        .unwrap();
        (session, server)
    }

    /// The welcome the pretend server sends: the world of the example game, at tick 0, with this package.
    fn scripted_welcome(package: &PackageData) -> ServerMessage {
        let served = content();
        let description = served
            .new_world(7)
            .describe(&served.registries())
            .expect("the fixture world can be described");
        ServerMessage::Welcome(Welcome {
            protocol_version: PROTOCOL_VERSION,
            game: ExampleGame::id(),
            client: ClientId::new(1),
            nickname: protocol::Nickname::parse("player").unwrap(),
            ticks_per_second: 20,
            tick: Tick::new(0),
            sky_date: 0,
            sky_calendar: None,
            world_description: description,
            package: package.encode(),
        })
    }

    /// Sends the replacement and the end of the tick, which is `number`.
    fn replace(
        server: &mut LoopbackConnection,
        appended: Vec<RegistryAdditions>,
        package: &PackageData,
        number: u64,
    ) {
        server
            .send(
                ServerMessage::PackageReplaced {
                    appended,
                    package: package.encode(),
                }
                .encode(),
            )
            .unwrap();
        server
            .send(
                ServerMessage::TickCompleted {
                    tick: Tick::new(number),
                }
                .encode(),
            )
            .unwrap();
    }

    fn stone_of(package: &mut PackageData) -> &mut Option<BlockDefinition> {
        &mut package
            .blocks
            .iter_mut()
            .find(|(identifier, _)| *identifier == id("base_blocks:stone"))
            .unwrap()
            .1
    }

    #[test]
    fn a_replaced_package_is_what_the_session_draws_with_once_its_tick_is_complete_and_the_program_is_told_once()
     {
        let (mut session, mut server) = joined_scripted(&compiled_in());
        let stone = raw(&session, "base_blocks:stone");
        assert_eq!(session.block_table().color(stone), [0.5; 3]);
        assert!(!session.take_package_replaced());
        let mut changed = compiled_in();
        *stone_of(&mut changed) = Some(BlockDefinition::cube([0.9, 0.1, 0.2]));
        changed.ambient_light = 77;
        replace(&mut server, Vec::new(), &changed, 1);
        assert!(session.advance_one_tick().unwrap());
        assert_eq!(session.block_table().color(stone), [0.9, 0.1, 0.2]);
        assert_eq!(session.package(), &changed);
        assert_eq!(
            session.settings().ambient_light,
            77,
            "the game's own light, which the player had not changed, follows"
        );
        assert!(session.take_package_replaced());
        assert!(!session.take_package_replaced(), "once");
    }

    #[test]
    fn a_player_who_chose_their_own_ambient_light_keeps_it_through_a_replacement() {
        let (mut session, mut server) = joined_scripted(&compiled_in());
        session.settings_mut().ambient_light = 200;
        let mut changed = compiled_in();
        changed.ambient_light = 77;
        replace(&mut server, Vec::new(), &changed, 1);
        session.advance_one_tick().unwrap();
        assert_eq!(session.settings().ambient_light, 200);
        assert_eq!(session.settings().default_ambient_light, 77);
    }

    #[test]
    fn a_block_the_server_appends_gets_the_clients_next_number_and_its_definition() {
        let (mut session, mut server) = joined_scripted(&compiled_in());
        let before = session.block_table().block_count();
        let mut changed = compiled_in();
        changed.blocks.push((
            id("fancy_blocks:marble"),
            Some(BlockDefinition::cube([0.8, 0.1, 0.1])),
        ));
        let appended = vec![RegistryAdditions {
            registry: changed.block_registry.clone(),
            identifiers: vec![id("fancy_blocks:marble")],
        }];
        replace(&mut server, appended, &changed, 1);
        session.advance_one_tick().unwrap();
        let marble = raw(&session, "fancy_blocks:marble");
        assert_eq!(marble as usize, before, "the next number");
        assert_eq!(session.block_table().color(marble), [0.8, 0.1, 0.1]);
        assert_eq!(session.block_table().block_count(), before + 1);
    }

    #[test]
    fn a_replacement_that_the_rules_refuse_stops_the_session_with_the_reason_and_leaves_what_it_had()
     {
        let refused = |changed: PackageData, appended: Vec<RegistryAdditions>| {
            let (mut session, mut server) = joined_scripted(&compiled_in());
            replace(&mut server, appended, &changed, 1);
            let error = session.advance_one_tick().expect_err("refused");
            assert_eq!(
                session.package(),
                &compiled_in(),
                "the package it had is kept"
            );
            assert!(!session.take_package_replaced());
            error.to_string()
        };
        // A block that was in the package is gone from it.
        let mut dropped = compiled_in();
        dropped
            .blocks
            .retain(|(identifier, _)| *identifier != id("base_blocks:dirt"));
        let message = refused(dropped, Vec::new());
        assert!(message.contains("dirt"), "{message}");
        // A new block that was not appended, and an appended one that is not in the package.
        let mut added = compiled_in();
        added.blocks.push((
            id("fancy_blocks:marble"),
            Some(BlockDefinition::cube([0.5; 3])),
        ));
        let message = refused(added.clone(), Vec::new());
        assert!(message.contains("marble"), "{message}");
        let message = refused(
            compiled_in(),
            vec![RegistryAdditions {
                registry: added.block_registry.clone(),
                identifiers: vec![id("fancy_blocks:marble")],
            }],
        );
        assert!(message.contains("marble"), "{message}");
        // Another registry for the blocks, a package that cannot be read, a table the renderer cannot draw.
        let mut other = compiled_in();
        other.block_registry = id("other:block");
        assert!(refused(other, Vec::new()).contains("other:block"));
        let (mut session, mut server) = joined_scripted(&compiled_in());
        server
            .send(
                ServerMessage::PackageReplaced {
                    appended: Vec::new(),
                    package: vec![1, 2, 3],
                }
                .encode(),
            )
            .unwrap();
        server
            .send(ServerMessage::TickCompleted { tick: Tick::new(1) }.encode())
            .unwrap();
        let error = session.advance_one_tick().expect_err("damaged");
        assert!(
            matches!(error, ClientError::PackageReplacement(_)),
            "{error}"
        );
        let mut too_many = compiled_in();
        *stone_of(&mut too_many) = Some(
            BlockDefinition::cube([0.5; 3])
                .with_state_colors(vec![[0.1; 3]; renderer::MAXIMUM_GAME_MATERIALS]),
        );
        assert!(refused(too_many, Vec::new()).contains("colours"));
    }

    /// What a session shows of the package: what two sessions that are the same must agree on after every tick.
    fn what_is_drawn(
        session: &Session<Box<dyn Connection>, ExampleGame>,
    ) -> (PackageData, Vec<[f32; 3]>, client::ViewSummary) {
        let table = session.block_table();
        (
            session.package().clone(),
            (0..table.block_count() as u32)
                .map(|block| table.color(block))
                .collect(),
            session.client().world().summary(),
        )
    }

    #[test]
    fn a_recording_of_a_session_whose_package_was_replaced_plays_the_replacements_at_their_ticks_and_equals_the_live_session_after_every_tick()
     {
        use replay::{ReplayConnection, ReplayWriter};
        let first = compiled_in();
        let mut recorded = ReplayWriter::new(Vec::new()).unwrap();
        recorded.append(&scripted_welcome(&first).encode()).unwrap();
        let (mut live, mut server) = joined_scripted(&first);
        let send = |server: &mut LoopbackConnection,
                    recorded: &mut ReplayWriter<Vec<u8>>,
                    message: ServerMessage| {
            let frame = message.encode();
            recorded.append(&frame).unwrap();
            server.send(frame).unwrap();
        };
        // Tick 1 changes nothing; tick 2 recolours stone and appends a block; tick 3 changes nothing; tick 4 recolours stone again; tick 5 changes nothing.
        let mut second = compiled_in();
        *stone_of(&mut second) = Some(BlockDefinition::cube([0.9, 0.1, 0.2]));
        second.blocks.push((
            id("fancy_blocks:marble"),
            Some(BlockDefinition::cube([0.8, 0.1, 0.1])),
        ));
        let mut third = second.clone();
        *stone_of(&mut third) = Some(BlockDefinition::cube([0.1, 0.9, 0.2]));
        let appended = vec![RegistryAdditions {
            registry: first.block_registry.clone(),
            identifiers: vec![id("fancy_blocks:marble")],
        }];
        type Replacement<'a> = Option<(Vec<RegistryAdditions>, &'a PackageData)>;
        let ticks: [(u64, Replacement<'_>); 5] = [
            (1, None),
            (2, Some((appended, &second))),
            (3, None),
            (4, Some((Vec::new(), &third))),
            (5, None),
        ];
        let mut live_states = Vec::new();
        for (number, replacement) in ticks {
            if let Some((appended, package)) = replacement {
                send(
                    &mut server,
                    &mut recorded,
                    ServerMessage::PackageReplaced {
                        appended,
                        package: package.encode(),
                    },
                );
            }
            send(
                &mut server,
                &mut recorded,
                ServerMessage::TickCompleted {
                    tick: Tick::new(number),
                },
            );
            assert!(live.advance_one_tick().unwrap());
            live_states.push(what_is_drawn(&live));
        }
        // The control: the live session did change what it draws, at the ticks that replaced the package.
        assert_ne!(live_states[0].0, live_states[1].0);
        assert_eq!(live_states[1].0, live_states[2].0);
        assert_ne!(live_states[2].0, live_states[3].0);
        assert_eq!(live_states[4].0, third);

        let bytes = recorded.into_inner();
        let connection: Box<dyn Connection> =
            Box::new(ReplayConnection::new(std::io::Cursor::new(bytes)).unwrap());
        let mut replayed = Session::<_, ExampleGame>::connect(
            connection,
            &Identity::from_secret([2; 32]),
            "player",
            Mode::Replaying,
            3,
            camera_at([16.0, 110.0, 16.0], 0.0, 0.0),
            || {},
        )
        .unwrap();
        assert_eq!(
            what_is_drawn(&replayed).0,
            first,
            "the recording starts as the world was welcomed"
        );
        for (tick, live_state) in live_states.iter().enumerate() {
            assert!(replayed.advance_one_tick().unwrap());
            assert_eq!(
                &what_is_drawn(&replayed),
                live_state,
                "after tick {}",
                tick + 1
            );
        }
    }

    /// A scripted session that has drawn a ship of one brick with one block of stone in it, and the ship's number.
    fn with_a_ship_drawn() -> (
        Session<Box<dyn Connection>, ExampleGame>,
        LoopbackConnection,
        GridId,
    ) {
        use protocol::GridState;
        use voxel_space::{BrickBox, GridPose, LocalVoxelIndex, WorldPosition};
        let (mut session, mut server) = joined_scripted(&compiled_in());
        // A ship of one brick with one block of stone in it, in a level the client watches.
        let served = content();
        let layout = Arc::clone(served.new_world(7).main().overrides.layout());
        let block_channel = layout.channel_index(&id("core:block")).unwrap();
        let mut brick = voxel_grid::Brick::new(&layout);
        brick.set(
            block_channel,
            LocalVoxelIndex::new(1, 1, 1),
            served.game.raw_block("base_blocks:stone"),
        );
        let ship = GridId::new(GridId::FIRST_ALLOCATED + 1);
        let send = |server: &mut LoopbackConnection, message: ServerMessage| {
            server.send(message.encode()).unwrap();
        };
        send(
            &mut server,
            ServerMessage::InterestChanged {
                level: LevelIndex::MAIN,
                region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                free: Vec::new(),
                assignments: Vec::new(),
            },
        );
        send(
            &mut server,
            ServerMessage::GridsSpawned(vec![GridState {
                id: ship,
                level: LevelIndex::MAIN,
                pose: GridPose::new(
                    WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
                    Orientation::IDENTITY,
                ),
                content: protocol::GridContent::Bricks,
            }]),
        );
        send(
            &mut server,
            ServerMessage::BrickContents {
                grid: ship,
                brick: BrickCoordinate::ORIGIN,
                contents: Arc::new(brick),
            },
        );
        send(
            &mut server,
            ServerMessage::TickCompleted { tick: Tick::new(1) },
        );
        session.advance_one_tick().unwrap();
        let first = session.update_view();
        assert_eq!(
            uploads_of(&first, ship),
            1,
            "the control: the ship's brick is meshed"
        );
        assert!(
            !first
                .iter()
                .any(|update| matches!(update, MeshUpdate::RemoveGrid(_)))
        );
        (session, server, ship)
    }

    fn uploads_of(updates: &[MeshUpdate], ship: GridId) -> usize {
        updates
            .iter()
            .filter(|update| matches!(update, MeshUpdate::UploadGridBrick { grid, .. } if *grid == ship))
            .count()
    }

    /// Stone painted otherwise, which no mesh holds, and stone that is seen through, which changes what a mesh is.
    fn stone_repainted() -> PackageData {
        let mut changed = compiled_in();
        *stone_of(&mut changed) = Some(BlockDefinition::cube([0.9, 0.1, 0.2]));
        changed
    }

    fn stone_seen_through() -> PackageData {
        let mut changed = compiled_in();
        *stone_of(&mut changed) = Some(BlockDefinition::cube([0.5; 3]).with_sight_through(true));
        changed
    }

    #[test]
    fn the_ships_the_session_knows_are_taken_down_and_meshed_again_with_the_new_table() {
        let (mut session, mut server, ship) = with_a_ship_drawn();
        // The package is replaced: the renderer is told the ship is gone, and then of it again, with its brick meshed again.
        replace(&mut server, Vec::new(), &stone_seen_through(), 2);
        session.advance_one_tick().unwrap();
        let second = session.update_view();
        assert!(
            matches!(second.first(), Some(MeshUpdate::RemoveGrid(gone)) if *gone == ship),
            "the first thing the renderer is told is that the ship is gone: {:?}",
            second
                .iter()
                .map(std::mem::discriminant)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            uploads_of(&second, ship),
            1,
            "and its brick is meshed again"
        );
        assert!(
            second
                .iter()
                .any(|update| matches!(update, MeshUpdate::GridPose { grid, .. } if *grid == ship))
        );
        // Nothing more is made of it, or told, in the next update.
        let third = session.update_view();
        assert_eq!(uploads_of(&third, ship), 0);
        assert!(
            !third
                .iter()
                .any(|update| matches!(update, MeshUpdate::RemoveGrid(_)))
        );
    }

    #[test]
    fn a_replacement_that_only_repaints_leaves_the_mesh_of_a_ship_as_it_is() {
        let (mut session, mut server, ship) = with_a_ship_drawn();
        replace(&mut server, Vec::new(), &stone_repainted(), 2);
        session.advance_one_tick().unwrap();
        assert!(
            session.take_package_replaced(),
            "the palette is to be made again"
        );
        let updates = session.update_view();
        assert_eq!(uploads_of(&updates, ship), 0);
        assert!(
            !updates
                .iter()
                .any(|update| matches!(update, MeshUpdate::RemoveGrid(_)))
        );
    }

    #[test]
    fn the_meshers_have_the_new_table_and_are_not_left_with_the_old_whether_the_meshes_stay_or_not()
    {
        for changed in [stone_repainted(), stone_seen_through()] {
            the_meshers_have_the_table_after(&changed);
        }
    }

    fn the_meshers_have_the_table_after(changed: &PackageData) {
        let (mut session, mut server) = joined_scripted(&compiled_in());
        let held_by_the_meshers = |session: &Session<Box<dyn Connection>, ExampleGame>| {
            (
                Arc::ptr_eq(session.terrain.mesher().block_table(), &session.block_table),
                Arc::ptr_eq(session.grid_mesher.block_table(), &session.block_table),
            )
        };
        assert_eq!(
            held_by_the_meshers(&session),
            (true, true),
            "the control: they are made with the session's table"
        );
        let before = Arc::clone(&session.block_table);
        replace(&mut server, Vec::new(), changed, 1);
        session.advance_one_tick().unwrap();
        assert!(
            !Arc::ptr_eq(&before, &session.block_table),
            "the session has a new table"
        );
        assert_eq!(
            held_by_the_meshers(&session),
            (true, true),
            "and the meshers of the terrain and of the ships have it, not the old one"
        );
    }
}
