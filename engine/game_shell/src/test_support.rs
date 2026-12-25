//! A minimal game for the shell's own tests, so they do not depend on any real game.

use block_models::{BlockDefinition, PropertySchema};
use content_registry::IdentifierRegistry;
use namespaced_id::NamespacedId;
use plugin_host::Plugin as ServerPlugin;
use world_storage::test_support::{Game, Plugin, id};
use world_storage::{LoadContext, WorldData};
use world_view::ViewChannels;

use crate::definition::{CameraStart, GameContent, GameDefinition};
use crate::package_data::PackageData;

/// Flat ground of stone, dirt and grass, from the fixture game of `world_storage`.
#[derive(Debug)]
pub struct ExampleContent {
    pub game: Game,
}

impl GameContent for ExampleContent {
    fn view_channels(&self) -> ViewChannels {
        ViewChannels {
            blocks: self
                .game
                .new_world()
                .main()
                .overrides
                .layout()
                .channel_index(&id("core:block"))
                .expect("the fixture has a block channel"),
            states: None,
            orientations: None,
            light: None,
            bulk_light: None,
        }
    }

    fn package_data(&self) -> PackageData {
        let registries = self.game.registries();
        let (block_registry, blocks) = &registries[0];
        // Air first, then whole opaque cubes.
        let blocks = (0..blocks.entry_count() as u32)
            .map(|raw| {
                let identifier = blocks.identifier_of_raw(raw).expect("the id is in range");
                let definition = if raw == 0 {
                    BlockDefinition::air()
                } else {
                    BlockDefinition::cube([0.5; 3])
                };
                (identifier.clone(), Some(definition))
            })
            .collect();
        PackageData {
            properties: PropertySchema::new(),
            block_registry: block_registry.clone(),
            blocks,
            block_channel: id("core:block"),
            state_channel: None,
            orientation_channel: None,
            light_channel: None,
            ambient_light: 0,
            interface: Default::default(),
            tile_classes: Vec::new(),
            body_looks: Default::default(),
            server_only: Default::default(),
        }
    }

    fn new_world(&self, _seed: u64) -> WorldData {
        self.game.new_world()
    }

    fn load_context(&mut self, _seed: u64) -> LoadContext<'_> {
        self.game.load_context()
    }

    fn registries(&self) -> Vec<(NamespacedId, &dyn IdentifierRegistry)> {
        self.game.registries()
    }
}

/// A game that only has the defaults.
#[derive(Debug)]
pub struct ExampleGame;

impl GameDefinition for ExampleGame {
    type Content = ExampleContent;

    fn id() -> NamespacedId {
        id("example:game")
    }

    fn title() -> &'static str {
        "Example"
    }

    fn command() -> &'static str {
        "example"
    }

    fn summary() -> &'static str {
        "a game for tests"
    }

    fn controls() -> &'static str {
        "Nothing else."
    }

    fn default_seed() -> u64 {
        2024
    }

    fn default_camera() -> CameraStart {
        CameraStart {
            position: [16.0, 110.0, 16.0],
            yaw_degrees: 0.0,
            pitch_degrees: -15.0,
        }
    }

    fn reach() -> f64 {
        10.0
    }

    fn new_content() -> ExampleContent {
        ExampleContent {
            game: Game::new(&[Plugin::BaseBlocks]),
        }
    }

    fn plugins(_content: &ExampleContent) -> Vec<Box<dyn ServerPlugin>> {
        Vec::new()
    }
}

/// A game whose levels pull differently from the default: a moon of 10^20 kilograms pulls, and a level in space has no pull of its own.
#[derive(Debug)]
pub struct ExampleSpaceGame;

impl GameDefinition for ExampleSpaceGame {
    type Content = ExampleContent;

    fn id() -> NamespacedId {
        id("example:space_game")
    }

    fn title() -> &'static str {
        ExampleGame::title()
    }

    fn command() -> &'static str {
        ExampleGame::command()
    }

    fn summary() -> &'static str {
        ExampleGame::summary()
    }

    fn controls() -> &'static str {
        ExampleGame::controls()
    }

    fn default_seed() -> u64 {
        ExampleGame::default_seed()
    }

    fn default_camera() -> CameraStart {
        ExampleGame::default_camera()
    }

    fn reach() -> f64 {
        ExampleGame::reach()
    }

    fn new_content() -> ExampleContent {
        ExampleGame::new_content()
    }

    fn plugins(content: &ExampleContent) -> Vec<Box<dyn ServerPlugin>> {
        ExampleGame::plugins(content)
    }

    fn gravity() -> voxel_space::GravitySettings {
        voxel_space::GravitySettings {
            base: [0.0, -9.0, 0.0],
            pull_mass_threshold: Some(1.0e20),
            ..voxel_space::GravitySettings::default()
        }
    }

    fn level_gravity() -> Vec<(NamespacedId, [f64; 3])> {
        vec![(id("example:space"), [0.0; 3])]
    }
}

/// A game with a sun: a day of 1,200 seconds that begins at 6 in the morning, over flat ground (every level of it).
#[derive(Debug)]
pub struct ExampleSunGame;

impl ExampleSunGame {
    pub fn the_sun() -> crate::sun::Sun {
        crate::sun::Sun {
            day_seconds: 1_200,
            start_hour: 6.0,
            noon: [0.0, 1.0, 0.0],
            axis: [0.0, 0.0, 1.0],
            light: 255,
            sky_light: 100,
            sky_light_in_shadow: 64,
            sky_light_under_cover: 32,
            night_light: 12,
            flat_ground: true,
            sky: crate::sun::Sky {
                color: [0.4, 0.6, 0.9],
                thickness: 30_000.0,
            },
        }
    }
}

impl GameDefinition for ExampleSunGame {
    type Content = ExampleContent;

    fn id() -> NamespacedId {
        id("example:sun_game")
    }

    fn title() -> &'static str {
        ExampleGame::title()
    }

    fn command() -> &'static str {
        ExampleGame::command()
    }

    fn summary() -> &'static str {
        ExampleGame::summary()
    }

    fn controls() -> &'static str {
        ExampleGame::controls()
    }

    fn default_seed() -> u64 {
        ExampleGame::default_seed()
    }

    fn default_camera() -> CameraStart {
        ExampleGame::default_camera()
    }

    fn reach() -> f64 {
        ExampleGame::reach()
    }

    fn new_content() -> ExampleContent {
        ExampleGame::new_content()
    }

    fn plugins(content: &ExampleContent) -> Vec<Box<dyn ServerPlugin>> {
        ExampleGame::plugins(content)
    }

    fn sun(level: &NamespacedId) -> Option<crate::sun::Sun> {
        // (No sun in the level called "example:dark".)
        (level.as_str() != "example:dark").then(Self::the_sun)
    }
}

/// A game that says how far its terrain is drawn, and nothing about levels: so every level is drawn so (`GameDefinition::level_detail`).
#[derive(Debug)]
pub struct ExampleDetailGame;

impl GameDefinition for ExampleDetailGame {
    type Content = ExampleContent;

    fn id() -> NamespacedId {
        id("example:detail_game")
    }

    fn title() -> &'static str {
        ExampleGame::title()
    }

    fn command() -> &'static str {
        ExampleGame::command()
    }

    fn summary() -> &'static str {
        ExampleGame::summary()
    }

    fn controls() -> &'static str {
        ExampleGame::controls()
    }

    fn default_seed() -> u64 {
        ExampleGame::default_seed()
    }

    fn default_camera() -> CameraStart {
        ExampleGame::default_camera()
    }

    fn reach() -> f64 {
        ExampleGame::reach()
    }

    fn new_content() -> ExampleContent {
        ExampleGame::new_content()
    }

    fn plugins(content: &ExampleContent) -> Vec<Box<dyn ServerPlugin>> {
        ExampleGame::plugins(content)
    }

    fn coarse_detail() -> Option<crate::definition::CoarseDetail> {
        Some(crate::definition::CoarseDetail {
            maximum_distance: 700.0,
            unlit: 0,
            cell_pixels: 3.0,
            bytes_per_second: 0,
        })
    }
}

/// A game that draws the level `test_content:main` beyond its bricks in coarse nodes (a million bytes a second) and every other level in bricks only, as Cave
/// draws its levels of space and its overworld.
#[derive(Debug)]
pub struct ExampleOneCoarseLevelGame;

impl ExampleOneCoarseLevelGame {
    /// How the coarse level is drawn.
    pub fn detail() -> crate::definition::CoarseDetail {
        crate::definition::CoarseDetail {
            maximum_distance: 700.0,
            unlit: 0,
            cell_pixels: 3.0,
            bytes_per_second: 1_000_000,
        }
    }
}

impl GameDefinition for ExampleOneCoarseLevelGame {
    type Content = ExampleContent;

    fn id() -> NamespacedId {
        id("example:one_coarse_level_game")
    }

    fn title() -> &'static str {
        ExampleGame::title()
    }

    fn command() -> &'static str {
        ExampleGame::command()
    }

    fn summary() -> &'static str {
        ExampleGame::summary()
    }

    fn controls() -> &'static str {
        ExampleGame::controls()
    }

    fn default_seed() -> u64 {
        ExampleGame::default_seed()
    }

    fn default_camera() -> CameraStart {
        ExampleGame::default_camera()
    }

    fn reach() -> f64 {
        ExampleGame::reach()
    }

    fn new_content() -> ExampleContent {
        ExampleGame::new_content()
    }

    fn plugins(content: &ExampleContent) -> Vec<Box<dyn ServerPlugin>> {
        ExampleGame::plugins(content)
    }

    fn level_detail(level: &NamespacedId) -> Option<crate::definition::CoarseDetail> {
        (*level == world_storage::test_support::main_level_id()).then(Self::detail)
    }
}

/// A game whose server fails on its third tick, for the tests of what the shell does when a server dies.
#[derive(Debug)]
pub struct ExamplePanickingGame;

/// What the failing server says as it dies.
pub const PANIC_MESSAGE: &str = "example: the third tick is too much";

#[derive(Debug)]
struct PanicOnThirdTick;

impl ServerPlugin for PanicOnThirdTick {
    fn id(&self) -> NamespacedId {
        id("example:panics")
    }

    fn register(&self, registrar: &mut plugin_host::Registrar<'_>) {
        let mut ticks = 0;
        registrar.system(
            plugin_host::SystemSpec::new("example:panic_on_third_tick", plugin_host::Phase::Rules),
            move |_| {
                ticks += 1;
                assert!(ticks < 3, "{PANIC_MESSAGE}");
            },
        );
    }
}

impl GameDefinition for ExamplePanickingGame {
    type Content = ExampleContent;

    fn id() -> NamespacedId {
        id("example:panicking_game")
    }

    fn title() -> &'static str {
        ExampleGame::title()
    }

    fn command() -> &'static str {
        ExampleGame::command()
    }

    fn summary() -> &'static str {
        ExampleGame::summary()
    }

    fn controls() -> &'static str {
        ExampleGame::controls()
    }

    fn default_seed() -> u64 {
        ExampleGame::default_seed()
    }

    fn default_camera() -> CameraStart {
        ExampleGame::default_camera()
    }

    fn reach() -> f64 {
        ExampleGame::reach()
    }

    fn new_content() -> ExampleContent {
        ExampleGame::new_content()
    }

    fn plugins(_content: &ExampleContent) -> Vec<Box<dyn ServerPlugin>> {
        vec![Box::new(PanicOnThirdTick)]
    }
}

/// A way for a test to run a server that has the coarse plugin so that the nodes are kept after the same number of ticks on every run: the plugin makes its nodes
/// on a thread, and keeps them in the tick after the one that handed them over.
#[derive(Clone, Debug, Default)]
pub struct CoarseWatch(Option<coarse_streaming::CoarseHandle>);

impl CoarseWatch {
    /// Watching the plugin that `handle` is of (a server without the plugin is watched with `CoarseWatch::default()`).
    pub fn of(handle: coarse_streaming::CoarseHandle) -> Self {
        Self(Some(handle))
    }

    /// One tick of the server, and then the wait (with a deadline) for the thread that makes the nodes to finish what it was given.
    pub fn step(&self, server: &mut server::Server) {
        server.step();
        let Some(handle) = &self.0 else {
            return;
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while handle.worker_is_busy() {
            assert!(
                std::time::Instant::now() < deadline,
                "the thread that makes the nodes did not finish"
            );
            std::thread::yield_now();
        }
    }

    /// Whether no node is waiting to be made, or kept.
    pub fn is_done(&self) -> bool {
        self.0.as_ref().is_none_or(|handle| handle.counts().1 == 0)
    }
}
