//! What a game tells the shell about itself.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Debug;

use block_models::BlockTable;
use content_registry::IdentifierRegistry;
use namespaced_id::NamespacedId;
use plugin_host::Plugin;
use renderer::Camera;
use server::ServedPack;
use voxel_space::WorldPosition;
use winit::keyboard::KeyCode;
use world_storage::{LoadContext, WorldData};
use world_view::ViewChannels;

use crate::client_plugin::ClientPlugin;
use crate::package_data::{PackageData, ServerOnly};
use data_packs::{BodySupport, PackErrors, RawPack};

/// The visible traits a client has been told of materials, by the material's id: each trait's name and value, in order of the names.
pub type MaterialTraits = BTreeMap<NamespacedId, Vec<(NamespacedId, i64)>>;

/// A game's plugins, as the shell needs them to show and build worlds. Both the server and every
/// client have one.
pub trait GameContent: Debug + Send {
    /// The channels of a world's bricks that say what each voxel is drawn as: its block, and where
    /// the game has them, the state of the block (its shape) and the voxel's light.
    fn view_channels(&self) -> ViewChannels;

    /// What a client needs to show this game's world, which the server sends in its welcome: how
    /// every block looks, which channels the view reads, how bright unlit faces are. Made after the
    /// world is loaded, so that blocks from plugins that are not loaded are in it as unknown.
    fn package_data(&self) -> PackageData;

    /// How bright a face is that no light reaches, from 0 (black) to 255; see
    /// `renderer::Atmosphere::ambient_light`. Games with no light channel have light everywhere
    /// and are not affected.
    fn ambient_light(&self) -> u8 {
        self.package_data().ambient_light
    }

    /// What every block and state looks like and how it fills its cell, by block id. Built after
    /// the world is loaded, so that blocks from plugins that are not loaded are in it as unknown.
    /// Panics if the game's own definitions cannot make a table, which is a mistake the game's tests
    /// find.
    fn block_table(&self) -> BlockTable {
        self.package_data()
            .block_table()
            .unwrap_or_else(|error| panic!("the game's blocks cannot be used: {error}"))
    }

    /// The live values the game's client offers to screen files, with a sample of each.
    fn live_values(&self) -> Vec<data_packs::LiveValue> {
        Vec::new()
    }

    /// Adds the blocks of data packs and applies their patches, before a world is loaded. Returns what was skipped on
    /// purpose, one line each. A game that does not take packs says so.
    fn apply_packs(&mut self, _packs: &[RawPack]) -> Result<Vec<String>, PackErrors> {
        Err(PackErrors(vec![data_packs::PackError {
            file: "--packs".to_owned(),
            path: String::new(),
            message: "this game does not take packs".to_owned(),
        }]))
    }

    /// Makes the content the game's own with these packs, from the game as it was before any pack, while a server runs on it (`/reload`): every block keeps its
    /// number, one the packs no longer have stays as missing content, a new one takes the next number, and nothing changes if there is an error. A game that does not
    /// take packs, or whose rules do not follow a replaced package, says so.
    fn reload_packs(&mut self, _packs: &[RawPack]) -> Result<Vec<String>, PackErrors> {
        Err(PackErrors(vec![data_packs::PackError {
            file: "/reload".to_owned(),
            path: String::new(),
            message: "this game cannot replace its package while it runs".to_owned(),
        }]))
    }

    /// Makes there be blocks of these names, for those the game can make from a name alone (a material that was just discovered, or one a
    /// loaded world holds), and returns how many are new or newly defined; the others are left as they are. A game with no such blocks makes
    /// none, which is the default.
    fn define_blocks(&mut self, _identifiers: &[NamespacedId]) -> usize {
        0
    }

    /// Defines the blocks of the content's registries that the game can make from their names: done after a world is loaded, which brings
    /// names the content did not have.
    fn define_loaded_blocks(&mut self) -> usize {
        let mut names = Vec::new();
        for (_, registry) in self.registries() {
            let count = u32::try_from(registry.entry_count()).expect("fewer than 2^32 entries");
            names.extend((0..count).filter_map(|raw| registry.identifier_of_raw(raw).cloned()));
        }
        self.define_blocks(&names)
    }

    /// The generator of materials, and its version, that a planet is given the first time its materials are made, if the game makes materials for planets whose
    /// terrain has slots for them (see [`crate::place_planet_materials`]). None by default.
    fn material_generator(&self) -> Option<world_storage::MaterialGenerator> {
        None
    }

    /// The visible traits a material is given, drawn from the world's secret (`docs/specs/procedural-materials-spec.md`, section 2), in order of their names: what
    /// a server tells the clients it shows the material to. None by default.
    fn visible_traits(
        &self,
        _draws: &secret_derivation::MaterialDraws,
    ) -> Vec<(NamespacedId, i64)> {
        Vec::new()
    }

    /// The hidden properties a material is given, drawn from the world's secret: block properties and their values, which the server keeps and does not send
    /// ([`GameContent::keep_on_the_server`]). None by default.
    fn hidden_properties(
        &self,
        _draws: &secret_derivation::MaterialDraws,
    ) -> Vec<(NamespacedId, i64)> {
        Vec::new()
    }

    /// Gives blocks values of properties that stay on the server ([`PackageData::server_only`]). A game that gives no hidden properties need not take them, which
    /// is the default.
    fn keep_on_the_server(&mut self, _values: ServerOnly) {}

    /// What a program that shows the world does to the package a server sent before it draws with it: draws the pictures of the blocks that
    /// are drawn from their names (materials), which a server does not send, with the visible traits it has been told (`traits`, which has only materials
    /// it has been told of). The default does nothing.
    fn draw_pictures(&self, _package: &mut PackageData, _traits: &MaterialTraits) {}

    /// The packs this content was made with that clients keep as files (`docs/specs/pack-archive-spec.md`): a server made from this content tells its clients of
    /// them and sends the archive of each one that asks. None for a game that takes no packs, or when none was loaded.
    fn replicated_packs(&self) -> &[ServedPack] {
        &[]
    }

    /// Whether [`GameContent::replicated_packs`] is every pack this content was made with, which a client is told: only then can it load the packs it is sent and check
    /// that they make the package the server sends. True for content made of the game's own alone.
    fn packs_whole(&self) -> bool {
        true
    }

    /// Records which packs this content was made with that clients keep as files, after they were applied (and again after a reload). A game that takes no packs
    /// has nothing to keep them in.
    fn set_replicated_packs(&mut self, _packs: Vec<ServedPack>) {}

    /// What packs may put in the bodies of this game's worlds: the families of terrain generators they may name, and the levels they may put bodies in. A
    /// game with no bodies says nothing.
    fn body_support(&self) -> BodySupport {
        BodySupport::default()
    }

    /// The bodies a new world of this game has: its own and those of the packs loaded, by name.
    fn body_names(&self) -> Vec<NamespacedId> {
        Vec::new()
    }

    /// A new world with this seed.
    fn new_world(&self, seed: u64) -> WorldData;

    /// What loading a world file, or a server's description of a world, needs. `seed` is the
    /// world's: terrain generators are built from it.
    fn load_context(&mut self, seed: u64) -> LoadContext<'_>;

    /// The content tables a save or a description needs.
    fn registries(&self) -> Vec<(NamespacedId, &dyn IdentifierRegistry)>;
}

/// Where a player starts, in voxels, and which way they face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraStart {
    pub position: [f64; 3],
    pub yaw_degrees: f64,
    pub pitch_degrees: f64,
}

/// How a game draws terrain that is far away: as coarse nodes (`docs/specs/lod-spec.md`), which the client makes from the terrain generators and the server corrects where
/// the world has been edited. A game that does not say draws bricks around the camera and nothing beyond.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoarseDetail {
    /// How far, in voxels, terrain is drawn.
    pub maximum_distance: f64,
    /// How bright terrain that the generators made is: they know nothing of the light, so this is the light of everything far away that nobody has edited (the
    /// server is configured with the same).
    pub unlit: u8,
    /// How many pixels across a cell of a node may be before it is split: the lower, the finer the drawing and the more nodes.
    pub cell_pixels: f32,
    /// The most bytes a second of corrected nodes the client asks the server for.
    pub bytes_per_second: u32,
}

/// A game, as the shell runs it. Implemented by a unit struct in each game's crate.
///
/// The shell does everything that does not depend on the game: the window and camera, the
/// singleplayer server, joining it, streaming the world to the screen, screenshots, recording and
/// replay. The game says what it is, how its server behaves, and what the player's inputs do.
pub trait GameDefinition: Sized + 'static {
    type Content: GameContent + 'static;

    /// The game's id, such as `voxunami_cave:game`. Servers and recordings carry it.
    fn id() -> NamespacedId;
    /// The window title.
    fn title() -> &'static str;
    /// What to type after `voxunami` to start the game.
    fn command() -> &'static str;
    /// One line saying what the game is.
    fn summary() -> &'static str;
    /// The controls beyond moving and looking, as lines of help text.
    fn controls() -> &'static str;
    fn default_seed() -> u64;
    fn default_camera() -> CameraStart;
    /// How far, in voxels, the crosshair reaches.
    fn reach() -> f64;

    fn new_content() -> Self::Content;

    /// How many ticks a second the game's server runs. Most games want the default, 20.
    fn ticks_per_second() -> u32 {
        20
    }

    /// What gravity is in the game's worlds: the pull of a level and which bodies pull besides. The default is down at 5 metres a second a second and nothing pulls.
    fn gravity() -> voxel_space::GravitySettings {
        voxel_space::GravitySettings::default()
    }

    /// The levels whose own pull is not the base of [`GameDefinition::gravity`], by identifier (a level in space has none). A level a world does not have is ignored.
    fn level_gravity() -> Vec<(NamespacedId, [f64; 3])> {
        Vec::new()
    }

    /// Whether the server also decides which way the player looks (a game that steers the player's
    /// avatar, such as a worm): the camera then turns to the angles the server says, smoothly, and
    /// the mouse does not turn it. Only meaningful with [`GameDefinition::server_moves_players`].
    /// The default is no.
    fn server_sets_view() -> bool {
        false
    }

    /// Whether a crosshair is drawn in the middle of the view. A game that does not aim at anything
    /// has none. The default is yes.
    fn shows_crosshair() -> bool {
        true
    }

    /// Whether the other players are drawn as pillars where they are. A game whose players are
    /// visible in the world itself does not want them. The default is yes.
    fn shows_other_players() -> bool {
        true
    }

    /// Whether the server moves the players' bodies (gravity, collision) and says where each one is,
    /// instead of each player's program moving its own camera and reporting it. If so the shell
    /// does not report the camera: it sends [`GameDefinition::join_message`] when joining and
    /// [`GameDefinition::movement_message`] as keys are held, and shows the camera where the server
    /// says the player is, though the way the player faces stays their own. The default is no.
    fn server_moves_players() -> bool {
        false
    }

    /// What to tell a server that moves players, on joining, to be put at `position` (the start of the
    /// camera).
    fn join_message(_position: WorldPosition) -> Option<(NamespacedId, Vec<u8>)> {
        None
    }

    /// What the keys held and the way the camera faces ask of the player's body, as a message for a
    /// server that moves players. Sent when it changes, and now and then.
    fn movement_message(
        _keys: &HashSet<KeyCode>,
        _camera: &Camera,
    ) -> Option<(NamespacedId, Vec<u8>)> {
        None
    }
    /// How far terrain is drawn, if beyond the bricks round the camera it is. The default is not at all.
    fn coarse_detail() -> Option<CoarseDetail> {
        None
    }

    /// Whether the server tells a player of the ships that are too far for their bricks but look big enough to see, which are then drawn from nodes (`server::FarShipSettings`,
    /// `docs/specs/far-nodes-spec.md`). A game that says draws them only if it also draws terrain in coarse detail ([`GameDefinition::coarse_detail`]) and its server has the plugin that
    /// sends the nodes. The default is not at all.
    fn far_ships() -> Option<server::FarShipSettings> {
        None
    }

    /// How far the terrain of the level with this identifier is drawn, if beyond the bricks round the camera it is: what a window follows as the player goes from level to
    /// level (`Session::enable_level_detail`). The default is [`GameDefinition::coarse_detail`] for every level, so a game that says only that is drawn as it was.
    fn level_detail(level: &NamespacedId) -> Option<CoarseDetail> {
        let _ = level;
        Self::coarse_detail()
    }

    /// Whether the map of the level with this identifier is drawn without perspective: from a camera whose picture shows a thing as large far away as near, over a cut of one
    /// level of nodes (`docs/specs/viewpoints-spec.md` 6.5), as a map of a flat ground of hills is. The default is no: a map is a perspective camera that goes round its focus.
    fn orthographic_map(level: &NamespacedId) -> bool {
        let _ = level;
        false
    }

    /// The sun of the level with this identifier, if it has one: where it is by the world's clock, how much it lights, and the colour of the sky (see
    /// [`crate::sun::Sun`]). The default is no sun: the pictures are as the game's light makes them and the sky is the renderer's.
    fn sun(level: &NamespacedId) -> Option<crate::sun::Sun> {
        let _ = level;
        None
    }

    /// How far the terrain of a planet (a ship with terrain) is drawn, if beyond the bricks round the camera it is. The default is not at all. (`bytes_per_second` is how fast the server may tell the player of its
    /// corrections to the nodes of planets where they were edited, if the game has the plugin that makes them; 0 asks for none.)
    fn grid_detail() -> Option<CoarseDetail> {
        None
    }

    /// The plugins that are the server's rules. Each is given the world the server starts from when it
    /// is registered, and so finds any state it saved. The order of the list does not matter.
    fn plugins(content: &Self::Content) -> Vec<Box<dyn Plugin>>;

    /// The same plugins, every one that reads the blocks reading `package`, which the host replaces when the packs are read again (`/reload`); `None` for a game whose
    /// rules keep their own copy of what the blocks are, which is the default: such a game cannot be reloaded, and says so when it is asked.
    fn following_plugins(
        _content: &Self::Content,
        _package: &crate::SharedPackage,
    ) -> Option<Vec<Box<dyn Plugin>>> {
        None
    }

    /// The client halves of the game's plugins: what the client does with the server's messages, what a
    /// key, a mouse button or a typed `.`-command does, and what the HUD says. Made once for each
    /// session. The order of the list does not matter.
    fn client_plugins(_content: &Self::Content) -> Vec<Box<dyn ClientPlugin>> {
        Vec::new()
    }
}

/// The client plugins of a game whose identifier is no server plugin's. A client plugin is the client half of a server plugin and has its identifier, written
/// out again beside it: nothing but this ties the two, so a game checks it (a test of each game calls this and expects none), and a name that drifts is
/// found at once instead of as a half that does nothing.
pub fn unpaired_client_plugins<G: GameDefinition>() -> Vec<NamespacedId> {
    let content = G::new_content();
    let servers: HashSet<NamespacedId> = G::plugins(&content)
        .iter()
        .map(|plugin| plugin.id())
        .collect();
    let mut unpaired: Vec<NamespacedId> = G::client_plugins(&content)
        .iter()
        .map(|plugin| plugin.id())
        .filter(|id| !servers.contains(id))
        .collect();
    unpaired.sort();
    unpaired
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ExampleGame;

    #[test]
    fn a_game_with_no_client_plugins_has_none_that_are_unpaired() {
        assert!(unpaired_client_plugins::<ExampleGame>().is_empty());
    }
}
