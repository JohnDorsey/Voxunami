//! A game's content as one declared package: what a game that has one block registry, one set of
//! channels and one terrain generator says to the shell, instead of writing the same
//! [`GameContent`] by hand.
//!
//! A [`PackageSpec`] is everything a game declares about its world: the level players start in,
//! the channels of every voxel, which of them the view reads, the terrain generators, and how
//! the blocks look. [`ContentPackage`] builds worlds and loads them from it. This is the shape a
//! data-driven mod will fill in later, so what a spec holds is what a mod's manifest will need.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use block_models::{BlockDefinition, PropertyDeclaration, PropertySchema};
use content_registry::{IdentifierRegistry, Registry};
use namespaced_id::NamespacedId;
use terrain::{GeneratorFamily, GeneratorId, TerrainGenerator, WorldTerrain};
use voxel_grid::{ChannelDefinition, ChannelIndex, Grid, GridLayout};
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LevelIndex, Orientation, WorldPosition,
};
use world_storage::rail::{Centre, Orbit, Rail, Spin};
use world_storage::{
    GeneratorRecipe, GridTerrain, LevelData, LoadContext, MovingGrid, PilotLogout, RecipeError,
    WorldData,
};
use world_view::ViewChannels;

use crate::definition::GameContent;
use crate::package_data::{PackageData, ServerOnly, check_materials};
use data_packs::{
    Around, Body, BodyRail, BodySupport, GameInterface, GameTexture, InterfaceFiles, OrbitData,
    PackErrors, RawPack, Textures, Weight, load_packs, read_body, read_family_parameters,
    settle_game_pictures,
};
use server::ServedPack;

/// Makes a game's terrain generators for a world seed. The layout is the world's, for finding the
/// channels a generator writes.
pub type GeneratorFactory =
    Arc<dyn Fn(u64, &GridLayout) -> Registry<Arc<dyn TerrainGenerator>> + Send + Sync>;

/// Makes a game's families of terrain generators, which a world's recipes are made with. The layout is the world's, for finding the channels a generator writes.
pub type FamilyFactory =
    Arc<dyn Fn(&GridLayout) -> Vec<(NamespacedId, Arc<dyn GeneratorFamily>)> + Send + Sync>;

/// For a game that has no families: its generators are all code.
pub fn no_families() -> FamilyFactory {
    Arc::new(|_layout| Vec::new())
}

/// What a game declares about its world.
#[derive(Clone)]
pub struct PackageSpec {
    /// The level players start in, and the only one a new world has.
    pub level: NamespacedId,
    /// The kind of the block registry in world files (such as `my_game:block`).
    pub block_registry_kind: NamespacedId,
    /// The channels of every brick, in order. The first is conventionally the block channel.
    pub channels: Vec<ChannelDefinition>,
    /// Which channel holds each voxel's block, and where the game has them, its state and light.
    pub block_channel: NamespacedId,
    pub state_channel: Option<NamespacedId>,
    /// The channel holding each voxel's orientation, where the game's blocks can be turned.
    pub orientation_channel: Option<NamespacedId>,
    pub light_channel: Option<NamespacedId>,
    /// The properties of blocks that the game's plugins declare, besides the engine's.
    pub properties: Vec<PropertyDeclaration>,
    pub generators: GeneratorFactory,
    /// The families of terrain generators whose settings a world keeps as data (see [`WorldData::add_generator_recipe`]).
    pub families: FamilyFactory,
    /// How the parameters of those families are written in the body files of packs, and the levels a new world has (the names a body's `level` may take).
    pub body_support: BodySupport,
    /// The bodies a new world has before any pack adds its own: the name of each and the text of its file (as a pack's `bodies/` folder holds them).
    pub builtin_bodies: Vec<(NamespacedId, &'static str)>,
    /// The bodies a new world has that are made **after** the packs' (the game's own, as the others, and the packs may not replace them): so that the ships of the bodies of a pack have the
    /// numbers they had before the game had these, and what a game adds to a world does not move them. (The solar system of Cave's level `cosmos`.)
    pub late_builtin_bodies: Vec<(NamespacedId, &'static str)>,
    /// The pictures of the game's own blocks (the files of their plugins), which packs may replace by file name.
    pub textures: Vec<GameTexture>,
    /// How hard gravity pulls between bodies (the game's gravity constant, `GravitySettings::pull_strength`): what a body that is told how hard it pulls at its
    /// surface weighs is worked out with it.
    pub pull_strength: f64,
    /// The generator new regions are given, and the one used if a world's own is missing.
    pub default_generator: NamespacedId,
    /// Generators are assigned to cubes of 8 to the power of this many bricks per side (see
    /// `WorldTerrain`).
    pub assignment_cube_level: u8,
    /// How bright a face is that no light reaches, 0 to 255.
    pub ambient_light: u8,
    /// The game's own screens and looks, which packs may replace and add to, and the live values its client offers.
    pub interface: GameInterface,
}

impl fmt::Debug for PackageSpec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PackageSpec")
            .field("level", &self.level)
            .field("channels", &self.channels.len())
            .field("default_generator", &self.default_generator)
            .finish_non_exhaustive()
    }
}

/// A game's blocks and its declaration, as the shell's [`GameContent`].
#[derive(Debug)]
pub struct ContentPackage {
    blocks: Registry<BlockDefinition>,
    spec: PackageSpec,
    /// The bodies a new world has: the game's own, then the packs', then the game's late ones (`PackageSpec::late_builtin_bodies`), in the order they are made.
    bodies: Vec<(NamespacedId, Body)>,
    /// The game's own bodies that come last, which are in `bodies` too.
    late_bodies: Vec<(NamespacedId, Body)>,
    /// The pictures the blocks use, settled: which tiles there are and where, with the blocks told their places.
    textures: Textures,
    /// The screens and looks, the game's own with what the packs did to them.
    interface: InterfaceFiles,
    /// What the game itself made, before any pack: what a reload patches again, so that a patch is never made twice and one that is gone is undone.
    base: Base,
    /// The packs the content was made with that clients keep as files: what a server made from it tells its clients of.
    replicated: Vec<ServedPack>,
    /// The ids of the packs that were applied, whether or not they are replicated.
    applied: Vec<String>,
    /// The values of properties that blocks have on the server alone.
    server_only: ServerOnly,
}

/// The game's own blocks (with their pictures settled) and bodies, before any pack.
#[derive(Clone, Debug)]
struct Base {
    blocks: Vec<(NamespacedId, BlockDefinition)>,
    bodies: Vec<(NamespacedId, Body)>,
}

/// The blocks of a registry with their pictures settled against the game's own pictures: the colours that follow pictures worked out, and each block with a texture
/// told the places of its pictures among the tiles of the world. Panics if the game's own pictures are wrong, which is a mistake in the game's declaration.
fn settle_pictures(
    blocks: Registry<BlockDefinition>,
    game_textures: &[GameTexture],
) -> (Registry<BlockDefinition>, Textures) {
    let mut definitions: Vec<(NamespacedId, BlockDefinition)> = blocks
        .iter()
        .filter_map(|(_, entry)| Some((entry.identifier().clone(), entry.content()?.clone())))
        .collect();
    let textures = settle_game_pictures(&mut definitions, game_textures)
        .unwrap_or_else(|errors| panic!("the game's own pictures are wrong:\n{errors}"));
    let mut settled: std::collections::HashMap<NamespacedId, BlockDefinition> =
        definitions.into_iter().collect();
    let mut registry = Registry::new();
    for (_, entry) in blocks.iter() {
        let identifier = entry.identifier().clone();
        match settled.remove(&identifier) {
            Some(definition) => {
                registry
                    .register(identifier, definition)
                    .expect("the blocks of a registry are distinct");
            }
            None => {
                registry.register_missing(identifier);
            }
        }
    }
    (registry, textures)
}

impl ContentPackage {
    /// Panics if one of the game's own bodies is not a good body file, which is a mistake in the game's declaration.
    pub fn new(blocks: Registry<BlockDefinition>, spec: PackageSpec) -> Self {
        let (blocks, textures) = settle_pictures(blocks, &spec.textures);
        let interface = spec.interface.files.clone();
        let read_own = |own: &[(NamespacedId, &'static str)]| -> Vec<(NamespacedId, Body)> {
            own.iter()
                .map(|(identifier, text)| {
                    let file = format!(
                        "{}/bodies/{}.json",
                        identifier.namespace(),
                        identifier.name()
                    );
                    let (_, body) = read_body(
                        &file,
                        identifier.namespace(),
                        identifier.name(),
                        text,
                        &spec.body_support.context(),
                    )
                    .unwrap_or_else(|errors| {
                        panic!("the game's own body {identifier} is wrong:\n{errors}")
                    });
                    (identifier.clone(), body)
                })
                .collect()
        };
        let bodies = read_own(&spec.builtin_bodies);
        let late_bodies = read_own(&spec.late_builtin_bodies);
        let base = Base {
            blocks: blocks
                .iter()
                .filter_map(|(_, entry)| {
                    Some((entry.identifier().clone(), entry.content()?.clone()))
                })
                .collect(),
            bodies: bodies.clone(),
        };
        Self {
            blocks,
            spec,
            bodies: bodies
                .into_iter()
                .chain(late_bodies.iter().cloned())
                .collect(),
            late_bodies,
            textures,
            interface,
            base,
            replicated: Vec::new(),
            applied: Vec::new(),
            server_only: ServerOnly::new(),
        }
    }

    fn layout(&self) -> Arc<GridLayout> {
        Arc::new(GridLayout::new(self.spec.channels.clone()).expect("the channels are distinct"))
    }

    /// The channel with an identifier. Panics if the package has no such channel, which is a
    /// mistake in the game's declaration.
    pub fn channel(&self, identifier: &NamespacedId) -> ChannelIndex {
        self.layout()
            .channel_index(identifier)
            .unwrap_or_else(|| panic!("the package has no channel {identifier}"))
    }

    /// The channel holding each voxel's block.
    pub fn block_channel(&self) -> ChannelIndex {
        self.channel(&self.spec.block_channel)
    }

    /// The channel holding each voxel's orientation. Panics if the game has none.
    pub fn orientation_channel(&self) -> ChannelIndex {
        self.channel(
            self.spec
                .orientation_channel
                .as_ref()
                .expect("the package declares an orientation channel"),
        )
    }

    /// The channel holding each voxel's state. Panics if the game has none.
    pub fn state_channel(&self) -> ChannelIndex {
        self.channel(
            self.spec
                .state_channel
                .as_ref()
                .expect("the package declares a state channel"),
        )
    }

    fn generators(&self, seed: u64) -> Registry<Arc<dyn TerrainGenerator>> {
        (self.spec.generators)(seed, &self.layout())
    }

    fn families(&self) -> Vec<(NamespacedId, Arc<dyn GeneratorFamily>)> {
        (self.spec.families)(&self.layout())
    }

    /// Makes the package's bodies in a world that is being made, each as a held ship with the ground of its own generator (a recipe, named as the body is), in the
    /// order of the package: the game's own, then those of the packs. A body that is told how hard it pulls at its surface weighs what that takes at the game's
    /// pull strength: `g * r * r / pull_strength`, with `r` the radius its family reads. Nothing is made if any of them cannot be: the message names the body.
    pub fn add_bodies(&self, world: &mut WorldData) -> Result<(), String> {
        self.make_bodies(world, &mut Vec::new(), true)
    }

    /// As [`Self::add_bodies`], without the game's late bodies (`PackageSpec::late_builtin_bodies`): the world a test of ships starts in, whose first ship that the test makes is the next
    /// after the bodies of the packs, as it was before the game had any.
    pub fn add_bodies_without_the_late_ones(&self, world: &mut WorldData) -> Result<(), String> {
        self.make_bodies(world, &mut Vec::new(), false)
    }

    /// As [`Self::add_bodies`], and what it found that is wrong but does not stop a body from being made goes in `told`, one line each (a period of an orbit that is not the one
    /// the mass of what it goes round gives).
    fn make_bodies(
        &self,
        world: &mut WorldData,
        told: &mut Vec<String>,
        with_the_late_ones: bool,
    ) -> Result<(), String> {
        let pull_strength = self.spec.pull_strength;
        if !(pull_strength > 0.0 && pull_strength.is_finite()) {
            return Err(format!(
                "the pull of gravity is above nothing, not {pull_strength}"
            ));
        }
        struct Ready {
            identifier: NamespacedId,
            recipe: GeneratorRecipe,
            level: LevelIndex,
            body: Body,
            mass: f64,
            /// The period of its orbit, if it has one: the file's, or the one the mass of what it goes round gives.
            period: Option<f64>,
        }
        let mut ready: Vec<Ready> = Vec::new();
        // What each body weighs, for the period of an orbit round it.
        let mut masses: BTreeMap<NamespacedId, f64> = BTreeMap::new();
        let late = self.late_bodies.len();
        let wanted = if with_the_late_ones {
            &self.bodies[..]
        } else {
            &self.bodies[..self.bodies.len() - late]
        };
        for (identifier, body) in parents_first(wanted, if with_the_late_ones { late } else { 0 }) {
            let trouble = |why: String| format!("{identifier}: {why}");
            let level = world
                .level_index(&body.level)
                .ok_or_else(|| trouble(format!("the world has no level {}", body.level)))?;
            let parameters =
                read_family_parameters(&self.spec.body_support.families, body, world.world_seed)
                    .map_err(trouble)?;
            let taken = world
                .main()
                .terrain
                .generators()
                .runtime_id(identifier)
                .is_some();
            if taken {
                return Err(trouble(
                    RecipeError::NameTaken(identifier.clone()).to_string(),
                ));
            }
            let mass = match body.weight {
                Weight::Mass(mass) => mass,
                Weight::SurfaceGravity(gravity) => {
                    gravity * parameters.surface_radius * parameters.surface_radius / pull_strength
                }
            };
            if !(mass > 0.0 && mass <= data_packs::GREATEST_MASS) {
                return Err(trouble(format!(
                    "{mass} kilograms is not a weight a ship can have"
                )));
            }
            let mut period = None;
            if let Some(rail) = &body.rail {
                if let Some(orbit) = &rail.orbit
                    && let Around::Body(centre) = &orbit.around
                    && !ready.iter().any(|earlier| earlier.identifier == *centre)
                {
                    return Err(trouble(format!(
                        "it goes round {centre}, which is no body made before it"
                    )));
                }
                if let Some(orbit) = &rail.orbit {
                    period = Some(
                        self.period_of(identifier, orbit, &masses, told)
                            .map_err(trouble)?,
                    );
                }
                // (What it goes round is a body made before it, which is not a ship yet: the rest of the rail is made right here for what it can say.)
                rail_of(rail, period, |_| Centre::Point([0.0; 3])).map_err(trouble)?;
            }
            masses.insert(identifier.clone(), mass);
            ready.push(Ready {
                period,
                identifier: identifier.clone(),
                recipe: GeneratorRecipe {
                    instance: identifier.clone(),
                    family: body.family.clone(),
                    parameters: parameters.bytes,
                },
                level,
                body: body.clone(),
                mass,
            });
        }
        let layout = Arc::clone(world.main().overrides.layout());
        let mut made: BTreeMap<NamespacedId, GridId> = BTreeMap::new();
        for Ready {
            identifier,
            recipe,
            level,
            body,
            mass,
            period,
        } in ready
        {
            let generator = self
                .add_generator_recipe(world, recipe)
                .map_err(|error| format!("{identifier}: {error}"))?;
            let rail = body
                .rail
                .as_ref()
                .map(|rail| {
                    rail_of(rail, period, |name| {
                        Centre::Grid(*made.get(name).expect("it was found to be made before"))
                    })
                })
                .transpose()
                .map_err(|error| format!("{identifier}: {error}"))?;
            let ship = world.grids_mut().create(MovingGrid {
                hull: None,
                level,
                pose: GridPose::new(
                    WorldPosition::from_voxels(body.position),
                    Orientation::IDENTITY,
                ),
                linear_velocity: [0.0; 3],
                angular_velocity: [0.0; 3],
                mass,
                centre_of_mass: [0.0; 3],
                held: true,
                frozen: false,
                on_pilot_logout: PilotLogout::Stay,
                voxels: Grid::new(Arc::clone(&layout)),
                terrain: Some(GridTerrain {
                    generator,
                    extent: BrickBox::around(BrickCoordinate::ORIGIN, body.extent_bricks),
                    mass,
                    atmosphere_radius: body.atmosphere_radius,
                }),
                rail,
                sections: Vec::new(),
            });
            made.insert(identifier, ship);
        }
        // The ships that are on rails are where their rails say at the start of the world (a new world is at time 0).
        if let Some(grid) = world.put_ships_on_their_rails(0.0).first() {
            return Err(format!(
                "the rail of ship {grid} puts it where the world cannot hold it"
            ));
        }
        Ok(())
    }

    /// The period of the orbit of a body: the file's if it has one, and if it goes round a body, the one that Kepler's third law gives, T = 2 pi sqrt(a^3 / mu) with mu the game's
    /// pull strength times the mass of that body. When the file has one too and it is more than [`PERIOD_TOLERANCE`] of the computed one away (its size: a retrograde
    /// orbit is as right as a prograde one) the file's is the one used and `told` says that it is not the one the mass gives. An orbit round a point has no mass, so it needs a period.
    fn period_of(
        &self,
        identifier: &NamespacedId,
        orbit: &OrbitData,
        masses: &BTreeMap<NamespacedId, f64>,
        told: &mut Vec<String>,
    ) -> Result<f64, String> {
        let Around::Body(centre) = &orbit.around else {
            return orbit.period.ok_or_else(|| {
                "an orbit round a point needs a period: a point has no mass to work one out from"
                    .to_owned()
            });
        };
        let mass = masses[centre];
        let mu = self.spec.pull_strength * mass;
        let computed =
            std::f64::consts::TAU * libm::sqrt(orbit.radius * orbit.radius * orbit.radius / mu);
        let Some(given) = orbit.period else {
            return Ok(computed);
        };
        if (given.abs() - computed).abs() > PERIOD_TOLERANCE * computed {
            told.push(format!(
                "{identifier}: its period of {given:?} seconds is {:.3} percent from the {computed:?} seconds that Kepler's third law gives for a semi-major axis of {:?} voxels round {centre}, \
                 which weighs {mass:?} kilograms at a pull strength of {:?}; the period of the file is used",
                100.0 * (given.abs() - computed) / computed,
                orbit.radius,
                self.spec.pull_strength,
            ));
        }
        Ok(given)
    }

    /// Whether the bodies of the package can be made in a new world: makes them in one with the levels the package says it has, and throws it away. What it found that is wrong but
    /// not enough to refuse the packs is returned, one line each.
    fn check_bodies(&self) -> Result<Vec<String>, String> {
        if self.bodies.is_empty() {
            return Ok(Vec::new());
        }
        let levels: Vec<(NamespacedId, NamespacedId)> = self
            .spec
            .body_support
            .levels
            .iter()
            .map(|level| (level.clone(), self.spec.default_generator.clone()))
            .collect();
        let mut told = Vec::new();
        self.make_bodies(&mut self.new_world_of(0, &levels), &mut told, true)?;
        Ok(told)
    }

    /// Adds a terrain generator made from a recipe to a world of this package (see [`WorldData::add_generator_recipe`]), with the package's families.
    pub fn add_generator_recipe(
        &self,
        world: &mut WorldData,
        recipe: GeneratorRecipe,
    ) -> Result<GeneratorId, RecipeError> {
        world.add_generator_recipe(recipe, &self.families())
    }

    /// A level that starts with nothing edited and `default` for the generator of its regions.
    fn new_level(&self, seed: u64, default: &NamespacedId) -> LevelData {
        let generators = self.generators(seed);
        let default = generators
            .runtime_id(default)
            .expect("the package's generators include the default of every level");
        let terrain = WorldTerrain::new(generators, default, self.spec.assignment_cube_level)
            .expect("the default generator is available");
        LevelData::new(terrain, Grid::new(self.layout()))
    }

    /// A new world with these levels, each with its identifier and the generator that is the default of its regions, in this order: the first is the main level,
    /// where players start. Nothing is edited, and there are no bodies yet ([`ContentPackage::add_bodies`]). (The world of [`GameContent::new_world`] is the one
    /// level of the spec, with the spec's default generator.)
    ///
    /// Panics with no levels, or with a generator the package does not have, which are mistakes in the game's declaration.
    pub fn new_world_of(&self, seed: u64, levels: &[(NamespacedId, NamespacedId)]) -> WorldData {
        let [(first_id, first_default), rest @ ..] = levels else {
            panic!("a world has at least one level");
        };
        let mut world = WorldData::new(seed, first_id.clone(), self.new_level(seed, first_default));
        for (level_id, default) in rest {
            world
                .add_level(level_id.clone(), self.new_level(seed, default))
                .expect("the levels of a package have distinct identifiers and the same channels");
        }
        world
    }

    /// Makes there be these blocks, for blocks a game makes from their names (a material), while the world runs or after one is loaded: one
    /// the registry does not have is added at its end, and one it has with no definition gets this one, at the number it has. A block that
    /// has a definition keeps it. Returns how many are new or newly defined. The definitions must be ones the block table can be made of.
    pub fn define_blocks(&mut self, blocks: &[(NamespacedId, BlockDefinition)]) -> usize {
        let mut wanted: BTreeMap<&NamespacedId, &BlockDefinition> = BTreeMap::new();
        let mut in_order = Vec::new();
        for (identifier, definition) in blocks {
            let defined = self
                .blocks
                .runtime_id(identifier)
                .and_then(|number| self.blocks.entry(number))
                .is_some_and(|entry| entry.content().is_some());
            // (Asked for twice, the first stands.)
            if !defined && !wanted.contains_key(identifier) {
                wanted.insert(identifier, definition);
                in_order.push(identifier);
            }
        }
        if wanted.is_empty() {
            return 0;
        }
        // (A registry does not change an entry, so it is made again, every entry at its number.)
        let mut registry = Registry::new();
        for (_, entry) in self.blocks.iter() {
            let identifier = entry.identifier().clone();
            match entry.content().or_else(|| wanted.get(&identifier).copied()) {
                Some(definition) => {
                    registry
                        .register(identifier, definition.clone())
                        .expect("the blocks of a registry are distinct");
                }
                None => {
                    registry.register_missing(identifier);
                }
            }
        }
        for identifier in in_order {
            if registry.runtime_id(identifier).is_none() {
                registry
                    .register(identifier.clone(), wanted[identifier].clone())
                    .expect("the identifier was just found to be free");
            }
        }
        self.blocks = registry;
        wanted.len()
    }

    /// Gives blocks values of properties that are **kept on the server** ([`PackageData::server_only`]): by block, each property and its value in every state. What a block
    /// was given before is replaced. A block keeps them whatever happens to its definition (packs applied or read again).
    pub fn keep_on_the_server(&mut self, values: ServerOnly) {
        self.server_only.extend(values);
    }

    /// Adds the blocks of data packs and applies their patches (see the `data_packs` crate). The game's own blocks
    /// keep their numbers and the packs' blocks follow them. Returns what was skipped on purpose, one line each.
    /// Nothing changes if there is an error: the packs are not loaded at all. Call it before a world is loaded,
    /// so that its blocks are not taken for blocks of a plugin that is missing.
    pub fn apply_packs(&mut self, packs: &[RawPack]) -> Result<Vec<String>, PackErrors> {
        let package = self.package_data();
        let base: Vec<(NamespacedId, BlockDefinition)> = package
            .blocks
            .iter()
            .filter_map(|(identifier, definition)| Some((identifier.clone(), definition.clone()?)))
            .collect();
        let bodies = self.bodies.clone();
        let interface = self.interface.clone();
        let (candidate, warnings) = self.with_packs(&base, bodies, &interface, packs)?;
        *self = candidate;
        Ok(warnings)
    }

    /// Makes the content the game's own with these packs, as `apply_packs` does, but from the game's blocks as they were before any pack, so that it can be done
    /// again while a server runs (`hot-reload-plan.md`, step 5): a patch is not made twice, a patch or a pack that is gone from `packs` is undone. Every block keeps
    /// its number; one the packs no longer have stays where it is as missing content, as a block of a plugin that is not there does; a new one takes the next
    /// number. Returns what was skipped on purpose, one line each. Nothing changes if there is an error.
    pub fn reload_packs(&mut self, packs: &[RawPack]) -> Result<Vec<String>, PackErrors> {
        let base = self.base.clone();
        let interface = self.spec.interface.files.clone();
        let (candidate, warnings) =
            self.with_packs(&base.blocks, base.bodies, &interface, packs)?;
        *self = candidate;
        Ok(warnings)
    }

    /// The content this one would be with these packs over `base` (the game's blocks, and its bodies) instead of what it holds; this one is not changed.
    fn with_packs(
        &self,
        base: &[(NamespacedId, BlockDefinition)],
        base_bodies: Vec<(NamespacedId, Body)>,
        interface: &InterfaceFiles,
        packs: &[RawPack],
    ) -> Result<(Self, Vec<String>), PackErrors> {
        let package = self.package_data();
        let loaded = load_packs(
            packs,
            base,
            &self.spec.textures,
            &GameInterface {
                files: interface.clone(),
                live_values: self.spec.interface.live_values.clone(),
            },
            &package.properties,
            &self.spec.body_support.context(),
        )?;

        let mut blocks = Registry::new();
        let changed: std::collections::HashMap<&NamespacedId, &BlockDefinition> = loaded
            .blocks
            .iter()
            .map(|(identifier, definition)| (identifier, definition))
            .collect();
        for (_, entry) in self.blocks.iter() {
            let identifier = entry.identifier().clone();
            match changed.get(&identifier) {
                // (A block that was missing content and that the packs have again is itself again, where it was.)
                Some(definition) => {
                    blocks
                        .register(identifier, (*definition).clone())
                        .expect("the blocks of a registry are distinct");
                }
                // A block of a pack that the packs no longer have (the game's own are all in `loaded`), or of a plugin that is not there, keeps its number, with
                // nothing to say what it is.
                None => {
                    blocks.register_missing(identifier);
                }
            }
        }
        for (identifier, definition) in &loaded.blocks {
            if blocks.runtime_id(identifier).is_none() {
                blocks
                    .register(identifier.clone(), definition.clone())
                    .expect("the identifier was just found to be free");
            }
        }
        let candidate = Self {
            blocks,
            spec: self.spec.clone(),
            bodies: base_bodies
                .into_iter()
                .filter(|(identifier, _)| {
                    !self.late_bodies.iter().any(|(late, _)| late == identifier)
                })
                .chain(loaded.bodies.iter().cloned())
                .chain(self.late_bodies.iter().cloned())
                .collect(),
            late_bodies: self.late_bodies.clone(),
            textures: loaded.textures,
            interface: loaded.interface,
            base: self.base.clone(),
            replicated: self.replicated.clone(),
            applied: packs.iter().map(|pack| pack.folder.clone()).collect(),
            server_only: self.server_only.clone(),
        };
        // The renderer cannot draw more colours than it has: say so now, not when a window opens.
        let table = candidate
            .package_data()
            .block_table()
            .map_err(|error| pack_problem(error.to_string()))?;
        check_materials(&table).map_err(|error| pack_problem(error.to_string()))?;
        // The bodies must be makeable, which only a world can say (their weight, the names of their generators): in a world of no seed that is thrown away.
        let mut warnings = loaded.warnings;
        warnings.extend(candidate.check_bodies().map_err(pack_problem)?);
        Ok((candidate, warnings))
    }
}

/// How far from the period that the mass of what it goes round gives the period of an orbit in a file may be, in parts of that period, before the packs are told (the owner's
/// choice, 2026-11-01: a pack author writes round numbers, and a tighter tolerance would complain of most of them).
const PERIOD_TOLERANCE: f64 = 1.0e-3;

/// A rail as the world holds it, from the numbers of a body file (seconds, degrees, bodies by name): the centre an orbit goes round, when it is a body, is
/// what `centre_of` makes of its name.
fn rail_of(
    data: &BodyRail,
    period: Option<f64>,
    centre_of: impl Fn(&NamespacedId) -> Centre,
) -> Result<Rail, String> {
    let radians = |degrees: f64| degrees * (std::f64::consts::PI / 180.0);
    let spin = data
        .spin
        .as_ref()
        .map(|spin| {
            let turning = Spin::new(spin.axis, spin.period, radians(spin.angle_degrees))?;
            match spin.precession {
                Some(precession) => turning.precessing(precession.axis, precession.period),
                None => Ok(turning),
            }
        })
        .transpose()
        .map_err(|error| error.to_string())?;
    let orbit = data
        .orbit
        .as_ref()
        .map(|orbit| {
            let around = match &orbit.around {
                Around::Point(point) => Centre::Point(*point),
                Around::Body(name) => centre_of(name),
            };
            let ellipse = Orbit::elliptical(
                around,
                orbit.normal,
                orbit.radius,
                orbit.ratio,
                radians(orbit.periapsis_degrees),
                period.ok_or("an orbit has no period")?,
                radians(orbit.phase_degrees),
            )
            .map_err(|error| error.to_string())?;
            Ok::<_, String>(match &data.series {
                Some(series) => ellipse.following(Arc::clone(series)),
                None => ellipse,
            })
        })
        .transpose()?;
    Ok(Rail { spin, orbit })
}

fn pack_problem(message: String) -> PackErrors {
    PackErrors(vec![data_packs::PackError {
        file: "the packs together".to_owned(),
        path: String::new(),
        message,
    }])
}

impl GameContent for ContentPackage {
    fn live_values(&self) -> Vec<data_packs::LiveValue> {
        self.spec.interface.live_values.clone()
    }

    fn keep_on_the_server(&mut self, values: ServerOnly) {
        ContentPackage::keep_on_the_server(self, values);
    }

    fn view_channels(&self) -> ViewChannels {
        ViewChannels::new(
            self.block_channel(),
            self.spec.state_channel.as_ref().map(|id| self.channel(id)),
            self.spec.light_channel.as_ref().map(|id| self.channel(id)),
        )
        .with_orientations(
            self.spec
                .orientation_channel
                .as_ref()
                .map(|id| self.channel(id)),
        )
    }

    fn package_data(&self) -> PackageData {
        let mut properties = PropertySchema::new();
        for declaration in &self.spec.properties {
            properties
                .declare(declaration.clone())
                .unwrap_or_else(|error| {
                    panic!("the package's properties are inconsistent: {error}")
                });
        }
        PackageData {
            properties,
            block_registry: self.spec.block_registry_kind.clone(),
            blocks: self
                .blocks
                .iter()
                .map(|(_, entry)| (entry.identifier().clone(), entry.content().cloned()))
                .collect(),
            block_channel: self.spec.block_channel.clone(),
            state_channel: self.spec.state_channel.clone(),
            orientation_channel: self.spec.orientation_channel.clone(),
            light_channel: self.spec.light_channel.clone(),
            ambient_light: self.spec.ambient_light,
            interface: self.interface.clone(),
            body_looks: self
                .bodies
                .iter()
                .map(|(identifier, body)| (identifier.clone(), body.far_look))
                .collect(),
            tile_classes: self
                .textures
                .classes()
                .into_iter()
                .map(|(_, tiles)| tiles.into_iter().cloned().collect())
                .collect(),
            server_only: self.server_only.clone(),
        }
    }

    fn new_world(&self, seed: u64) -> WorldData {
        self.new_world_of(
            seed,
            &[(self.spec.level.clone(), self.spec.default_generator.clone())],
        )
    }

    fn load_context(&mut self, seed: u64) -> LoadContext<'_> {
        let generators = self.generators(seed);
        let families = self.families();
        LoadContext {
            channels: self.spec.channels.clone(),
            registries: vec![(self.spec.block_registry_kind.clone(), &mut self.blocks)],
            generators,
            families,
            fallback_default_generator: self.spec.default_generator.clone(),
            assignment_cube_level: self.spec.assignment_cube_level,
            legacy_level: self.spec.level.clone(),
        }
    }

    fn registries(&self) -> Vec<(NamespacedId, &dyn IdentifierRegistry)> {
        vec![(self.spec.block_registry_kind.clone(), &self.blocks)]
    }

    fn body_support(&self) -> BodySupport {
        self.spec.body_support.clone()
    }

    fn replicated_packs(&self) -> &[ServedPack] {
        &self.replicated
    }

    fn set_replicated_packs(&mut self, packs: Vec<ServedPack>) {
        self.replicated = packs;
    }

    fn packs_whole(&self) -> bool {
        self.applied.iter().all(|applied| {
            self.replicated
                .iter()
                .any(|pack| pack.listing().id == *applied)
        })
    }

    fn body_names(&self) -> Vec<NamespacedId> {
        self.bodies
            .iter()
            .map(|(identifier, _)| identifier.clone())
            .collect()
    }
}

/// The bodies in the order they are made: that of the files (the packs, and their files' names) except that a body that goes round another body is made after it, because a ship
/// is made with the number of what it goes round already given. So a file may be named for what it is and not for where it sorts (`mars` for a planet and `moon` for a moon of the Earth,
/// which come in the wrong order by name). The last `late` bodies are the game's late ones (`PackageSpec::late_builtin_bodies`) and are made after the others as far as they can be: a body
/// of a pack that waits for one of them (that goes round the Earth of the solar system) is made after it, and the rest are not moved. A body that goes round one that is not among the bodies,
/// or that is in a ring of bodies that go round each other, is left where its file puts it, and is refused by the check that what it goes round was made before it, which says which.
fn parents_first(bodies: &[(NamespacedId, Body)], late: usize) -> Vec<&(NamespacedId, Body)> {
    fn centre_of(body: &Body) -> Option<&NamespacedId> {
        match body.rail.as_ref().and_then(|rail| rail.orbit.as_ref()) {
            Some(OrbitData {
                around: Around::Body(centre),
                ..
            }) => Some(centre),
            _ => None,
        }
    }
    /// One look over the bodies that wait, in order: what can be made now is, and what cannot waits on.
    fn one_pass<'a>(
        waiting: Vec<&'a (NamespacedId, Body)>,
        made: &mut Vec<&'a (NamespacedId, Body)>,
        all: &[(NamespacedId, Body)],
    ) -> Vec<&'a (NamespacedId, Body)> {
        let mut later = Vec::new();
        for entry in waiting {
            let ready = centre_of(&entry.1).is_none_or(|centre| {
                made.iter().any(|(name, _)| name == centre)
                    || !all.iter().any(|(name, _)| name == centre)
            });
            if ready {
                made.push(entry);
            } else {
                later.push(entry);
            }
        }
        later
    }
    let (first, last) = bodies.split_at(bodies.len() - late.min(bodies.len()));
    let mut made: Vec<&(NamespacedId, Body)> = Vec::new();
    let mut waiting_first: Vec<&(NamespacedId, Body)> = first.iter().collect();
    let mut waiting_last: Vec<&(NamespacedId, Body)> = last.iter().collect();
    loop {
        let before = made.len();
        waiting_first = one_pass(waiting_first, &mut made, bodies);
        if made.len() > before {
            continue;
        }
        waiting_last = one_pass(waiting_last, &mut made, bodies);
        if made.len() == before {
            break;
        }
    }
    // (A ring, or what goes round a body that waits for a ring: the rest stay as they are, and the load says which cannot be made.)
    made.append(&mut waiting_first);
    made.append(&mut waiting_last);
    made
}

#[cfg(test)]
mod tests {
    use voxel_grid::Brick;
    use voxel_space::BrickCoordinate;
    use world_storage::ParsedWorld;

    use super::*;

    fn id(text: &str) -> NamespacedId {
        text.parse().unwrap()
    }

    #[derive(Debug)]
    struct Empty;

    impl TerrainGenerator for Empty {
        fn generate_brick(&self, layout: &GridLayout, _coordinate: BrickCoordinate) -> Brick {
            Brick::new(layout)
        }
    }

    fn package() -> ContentPackage {
        package_with(None, Vec::new())
    }

    /// The test game, with one more block if `extra` has it, and these pictures of its own.
    fn package_with(
        extra: Option<(&str, BlockDefinition)>,
        textures: Vec<GameTexture>,
    ) -> ContentPackage {
        let mut blocks = Registry::new();
        blocks
            .register(id("test_game:air"), BlockDefinition::air())
            .unwrap();
        blocks
            .register(id("test_game:rock"), BlockDefinition::cube([0.5; 3]))
            .unwrap();
        if let Some((name, definition)) = extra {
            blocks.register(id(name), definition).unwrap();
        }
        ContentPackage::new(
            blocks,
            PackageSpec {
                textures,
                level: id("test_game:main"),
                block_registry_kind: id("test_game:block"),
                channels: vec![
                    ChannelDefinition::content(id("test_game:block"), 0, id("test_game:block")),
                    ChannelDefinition::number(id("test_game:state"), 0),
                ],
                block_channel: id("test_game:block"),
                state_channel: Some(id("test_game:state")),
                orientation_channel: None,
                light_channel: None,
                properties: Vec::new(),
                generators: Arc::new(|_seed, _layout| {
                    let mut generators: Registry<Arc<dyn TerrainGenerator>> = Registry::new();
                    generators
                        .register(id("test_game:empty_v1"), Arc::new(Empty))
                        .unwrap();
                    generators
                }),
                families: Arc::new(|_layout| {
                    let family: Arc<dyn GeneratorFamily> = Arc::new(NothingFamily);
                    vec![(id("test_game:nothing_family_v1"), family)]
                }),
                body_support: BodySupport {
                    families: vec![(id("test_game:nothing_family_v1"), Arc::new(RockData))],
                    levels: vec![id("test_game:main")],
                },
                builtin_bodies: vec![(id("test_game:boulder"), BOULDER)],
                late_builtin_bodies: Vec::new(),
                pull_strength: 2.0e-10,
                default_generator: id("test_game:empty_v1"),
                assignment_cube_level: 3,
                ambient_light: 90,
                interface: Default::default(),
            },
        )
    }

    /// The data side of the same family: the radius is all it takes, and the bytes are the radius and the seed of the world.
    #[derive(Debug)]
    struct RockData;

    impl data_packs::FamilyData for RockData {
        fn schema(&self) -> serde_json::Value {
            serde_json::json!({ "type": "object" })
        }

        fn read(
            &self,
            parameters: &serde_json::Value,
            world_seed: u64,
        ) -> Result<data_packs::FamilyParameters, Vec<data_packs::FamilyProblem>> {
            let radius = parameters["radius"].as_f64().ok_or_else(|| {
                vec![data_packs::FamilyProblem {
                    path: "/radius".to_owned(),
                    message: "a radius".to_owned(),
                }]
            })?;
            let mut bytes = radius.to_bits().to_le_bytes().to_vec();
            bytes.extend_from_slice(&world_seed.to_le_bytes());
            Ok(data_packs::FamilyParameters {
                bytes,
                surface_radius: radius,
            })
        }
    }

    /// The package's own body: a boulder of 50 voxels, at (100, 0, -40) in the level of the package.
    const BOULDER: &str = r#"{ "level": "test_game:main", "position": [100, 0, -40],
        "terrain": { "family": "test_game:nothing_family_v1", "parameters": { "radius": 50 } },
        "extent_bricks": 3, "surface_gravity": 4 }"#;

    /// A family whose generators make nothing, however they are set.
    #[derive(Debug)]
    struct NothingFamily;

    impl GeneratorFamily for NothingFamily {
        fn build(
            &self,
            _parameters: &[u8],
        ) -> Result<Arc<dyn TerrainGenerator>, terrain::FamilyError> {
            Ok(Arc::new(Empty))
        }
    }

    #[test]
    fn a_recipe_made_with_the_packages_families_is_in_the_world_and_is_made_again_when_it_is_loaded()
     {
        let content = package();
        let mut world = content.new_world(42);
        let recipe = GeneratorRecipe {
            instance: id("test_game:the_moon"),
            family: id("test_game:nothing_family_v1"),
            parameters: vec![1, 2, 3],
        };
        let made = content
            .add_generator_recipe(&mut world, recipe.clone())
            .unwrap();
        assert_eq!(
            world
                .main()
                .terrain
                .generators()
                .runtime_id(&id("test_game:the_moon")),
            Some(made)
        );
        // A family the package does not have is refused.
        let mut stranger = recipe.clone();
        stranger.instance = id("test_game:the_sun");
        stranger.family = id("somebody_else:star_family_v1");
        assert_eq!(
            content.add_generator_recipe(&mut world, stranger),
            Err(RecipeError::UnknownFamily(id(
                "somebody_else:star_family_v1"
            )))
        );

        let bytes = world.save(&content.registries()).unwrap();
        let mut later = package();
        let parsed = ParsedWorld::parse(&bytes).unwrap();
        let (loaded, report) = parsed.load(later.load_context(42)).unwrap();
        assert!(report.missing_content.is_empty() && report.refused_recipes.is_empty());
        assert_eq!(loaded.generator_recipes(), &[recipe]);
        let generators = loaded.main().terrain.generators();
        let number = generators.runtime_id(&id("test_game:the_moon")).unwrap();
        assert!(!generators.entry(number).unwrap().is_missing());
        assert_eq!(loaded.save(&later.registries()).unwrap(), bytes);
    }

    /// The bytes of a PNG of one colour, `size` pixels on a side.
    fn picture_bytes(size: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..size * size).flat_map(|_| rgba).collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        bytes
    }

    fn game_picture(name: &str, size: u32, rgba: [u8; 4]) -> GameTexture {
        GameTexture {
            id: id(name),
            file: format!("test_game/textures/{name}.png"),
            bytes: picture_bytes(size, rgba),
        }
    }

    #[test]
    fn a_game_with_no_pictures_has_no_tiles_in_its_package() {
        assert!(package().package_data().tile_classes.is_empty());
    }

    #[test]
    fn a_game_with_pictures_settles_its_blocks_and_its_package_carries_the_tiles_and_tells_each_block_where_its_pictures_are()
     {
        let wood = BlockDefinition::cube([0.0; 3])
            .with_texture(id("test_game:wood"))
            .with_color_from_pictures();
        let content = package_with(
            Some(("test_game:wood", wood)),
            vec![
                game_picture("test_game:wood_top", 16, [255, 255, 255, 255]),
                game_picture("test_game:wood_side", 8, [0, 0, 0, 255]),
                game_picture("test_game:unused", 32, [9, 9, 9, 255]),
            ],
        );
        let package = content.package_data();
        // Two sizes are in use (the 32 is not used by a block), smallest first.
        let sizes: Vec<(u32, usize)> = package
            .tile_classes
            .iter()
            .map(|class| (class[0].size(), class.len()))
            .collect();
        assert_eq!(sizes, [(8, 1), (16, 1)]);
        let (_, wood) = package
            .blocks
            .iter()
            .find(|(identifier, _)| *identifier == id("test_game:wood"))
            .unwrap();
        let wood = wood.as_ref().unwrap();
        let pictures = wood.pictures().copied().expect("the block was told");
        assert_eq!((pictures.top.class(), pictures.top.layer()), (1, 0));
        assert_eq!((pictures.side.class(), pictures.side.layer()), (0, 0));
        assert_eq!(
            pictures.bottom, pictures.top,
            "no bottom picture: the top's"
        );
        // The colour is the average, which is a fifth of the light: the top white once, the side black four times.
        for component in wood.color {
            assert!((component - 0.4845).abs() < 1e-3, "{:?}", wood.color);
        }
        assert_eq!(PackageData::decode(&package.encode()), Ok(package));
    }

    #[test]
    fn a_pictures_specular_and_normal_files_are_its_companions_in_the_package_and_not_pictures_and_cross_the_wire_with_it()
     {
        let lamp = BlockDefinition::cube([0.0; 3])
            .with_texture(id("test_game:lamp"))
            .with_color_from_pictures();
        let content = package_with(
            Some(("test_game:lamp", lamp)),
            vec![
                game_picture("test_game:lamp", 8, [250, 240, 200, 255]),
                game_picture("test_game:lamp_s", 8, [10, 20, 30, 77]),
                game_picture("test_game:lamp_n", 8, [128, 128, 255, 200]),
            ],
        );
        let package = content.package_data();
        assert_eq!(package.tile_classes.len(), 1);
        assert_eq!(package.tile_classes[0].len(), 1, "one picture, not three");
        let lamp = &package.tile_classes[0][0];
        assert_eq!(&lamp.rgba()[0..4], [250, 240, 200, 255]);
        assert_eq!(&lamp.specular().unwrap()[0..4], [10, 20, 30, 77]);
        assert_eq!(&lamp.normal().unwrap()[0..4], [128, 128, 255, 200]);
        let decoded = PackageData::decode(&package.encode()).unwrap();
        assert_eq!(decoded.tile_classes[0][0], *lamp);
    }

    #[test]
    fn packs_that_bring_pictures_change_the_tiles_and_the_places_the_blocks_are_told() {
        let mut content = package_with(
            None,
            vec![game_picture("test_game:gravel", 16, [100, 100, 100, 255])],
        );
        assert!(
            content.package_data().tile_classes.is_empty(),
            "no block uses it"
        );
        let pack = RawPack {
            screens: Vec::new(),
            styles: Vec::new(),
            screen_additions: Vec::new(),
            languages: Vec::new(),
            textures: vec![data_packs::RawTexture {
                name: "path".to_owned(),
                bytes: picture_bytes(32, [200, 100, 50, 255]),
            }],
            folder: "my_pack".to_owned(),
            manifest: r#"{ "id": "my_pack", "depends_on": ["test_game"] }"#.to_owned(),
            blocks: vec![
                data_packs::RawFile {
                    name: "path".to_owned(),
                    text: r#"{ "texture": "path" }"#.to_owned(),
                },
                data_packs::RawFile {
                    name: "gravel".to_owned(),
                    text: r#"{ "texture": "test_game:gravel" }"#.to_owned(),
                },
            ],
            patches: Vec::new(),
            bodies: Vec::new(),
        };
        content.apply_packs(&[pack]).unwrap();
        let package = content.package_data();
        let sizes: Vec<u32> = package
            .tile_classes
            .iter()
            .map(|class| class[0].size())
            .collect();
        assert_eq!(sizes, [16, 32]);
        let place = |name: &str| {
            let (_, definition) = package
                .blocks
                .iter()
                .find(|(identifier, _)| *identifier == id(name))
                .unwrap();
            definition
                .as_ref()
                .unwrap()
                .pictures()
                .copied()
                .unwrap()
                .top
        };
        assert_eq!(place("my_pack:gravel").class(), 0);
        assert_eq!(place("my_pack:path").class(), 1);
        assert_eq!(PackageData::decode(&package.encode()), Ok(package));
    }

    #[test]
    fn the_package_says_what_its_spec_declares() {
        let content = package();
        assert_eq!(content.block_channel().get(), 0);
        assert_eq!(content.state_channel().get(), 1);
        assert_eq!(content.ambient_light(), 90);
        let view = content.view_channels();
        assert_eq!(
            (view.blocks.get(), view.states.map(|s| s.get()), view.light),
            (0, Some(1), None)
        );
        assert_eq!(content.block_table().block_count(), 2);
        assert_eq!(content.registries().len(), 1);
    }

    #[test]
    #[should_panic(expected = "the package has no channel test_game:nothing")]
    fn asking_for_a_channel_that_was_not_declared_is_a_loud_mistake() {
        package().channel(&id("test_game:nothing"));
    }

    #[test]
    fn a_new_world_is_in_the_declared_level_unedited_and_saves_and_loads_back_the_same() {
        let content = package();
        let world = content.new_world(42);
        assert_eq!(world.world_seed, 42);
        assert_eq!(world.main().overrides.brick_count(), 0);
        let bytes = world.save(&content.registries()).unwrap();

        let mut later = package();
        let parsed = ParsedWorld::parse(&bytes).unwrap();
        let seed = parsed.world_seed();
        let (loaded, report) = parsed.load(later.load_context(seed)).unwrap();
        assert_eq!(seed, 42);
        assert!(report.missing_content.is_empty() && report.extra_channels.is_empty());
        assert_eq!(
            loaded.main().preferred_default_generator(),
            &id("test_game:empty_v1")
        );
        assert_eq!(loaded.save(&later.registries()).unwrap(), bytes);
    }

    #[test]
    fn a_new_world_of_several_levels_has_them_in_that_order_each_with_the_default_generator_it_was_given()
     {
        let mut content = package();
        content.spec.generators = Arc::new(|_seed, _layout| {
            let mut generators: Registry<Arc<dyn TerrainGenerator>> = Registry::new();
            generators
                .register(id("test_game:empty_v1"), Arc::new(Empty))
                .unwrap();
            generators
                .register(id("test_game:other_v1"), Arc::new(Empty))
                .unwrap();
            generators
        });
        let world = content.new_world_of(
            7,
            &[
                (id("test_game:space"), id("test_game:other_v1")),
                (id("test_game:main"), id("test_game:empty_v1")),
            ],
        );
        let levels: Vec<(String, String)> = world
            .levels()
            .map(|(_, level_id, level)| {
                (
                    level_id.to_string(),
                    level.preferred_default_generator().to_string(),
                )
            })
            .collect();
        assert_eq!(
            levels,
            [
                (
                    "test_game:space".to_owned(),
                    "test_game:other_v1".to_owned()
                ),
                ("test_game:main".to_owned(), "test_game:empty_v1".to_owned()),
            ]
        );
        // The first is where players start: the main level.
        assert_eq!(
            world.level_id(voxel_space::LevelIndex::MAIN),
            Some(&id("test_game:space"))
        );
        assert_eq!(world.world_seed, 7);
        // And it saves and loads back the same, with both levels.
        let bytes = world.save(&content.registries()).unwrap();
        let parsed = ParsedWorld::parse(&bytes).unwrap();
        let (loaded, report) = parsed.load(content.load_context(7)).unwrap();
        assert!(report.missing_content.is_empty());
        assert_eq!(loaded.levels().count(), 2);
        assert_eq!(loaded.save(&content.registries()).unwrap(), bytes);
    }

    #[test]
    fn the_generators_are_made_for_the_seed_of_the_world() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut content = package();
        let remembered = Arc::clone(&seen);
        content.spec.generators = Arc::new(move |seed, layout| {
            remembered
                .lock()
                .unwrap()
                .push((seed, layout.channel_count()));
            let mut generators: Registry<Arc<dyn TerrainGenerator>> = Registry::new();
            generators
                .register(id("test_game:empty_v1"), Arc::new(Empty))
                .unwrap();
            generators
        });
        let world = content.new_world(7);
        let bytes = world.save(&content.registries()).unwrap();
        let parsed = ParsedWorld::parse(&bytes).unwrap();
        let _ = parsed.load(content.load_context(7)).unwrap();
        assert_eq!(*seen.lock().unwrap(), [(7, 2), (7, 2)]);
    }

    // ---- bodies ----

    fn pull() -> f64 {
        package().spec.pull_strength
    }

    #[test]
    fn the_air_a_body_says_it_has_is_the_air_of_its_planet() {
        let mut content = package();
        content
            .bodies
            .iter_mut()
            .for_each(|(_, body)| body.atmosphere_radius = 77.0);
        let mut world = content.new_world(42);
        content.add_bodies(&mut world).unwrap();
        let (_, ship) = world.grids().iter().next().unwrap();
        assert_eq!(ship.terrain.unwrap().atmosphere_radius, 77.0);
    }

    #[test]
    fn the_bodies_of_a_package_are_ships_in_a_new_world_with_a_generator_a_weight_and_a_place() {
        let content = package();
        let mut world = content.new_world(42);
        assert!(
            world.grids().is_empty(),
            "a new world has no bodies until they are made"
        );
        content.add_bodies(&mut world).unwrap();

        assert_eq!(world.grids().len(), 1);
        let (_, ship) = world.grids().iter().next().unwrap();
        assert_eq!(ship.level, voxel_space::LevelIndex::MAIN);
        assert!(ship.held && !ship.frozen);
        assert_eq!(ship.centre_of_mass, [0.0; 3]);
        assert_eq!(ship.linear_velocity, [0.0; 3]);
        assert_eq!(ship.angular_velocity, [0.0; 3]);
        assert_eq!(ship.voxels.brick_count(), 0);
        // 100 voxels along x is 3 bricks and 4 voxels; -40 along z is brick -2 and 24 voxels.
        assert_eq!(
            ship.pose,
            voxel_space::GridPose::new(
                voxel_space::WorldPosition::new(
                    voxel_space::BrickCoordinate::new(3, 0, -2),
                    [4.0, 0.0, 24.0]
                ),
                voxel_space::Orientation::IDENTITY
            )
        );
        // As heavy as it must be to pull 4 metres a second a second at its surface, 50 voxels from its middle.
        let mass = 4.0f64 * 50.0 * 50.0 / pull();
        assert_eq!(ship.mass, mass);
        let terrain = ship.terrain.expect("a body has terrain");
        assert_eq!(terrain.mass, mass);
        // The boulder says nothing of air.
        assert_eq!(terrain.atmosphere_radius, 0.0);
        assert_eq!(
            terrain.extent,
            voxel_space::BrickBox::around(voxel_space::BrickCoordinate::ORIGIN, 3)
        );
        // Its generator is the recipe of the body, made for the seed of this world.
        let generators = world.main().terrain.generators();
        assert_eq!(
            generators.entry(terrain.generator).unwrap().identifier(),
            &id("test_game:boulder")
        );
        let mut parameters = 50.0f64.to_bits().to_le_bytes().to_vec();
        parameters.extend_from_slice(&42u64.to_le_bytes());
        assert_eq!(
            world.generator_recipes(),
            &[GeneratorRecipe {
                instance: id("test_game:boulder"),
                family: id("test_game:nothing_family_v1"),
                parameters,
            }]
        );
        // Another world is another seed.
        let mut other = content.new_world(43);
        content.add_bodies(&mut other).unwrap();
        assert_ne!(other.generator_recipes(), world.generator_recipes());
    }

    #[test]
    fn a_world_with_bodies_saves_and_loads_with_them_and_a_load_does_not_make_them_again() {
        let content = package();
        let mut world = content.new_world(42);
        content.add_bodies(&mut world).unwrap();
        let bytes = world.save_with_ships(&content.registries()).unwrap();
        let mut file = Vec::new();
        let mut ships = world_storage::MemoryShipFiles::new();
        bytes
            .write_with(&mut ships, |written| {
                file = written.to_vec();
                Ok(())
            })
            .unwrap();

        let mut later = package();
        let parsed = ParsedWorld::parse(&file).unwrap();
        let (loaded, report) = parsed.load(later.load_context(42)).unwrap();
        assert!(report.missing_content.is_empty() && report.refused_recipes.is_empty());
        assert_eq!(loaded.generator_recipes(), world.generator_recipes());
        // One ship, in its file (none in memory), and the load did not add the package's bodies to it.
        assert_eq!(loaded.grids().len(), 0);
        assert_eq!(loaded.grids().parked().count(), 1);
    }

    #[test]
    fn the_bodies_of_packs_follow_the_games_own_and_may_weigh_what_they_say() {
        let mut content = package();
        content
            .apply_packs(&[RawPack {
                screens: Vec::new(),
                styles: Vec::new(),
                screen_additions: Vec::new(),
                languages: Vec::new(),
                textures: Vec::new(),
                folder: "my_pack".to_owned(),
                manifest: r#"{ "id": "my_pack" }"#.to_owned(),
                blocks: Vec::new(),
                patches: Vec::new(),
                bodies: vec![RawFile {
                    name: "pebble".to_owned(),
                    text: r#"{ "level": "test_game:main",
                        "terrain": { "family": "test_game:nothing_family_v1", "parameters": { "radius": 2 } },
                        "extent_bricks": 1, "mass": 12 }"#
                        .to_owned(),
                }],
            }])
            .unwrap();
        let mut world = content.new_world(5);
        content.add_bodies(&mut world).unwrap();
        let names: Vec<String> = world
            .generator_recipes()
            .iter()
            .map(|recipe| recipe.instance.to_string())
            .collect();
        assert_eq!(names, ["test_game:boulder", "my_pack:pebble"]);
        let ships: Vec<f64> = world.grids().iter().map(|(_, ship)| ship.mass).collect();
        assert_eq!(ships.len(), 2);
        assert_eq!(ships[1], 12.0);
        // At the origin, because the file said no place.
        let (_, pebble) = world.grids().iter().nth(1).unwrap();
        assert_eq!(
            pebble.pose.position.brick(),
            voxel_space::BrickCoordinate::ORIGIN
        );
    }

    #[test]
    fn a_pack_that_puts_a_body_in_a_level_the_game_does_not_have_is_refused_and_nothing_is_loaded()
    {
        let mut content = package();
        let error = content
            .apply_packs(&[RawPack {
                screens: Vec::new(),
                styles: Vec::new(),
                screen_additions: Vec::new(),
                languages: Vec::new(),
                textures: Vec::new(),
                folder: "my_pack".to_owned(),
                manifest: r#"{ "id": "my_pack" }"#.to_owned(),
                blocks: vec![RawFile {
                    name: "marble".to_owned(),
                    text: r#"{ "color": [1, 1, 1] }"#.to_owned(),
                }],
                patches: Vec::new(),
                bodies: vec![RawFile {
                    name: "pebble".to_owned(),
                    text: r#"{ "level": "test_game:below",
                        "terrain": { "family": "test_game:nothing_family_v1", "parameters": { "radius": 2 } },
                        "extent_bricks": 1, "mass": 12 }"#
                        .to_owned(),
                }],
            }])
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "my_pack/bodies/pebble.json: /level: the game has no level \"test_game:below\"; its levels are \"test_game:main\""
        );
        // (Neither the block nor the body of the pack is in.)
        assert_eq!(block_names(&content), ["test_game:air", "test_game:rock"]);
        let mut world = content.new_world(5);
        content.add_bodies(&mut world).unwrap();
        assert_eq!(world.grids().len(), 1);
    }

    #[test]
    fn bodies_that_cannot_be_made_in_a_world_change_nothing_and_say_why() {
        let content = package();
        // A world that has not the level the body is in.
        let mut elsewhere =
            content.new_world_of(5, &[(id("test_game:elsewhere"), id("test_game:empty_v1"))]);
        let error = content.add_bodies(&mut elsewhere).unwrap_err();
        assert_eq!(
            error,
            "test_game:boulder: the world has no level test_game:main"
        );
        assert!(elsewhere.grids().is_empty() && elsewhere.generator_recipes().is_empty());
        // A world that already has them.
        let mut world = content.new_world(5);
        content.add_bodies(&mut world).unwrap();
        let error = content.add_bodies(&mut world).unwrap_err();
        assert_eq!(
            error,
            "test_game:boulder: the world already has a terrain generator called test_game:boulder"
        );
        assert_eq!(world.grids().len(), 1);
        assert_eq!(world.generator_recipes().len(), 1);
        // A pull that is no pull.
        let mut no_pull = package();
        no_pull.spec.pull_strength = 0.0;
        let mut third =
            no_pull.new_world_of(5, &[(id("test_game:main"), id("test_game:empty_v1"))]);
        assert_eq!(
            no_pull.add_bodies(&mut third).unwrap_err(),
            "the pull of gravity is above nothing, not 0"
        );
        assert!(third.grids().is_empty());
    }

    #[test]
    fn a_body_that_cannot_be_made_stops_the_others_from_being_made_before_it() {
        let mut content = package();
        content
            .apply_packs(&[RawPack {
                screens: Vec::new(),
                styles: Vec::new(),
                screen_additions: Vec::new(),
                languages: Vec::new(),
                textures: Vec::new(),
                folder: "my_pack".to_owned(),
                manifest: r#"{ "id": "my_pack" }"#.to_owned(),
                blocks: Vec::new(),
                patches: Vec::new(),
                bodies: vec![RawFile {
                    name: "pebble".to_owned(),
                    text: r#"{ "level": "test_game:main",
                        "terrain": { "family": "test_game:nothing_family_v1", "parameters": { "radius": 2 } },
                        "extent_bricks": 1, "mass": 12 }"#
                        .to_owned(),
                }],
            }])
            .unwrap();
        // A world in which the second body's name is already taken (by a recipe that is not a body's).
        let mut world = content.new_world(5);
        let taken = GeneratorRecipe {
            instance: id("my_pack:pebble"),
            family: id("test_game:nothing_family_v1"),
            parameters: Vec::new(),
        };
        content
            .add_generator_recipe(&mut world, taken.clone())
            .unwrap();
        let error = content.add_bodies(&mut world).unwrap_err();
        assert_eq!(
            error,
            "my_pack:pebble: the world already has a terrain generator called my_pack:pebble"
        );
        // The first body, which could have been made, was not.
        assert!(world.grids().is_empty());
        assert_eq!(world.generator_recipes(), &[taken]);
    }

    #[test]
    fn a_pack_whose_body_is_too_heavy_to_be_a_ship_is_refused_when_it_is_loaded() {
        let mut content = package();
        let error = content
            .apply_packs(&[RawPack {
                screens: Vec::new(),
                styles: Vec::new(),
                screen_additions: Vec::new(),
                languages: Vec::new(),
                textures: Vec::new(),
                folder: "my_pack".to_owned(),
                manifest: r#"{ "id": "my_pack" }"#.to_owned(),
                blocks: Vec::new(),
                patches: Vec::new(),
                bodies: vec![RawFile {
                    name: "dense".to_owned(),
                    text: r#"{ "level": "test_game:main",
                        "terrain": { "family": "test_game:nothing_family_v1", "parameters": { "radius": 2 } },
                        "extent_bricks": 1, "surface_gravity": 1e40 }"#
                        .to_owned(),
                }],
            }])
            .unwrap_err();
        assert_eq!(error.0.len(), 1);
        assert!(
            error.to_string().contains("my_pack:dense: ")
                && error
                    .to_string()
                    .contains("is not a weight a ship can have"),
            "{error}"
        );
        // Nothing of it is in.
        assert_eq!(content.body_names(), [id("test_game:boulder")]);
    }

    // ---- bodies on rails ----

    /// A pack of bodies, each with the text of its file.
    fn pack_of_bodies(bodies: &[(&str, &str)]) -> RawPack {
        RawPack {
            screens: Vec::new(),
            styles: Vec::new(),
            screen_additions: Vec::new(),
            languages: Vec::new(),
            textures: Vec::new(),
            folder: "my_pack".to_owned(),
            manifest: r#"{ "id": "my_pack" }"#.to_owned(),
            blocks: Vec::new(),
            patches: Vec::new(),
            bodies: bodies
                .iter()
                .map(|(name, text)| RawFile {
                    name: (*name).to_owned(),
                    text: (*text).to_owned(),
                })
                .collect(),
        }
    }

    /// A body of the package's family in the package's level, with this rail (and this other text before it) written in.
    fn body_with(extra: &str, rail: &str) -> String {
        format!(
            r#"{{ "level": "test_game:main", {extra}
                "terrain": {{ "family": "test_game:nothing_family_v1", "parameters": {{ "radius": 50 }} }},
                "extent_bricks": 3, "mass": 1e20, "rail": {rail} }}"#
        )
    }

    fn degrees(angle: f64) -> f64 {
        angle * (std::f64::consts::PI / 180.0)
    }

    #[test]
    fn a_body_with_a_rail_is_made_on_it_and_put_where_the_rail_says_at_the_start_of_the_world() {
        let mut content = package();
        content
            .apply_packs(&[pack_of_bodies(&[
                (
                    "planet",
                    &body_with(
                        "",
                        r#"{ "spin": { "axis": [0, 1, 0], "period": 3600, "angle": 90 },
                            "orbit": { "around": [1000, 0, -50], "normal": [0, 1, 0], "radius": 2e6, "period": 40000, "phase": 90 } }"#,
                    ),
                ),
                (
                    "rock",
                    &body_with(
                        r#""position": [7, 8, 9],"#,
                        r#"{ "spin": { "axis": [1, 0, 0], "period": -60 } }"#,
                    ),
                ),
            ])])
            .unwrap();
        let mut world = content.new_world(5);
        content.add_bodies(&mut world).unwrap();
        // [the boulder, the planet, the rock]
        let ships: Vec<_> = world
            .grids()
            .iter()
            .map(|(id, ship)| (id, ship.clone()))
            .collect();
        assert_eq!(ships.len(), 3);
        let (_, boulder) = &ships[0];
        assert_eq!(boulder.rail, None, "a body with no rail has none");

        let (_, planet) = &ships[1];
        let rail = planet.rail.clone().expect("the planet is on a rail");
        let spin = rail.spin.unwrap();
        assert_eq!(spin.period, 3600.0);
        assert!((spin.angle - degrees(90.0)).abs() < 1e-12, "{}", spin.angle);
        let orbit = rail.orbit.clone().unwrap();
        assert_eq!(
            orbit.around,
            world_storage::rail::Centre::Point([1000.0, 0.0, -50.0])
        );
        assert_eq!((orbit.radius(), orbit.period()), (2.0e6, 40_000.0));
        assert!((orbit.phase() - degrees(90.0)).abs() < 1e-12);
        // At the start it is where the rail puts it, and moving as the rail says, not where the file's nothing put it.
        let state = rail.state(0.0, [1000.0, 0.0, -50.0], [0.0; 3]);
        assert_eq!(
            planet.pose.position,
            voxel_space::WorldPosition::from_voxels(state.position.unwrap())
        );
        assert_eq!(planet.pose.orientation, state.orientation.unwrap());
        assert_eq!(planet.linear_velocity, state.velocity);
        assert_ne!(planet.linear_velocity, [0.0; 3]);

        // A body that only turns stays where the file put it and does not move.
        let (_, rock) = &ships[2];
        assert_eq!(
            rock.pose.position,
            voxel_space::WorldPosition::from_voxels([7.0, 8.0, 9.0])
        );
        assert_eq!(rock.linear_velocity, [0.0; 3]);
        assert!(rock.rail.clone().unwrap().orbit.is_none());
        assert_ne!(rock.angular_velocity, [0.0; 3]);
    }

    #[test]
    fn the_smallest_ratio_of_a_pack_is_the_smallest_ratio_of_a_rail() {
        // (`data_packs` does not know `world_storage`, so the limit is written in both; this is what keeps them one.)
        assert_eq!(
            data_packs::SMALLEST_ORBIT_RATIO,
            world_storage::rail::SMALLEST_RATIO
        );
    }

    #[test]
    fn a_body_on_an_ellipse_is_made_on_it_and_put_where_the_rail_says() {
        let mut content = package();
        content
            .apply_packs(&[pack_of_bodies(&[
                (
                    "comet",
                    &body_with(
                        "",
                        r#"{ "orbit": { "around": [0, 0, 0], "normal": [0, 1, 0], "radius": 1e9, "period": 5e7,
                                        "eccentricity": 0.25, "periapsis": 30, "phase": 10 } }"#,
                    ),
                ),
                (
                    "ratio_only",
                    &body_with(
                        "",
                        r#"{ "orbit": { "around": [0, 0, 0], "radius": 1e9, "period": 5e7, "ratio": 1e-12 } }"#,
                    ),
                ),
            ])])
            .unwrap();
        let mut world = content.new_world(5);
        content.add_bodies(&mut world).unwrap();
        let ships: Vec<_> = world
            .grids()
            .iter()
            .map(|(id, ship)| (id, ship.clone()))
            .collect();
        let (_, comet) = &ships[1];
        let rail = comet.rail.clone().expect("the comet is on a rail");
        let orbit = rail.orbit.clone().unwrap();
        assert_eq!((orbit.radius(), orbit.period()), (1.0e9, 5.0e7));
        assert_eq!(orbit.ratio(), 1.0 - 0.25);
        assert!((orbit.periapsis() - degrees(30.0)).abs() < 1e-12);
        assert!((orbit.phase() - degrees(10.0)).abs() < 1e-12);
        // At the start it is where the ellipse puts it: not on the circle of the same radius.
        let state = rail.state(0.0, [0.0; 3], [0.0; 3]);
        // (The exact offset from the centre, which the world adds whole bricks first: at 10^9 voxels the sum in voxels, `state.position`, is an `f64` 1e-7 voxel apart from the next,
        // and the pose is not rounded to it. It once was, to an `f32` offset of 2e-6 voxel, which hid the difference.)
        let exact = state.offset.unwrap();
        assert_eq!(
            comet.pose.position,
            voxel_space::WorldPosition::new(voxel_space::BrickCoordinate::ORIGIN, [0.0; 3])
                .translated_by_bricks(exact.bricks, exact.rest)
                .unwrap()
        );
        let place = state.position.unwrap();
        let distance = (place[0] * place[0] + place[1] * place[1] + place[2] * place[2]).sqrt();
        assert!(
            distance < 0.99e9,
            "{distance} is not nearer than a circle's 1e9"
        );
        // The ratio alone makes the long thin one.
        let (_, thin) = &ships[2];
        assert_eq!(thin.rail.clone().unwrap().orbit.unwrap().ratio(), 1.0e-12);
    }

    // ---- the period of an orbit and the mass of what it goes round

    /// The period that Kepler's third law gives round a body of this many kilograms at this semi-major axis, with the game's pull strength.
    fn kepler_period(radius: f64, kilograms: f64) -> f64 {
        let mu = pull() * kilograms;
        std::f64::consts::TAU * (radius * radius * radius / mu).sqrt()
    }

    /// A star of this body text and a moon on this orbit (the text of an `orbit` object), made in a world: what the packs said while they were loaded, and the moon's orbit.
    fn moon_round(star: &str, orbit: &str) -> Result<(Vec<String>, Orbit), String> {
        let mut content = package();
        let warnings = content
            .apply_packs(&[pack_of_bodies(&[
                ("a_star", star),
                (
                    "moon",
                    &body_with("", &format!(r#"{{ "orbit": {orbit} }}"#)),
                ),
            ])])
            .map_err(|errors| errors.to_string())?;
        let mut world = content.new_world(5);
        content.add_bodies(&mut world)?;
        // [the boulder, the star, the moon]
        let moon = world.grids().iter().nth(2).unwrap().1.clone();
        Ok((warnings, moon.rail.unwrap().orbit.unwrap()))
    }

    fn a_star() -> String {
        body_with("", r#"{ "spin": { "axis": [0, 1, 0], "period": 1000 } }"#)
    }

    #[test]
    fn an_orbit_without_a_period_has_the_one_the_mass_of_what_it_goes_round_gives() {
        let (warnings, orbit) = moon_round(
            &a_star(),
            r#"{ "around": "my_pack:a_star", "radius": 1e6 }"#,
        )
        .unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        // The star weighs 1e20 kilograms in the fixture, and the ship that is the star weighs exactly that.
        let expected = kepler_period(1.0e6, 1.0e20);
        assert!(
            (orbit.period() - expected).abs() <= 1.0e-12 * expected,
            "{} against {expected}",
            orbit.period()
        );
        assert!(orbit.period() > 0.0);
    }

    #[test]
    fn a_body_that_is_told_its_surface_pull_gives_its_mass_to_the_period_too() {
        let star = a_star().replace("\"mass\": 1e20", "\"surface_gravity\": 4");
        let (warnings, orbit) =
            moon_round(&star, r#"{ "around": "my_pack:a_star", "radius": 5e5 }"#).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        // g r^2 / G with the radius of the ground the family reads (50), as in the test of the weight above.
        let expected = kepler_period(5.0e5, 4.0 * 50.0 * 50.0 / pull());
        assert!((orbit.period() - expected).abs() <= 1.0e-12 * expected);
    }

    #[test]
    fn a_period_that_is_given_and_agrees_with_the_mass_to_a_thousandth_is_used_and_not_remarked_on()
    {
        let computed = kepler_period(1.0e6, 1.0e20);
        for given in [
            computed * 1.0009,
            computed * 0.9991,
            -computed * 1.0005,
            computed,
        ] {
            let orbit =
                format!(r#"{{ "around": "my_pack:a_star", "radius": 1e6, "period": {given:?} }}"#);
            let (warnings, made) = moon_round(&a_star(), &orbit).unwrap();
            assert!(warnings.is_empty(), "{given}: {warnings:?}");
            assert_eq!(made.period(), given);
        }
    }

    #[test]
    fn a_period_that_is_given_and_is_more_than_a_thousandth_from_the_mass_is_used_with_a_warning() {
        let computed = kepler_period(1.0e6, 1.0e20);
        for given in [
            computed * 1.0011,
            computed * 0.9989,
            -computed * 1.12,
            50_000.0,
        ] {
            let orbit =
                format!(r#"{{ "around": "my_pack:a_star", "radius": 1e6, "period": {given:?} }}"#);
            let (warnings, made) = moon_round(&a_star(), &orbit).unwrap();
            // The period of the file is the one used, and the pack is told that it is not the one the mass gives.
            assert_eq!(made.period(), given, "{given}");
            assert_eq!(warnings.len(), 1, "{given}: {warnings:?}");
            let warning = &warnings[0];
            assert!(
                warning.starts_with("my_pack:moon: its period of ")
                    && warning.contains("my_pack:a_star")
                    && warning.contains("the period of the file is used")
                    && warning.contains(&format!("{:?}", computed)),
                "{warning}"
            );
        }
    }

    #[test]
    fn an_orbit_round_a_point_has_no_mass_to_give_a_period_and_one_with_a_period_is_not_checked() {
        let error = moon_round(&a_star(), r#"{ "around": [0, 0, 0], "radius": 1e6 }"#).unwrap_err();
        assert!(
            error.contains("my_pack:moon: an orbit round a point needs a period"),
            "{error}"
        );
        let (warnings, orbit) = moon_round(
            &a_star(),
            r#"{ "around": [0, 0, 0], "radius": 1e6, "period": 12345 }"#,
        )
        .unwrap();
        assert!(warnings.is_empty());
        assert_eq!(orbit.period(), 12_345.0);
    }

    #[test]
    fn a_body_that_goes_round_another_body_goes_round_the_ship_that_was_made_for_it() {
        let mut content = package();
        content
            .apply_packs(&[pack_of_bodies(&[
                (
                    "planet",
                    &body_with(
                        "",
                        r#"{ "orbit": { "around": [0, 0, 0], "radius": 1e6, "period": 40000 } }"#,
                    ),
                ),
                (
                    "zmoon",
                    &body_with(
                        "",
                        r#"{ "orbit": { "around": "my_pack:planet", "radius": 2e4, "period": 500 } }"#,
                    ),
                ),
            ])])
            .unwrap();
        let mut world = content.new_world(5);
        content.add_bodies(&mut world).unwrap();
        let ships: Vec<_> = world
            .grids()
            .iter()
            .map(|(id, ship)| (id, ship.clone()))
            .collect();
        let (planet_id, planet) = &ships[1];
        let (_, moon) = &ships[2];
        assert_eq!(
            moon.rail.clone().unwrap().orbit.unwrap().around,
            world_storage::rail::Centre::Grid(*planet_id)
        );
        // Twenty thousand voxels from the planet at the start, and with its speed and its own.
        let apart: Vec<f64> = (0..3)
            .map(|axis| {
                moon.pose.position.in_voxels()[axis] - planet.pose.position.in_voxels()[axis]
            })
            .collect();
        let distance = (apart[0] * apart[0] + apart[1] * apart[1] + apart[2] * apart[2]).sqrt();
        assert!((distance - 2.0e4).abs() < 1e-2, "{distance}");
        let own = std::f64::consts::TAU * 2.0e4 / 500.0;
        let relative: Vec<f64> = (0..3)
            .map(|axis| moon.linear_velocity[axis] - planet.linear_velocity[axis])
            .collect();
        let speed =
            (relative[0] * relative[0] + relative[1] * relative[1] + relative[2] * relative[2])
                .sqrt();
        assert!((speed - own).abs() < 1e-3, "{speed} against {own}");
    }

    #[test]
    fn a_body_cannot_go_round_a_body_that_is_not_there_or_not_there_yet_or_itself() {
        let orbit_around = |name: &str| {
            body_with(
                "",
                &format!(r#"{{ "orbit": {{ "around": "{name}", "radius": 100, "period": 60 }} }}"#),
            )
        };
        for (about, files, message) in [
            (
                "nothing",
                vec![("moon", orbit_around("my_pack:nothing"))],
                "my_pack:moon: it goes round my_pack:nothing, which is no body made before it",
            ),
            (
                "itself",
                vec![("moon", orbit_around("my_pack:moon"))],
                "my_pack:moon: it goes round my_pack:moon, which is no body made before it",
            ),
        ] {
            let mut content = package();
            let files: Vec<(&str, &str)> = files
                .iter()
                .map(|(name, text)| (*name, text.as_str()))
                .collect();
            let error = content.apply_packs(&[pack_of_bodies(&files)]).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("the packs together: {message}"),
                "{about}"
            );
            // Nothing of the pack is in.
            assert_eq!(content.body_names(), [id("test_game:boulder")]);
        }
    }

    #[test]
    fn a_rail_whose_numbers_make_no_motion_is_refused_when_the_pack_is_loaded() {
        // A radius so great that the place is no place the world can hold.
        let mut content = package();
        let error = content
            .apply_packs(&[pack_of_bodies(&[(
                "far",
                &body_with(
                    "",
                    r#"{ "orbit": { "around": [0, 0, 0], "radius": 1e300, "period": 60 } }"#,
                ),
            )])])
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "my_pack/bodies/far.json: /rail/orbit/radius: 1e+300 is more than 1000000000000000 voxels"
        );
        assert_eq!(content.body_names(), [id("test_game:boulder")]);
    }

    #[test]
    fn a_pack_cannot_make_a_body_that_has_the_name_of_one_the_game_has() {
        let mut content = package();
        // (A pack of the game's own namespace, which nothing forbids.)
        let error = content
            .apply_packs(&[RawPack {
                screens: Vec::new(),
                styles: Vec::new(),
                screen_additions: Vec::new(),
                languages: Vec::new(),
                textures: Vec::new(),
                folder: "test_game".to_owned(),
                manifest: r#"{ "id": "test_game" }"#.to_owned(),
                blocks: Vec::new(),
                patches: Vec::new(),
                bodies: vec![RawFile {
                    name: "boulder".to_owned(),
                    text: BOULDER.to_owned(),
                }],
            }])
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "the packs together: test_game:boulder: the world already has a terrain generator called test_game:boulder"
        );
        assert_eq!(content.body_names(), [id("test_game:boulder")]);
    }

    #[test]
    fn a_package_with_no_bodies_takes_packs_as_it_did_and_says_what_its_bodies_may_name() {
        let mut spec = package().spec;
        spec.builtin_bodies.clear();
        spec.body_support = BodySupport::default();
        let mut bare = ContentPackage::new(Registry::new(), spec);
        assert!(bare.body_names().is_empty());
        assert!(bare.body_support().families.is_empty() && bare.body_support().levels.is_empty());
        bare.apply_packs(&[pack("my_pack", "", &[], &[])]).unwrap();
        // And a package that has some says what a body of a pack may name.
        let support = package().body_support();
        assert_eq!(support.levels, [id("test_game:main")]);
        assert_eq!(
            support
                .families
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>(),
            [id("test_game:nothing_family_v1")]
        );
    }

    #[test]
    #[should_panic(expected = "the game's own body test_game:bad is wrong")]
    fn a_game_whose_own_body_is_wrong_is_a_loud_mistake() {
        let mut content = package();
        content.spec.builtin_bodies = vec![(id("test_game:bad"), "{}")];
        let _ = ContentPackage::new(Registry::new(), content.spec);
    }

    // ---- data packs ----

    use data_packs::RawFile;

    fn pack(
        folder: &str,
        depends_on: &str,
        blocks: &[(&str, &str)],
        patches: &[(&str, &str)],
    ) -> RawPack {
        let files = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(name, text)| RawFile {
                    name: (*name).to_owned(),
                    text: (*text).to_owned(),
                })
                .collect()
        };
        RawPack {
            screens: Vec::new(),
            styles: Vec::new(),
            screen_additions: Vec::new(),
            languages: Vec::new(),
            textures: Vec::new(),
            folder: folder.to_owned(),
            manifest: format!(r#"{{ "id": "{folder}", "depends_on": [{depends_on}] }}"#),
            blocks: files(blocks),
            patches: files(patches),
            bodies: Vec::new(),
        }
    }

    fn block_names(content: &ContentPackage) -> Vec<String> {
        content
            .package_data()
            .blocks
            .iter()
            .map(|(identifier, _)| identifier.to_string())
            .collect()
    }

    #[test]
    fn packs_add_blocks_after_the_games_own_and_leave_their_numbers_alone() {
        let mut content = package();
        let before = content.package_data();
        let warnings = content
            .apply_packs(&[pack(
                "my_pack",
                "",
                &[("marble", r#"{ "color": [0.9, 0.9, 1.0] }"#)],
                &[],
            )])
            .unwrap();
        assert!(warnings.is_empty());
        assert_eq!(
            block_names(&content),
            ["test_game:air", "test_game:rock", "my_pack:marble"]
        );
        let after = content.package_data();
        assert_eq!(after.blocks[..2], before.blocks[..]);
        assert_eq!(
            after.blocks[2].1,
            Some(BlockDefinition::cube([0.9, 0.9, 1.0]))
        );
        // The table has the new block too (it is what a server's plugins and its clients see).
        assert_eq!(content.block_table().block_count(), 3);
    }

    #[test]
    fn a_pack_can_patch_the_games_blocks_and_what_it_skipped_on_purpose_is_returned() {
        let mut content = package();
        let patch = r#"{ "target": "test_game:rock", "operations": [
            { "op": "set", "path": "color", "value": [1, 0, 0] } ] }"#;
        let skipped = r#"{ "target": "test_game:ghost", "optional": true, "operations": [
            { "op": "set", "path": "color", "value": [1, 0, 0] } ] }"#;
        let warnings = content
            .apply_packs(&[pack(
                "my_pack",
                r#""test_game""#,
                &[],
                &[("a_red", patch), ("b_skipped", skipped)],
            )])
            .unwrap();
        assert_eq!(
            warnings,
            [
                "my_pack/patches/b_skipped.json: skipped: there is no block test_game:ghost (is its pack or plugin loaded?)"
            ]
        );
        assert_eq!(
            content.package_data().blocks[1].1,
            Some(BlockDefinition::cube([1.0, 0.0, 0.0]))
        );
    }

    #[test]
    fn packs_that_cannot_be_loaded_change_nothing() {
        let mut content = package();
        let before = content.package_data();
        let errors = content
            .apply_packs(&[pack(
                "my_pack",
                "",
                &[("bad", r#"{ "colour": [0,0,0] }"#)],
                &[],
            )])
            .unwrap_err();
        assert!(
            errors.to_string().contains("my_pack/blocks/bad.json"),
            "{errors}"
        );
        assert_eq!(content.package_data(), before);
    }

    #[test]
    fn packs_whose_blocks_need_more_colours_than_can_be_drawn_are_refused_and_change_nothing() {
        let mut content = package();
        let before = content.package_data();
        // Two blocks of the game, one of the pack, and as many colours for the states of one as can be drawn, which come after the room for blocks.
        let most = renderer::MAXIMUM_GAME_MATERIALS;
        let colors = vec!["[0, 0, 0]"; most].join(", ");
        let heavy = format!(r#"{{ "color": [0,0,0], "state_colors": [{colors}] }}"#);
        let errors = content
            .apply_packs(&[pack("my_pack", "", &[("heavy", &heavy)], &[])])
            .unwrap_err();
        assert_eq!(
            errors.to_string(),
            format!(
                "the packs together: the blocks need {} colours and at most {most} can be drawn",
                block_models::BLOCK_COLOR_ROOM + most
            )
        );
        assert_eq!(content.package_data(), before);
    }

    #[test]
    fn a_block_of_a_missing_plugin_keeps_its_place_when_packs_are_added() {
        let mut content = package();
        content.blocks.register_missing(id("gone_plugin:thing"));
        content
            .apply_packs(&[pack(
                "my_pack",
                "",
                &[("marble", r#"{ "color": [0,0,0] }"#)],
                &[],
            )])
            .unwrap();
        assert_eq!(
            block_names(&content),
            [
                "test_game:air",
                "test_game:rock",
                "gone_plugin:thing",
                "my_pack:marble"
            ]
        );
        assert_eq!(content.package_data().blocks[2].1, None);
    }

    // ---- whether the packs that are replicated are all the packs ----

    /// A pack as a server would serve it: the archive of these files.
    fn served(pack_id: &str) -> ServedPack {
        let archive = pack_archive::Archive::from_files([(
            "pack.json".to_owned(),
            format!("{{\"id\":\"{pack_id}\"}}").into_bytes(),
        )])
        .unwrap();
        ServedPack::new(pack_id, &archive, |_| true).unwrap()
    }

    #[test]
    fn the_replicated_packs_are_the_whole_of_what_the_content_runs_when_every_pack_applied_is_among_them()
     {
        let mut content = package();
        // no pack applied: the game's own alone, which is a whole
        assert!(content.packs_whole());
        assert!(content.replicated_packs().is_empty());
        // a pack applied that nobody said is replicated (given in memory, say): not whole
        content
            .apply_packs(&[marble_and_more(r#"{ "color": [0.9, 0.9, 1.0] }"#, &[])])
            .unwrap();
        assert!(!content.packs_whole());
        // once it is among the replicated, whole
        content.set_replicated_packs(vec![served("my_pack")]);
        assert!(content.packs_whole());
        // replicated packs that were not applied make no difference
        content.set_replicated_packs(vec![served("my_pack"), served("other")]);
        assert!(content.packs_whole());
        content.set_replicated_packs(vec![served("other")]);
        assert!(!content.packs_whole(), "the pack applied is not among them");
        // a reload changes what was applied
        content.set_replicated_packs(Vec::new());
        content.reload_packs(&[]).unwrap();
        assert!(content.packs_whole(), "no pack applied any more");
    }

    // ---- reloading the packs while a server runs ----

    fn marble_and_more(marble: &str, more: &[(&str, &str)]) -> RawPack {
        let mut blocks = vec![("marble", marble)];
        blocks.extend_from_slice(more);
        pack("my_pack", "", &blocks, &[])
    }

    const RED_ROCK: &str = r#"{ "target": "test_game:rock", "operations": [
        { "op": "set", "path": "color", "value": [1, 0, 0] } ] }"#;

    #[test]
    fn a_reload_keeps_every_number_replaces_what_changed_and_appends_what_is_new() {
        let mut content = package();
        content
            .apply_packs(&[marble_and_more(r#"{ "color": [0.9, 0.9, 1.0] }"#, &[])])
            .unwrap();
        let before = content.package_data();

        content
            .reload_packs(&[marble_and_more(
                r#"{ "color": [0.1, 0.2, 0.3] }"#,
                &[("opal", r#"{ "color": [1.0, 1.0, 1.0] }"#)],
            )])
            .unwrap();
        assert_eq!(
            block_names(&content),
            [
                "test_game:air",
                "test_game:rock",
                "my_pack:marble",
                "my_pack:opal"
            ]
        );
        let after = content.package_data();
        assert_eq!(after.blocks[..2], before.blocks[..2]);
        assert_eq!(
            after.blocks[2].1,
            Some(BlockDefinition::cube([0.1, 0.2, 0.3]))
        );
        assert_eq!(
            after.blocks[3].1,
            Some(BlockDefinition::cube([1.0, 1.0, 1.0]))
        );
        assert_eq!(content.block_table().block_count(), 4);
        // The registry the world is saved with is the one that grew.
        assert_eq!(content.blocks.len(), 4);
    }

    #[test]
    fn a_patch_that_is_gone_from_the_packs_is_undone_and_one_that_stays_is_made_once() {
        let rock = || BlockDefinition::cube([0.5; 3]);
        let red = || BlockDefinition::cube([1.0, 0.0, 0.0]);
        let patching = || pack("my_pack", r#""test_game""#, &[], &[("a_red", RED_ROCK)]);
        let mut content = package();
        content.apply_packs(&[patching()]).unwrap();
        assert_eq!(content.package_data().blocks[1].1, Some(red()));

        // The same packs again: the game's rock is patched, not a rock that was patched.
        let patched = content.package_data();
        content.reload_packs(&[patching()]).unwrap();
        assert_eq!(content.package_data(), patched);

        // Without the pack the game's own rock is back.
        content.reload_packs(&[]).unwrap();
        assert_eq!(content.package_data().blocks[1].1, Some(rock()));
        assert_eq!(content.package_data().blocks.len(), 2);

        // And with it again.
        content.reload_packs(&[patching()]).unwrap();
        assert_eq!(content.package_data(), patched);
    }

    #[test]
    fn a_block_the_packs_no_longer_have_keeps_its_number_as_missing_content_and_a_new_one_follows_it()
     {
        let mut content = package();
        content
            .apply_packs(&[marble_and_more(r#"{ "color": [0, 0, 0] }"#, &[])])
            .unwrap();
        content.blocks.register_missing(id("gone_plugin:thing"));

        content.reload_packs(&[]).unwrap();
        assert_eq!(
            block_names(&content),
            [
                "test_game:air",
                "test_game:rock",
                "my_pack:marble",
                "gone_plugin:thing"
            ]
        );
        assert_eq!(
            content.package_data().blocks[2].1,
            None,
            "the block of a pack that is gone is missing content, as a block of a plugin that is not there is"
        );

        // When the pack comes back, the block is itself again where it was, and a new block of it goes after.
        content
            .reload_packs(&[marble_and_more(
                r#"{ "color": [0, 0, 0] }"#,
                &[("opal", r#"{ "color": [1, 1, 1] }"#)],
            )])
            .unwrap();
        assert_eq!(
            block_names(&content),
            [
                "test_game:air",
                "test_game:rock",
                "my_pack:marble",
                "gone_plugin:thing",
                "my_pack:opal"
            ]
        );
        assert!(content.package_data().blocks[2].1.is_some());
        assert_eq!(content.package_data().blocks[3].1, None);
    }

    #[test]
    fn blocks_defined_while_the_world_runs_are_added_at_the_end_or_fill_a_missing_entry_and_nothing_else_changes()
     {
        let mut content = package();
        let red = BlockDefinition::cube([1.0, 0.0, 0.0]);
        let blue = BlockDefinition::cube([0.0, 0.0, 1.0]);
        // A name a loaded world had and nothing defines.
        content.load_context(7).registries[0]
            .1
            .register_missing_raw(id("test_game:gone"));
        let before = content.package_data();
        let gone = before.raw_of(&id("test_game:gone")).unwrap() as usize;
        assert_eq!(before.blocks[gone].1, None);
        // Nothing asked for, or a block that has a definition: nothing happens.
        assert_eq!(content.define_blocks(&[]), 0);
        assert_eq!(
            content.define_blocks(&[(id("test_game:rock"), red.clone())]),
            0
        );
        assert_eq!(content.package_data(), before);
        // Two new ones (one asked for twice) and the missing one: each once, the new at the end in the order asked, the missing where it was.
        assert_eq!(
            content.define_blocks(&[
                (id("test_game:z"), red.clone()),
                (id("test_game:gone"), blue.clone()),
                (id("test_game:a"), blue.clone()),
                (id("test_game:z"), blue.clone()),
            ]),
            3
        );
        let after = content.package_data();
        let mut expected = before.blocks.clone();
        expected[gone].1 = Some(blue.clone());
        expected.push((id("test_game:z"), Some(red.clone())));
        expected.push((id("test_game:a"), Some(blue.clone())));
        assert_eq!(after.blocks, expected);
        assert_eq!(content.define_blocks(&[(id("test_game:a"), red)]), 0);
        assert_eq!(content.package_data(), after);
    }

    #[test]
    fn a_package_reloaded_is_the_package_of_a_fresh_start_with_the_same_packs_to_the_byte() {
        let first = marble_and_more(r#"{ "color": [0.9, 0.9, 1.0] }"#, &[]);
        let second = || {
            pack(
                "my_pack",
                r#""test_game""#,
                &[
                    ("marble", r#"{ "color": [0.1, 0.2, 0.3] }"#),
                    ("opal", r#"{ "color": [1.0, 1.0, 1.0] }"#),
                ],
                &[("a_red", RED_ROCK)],
            )
        };
        let mut reloaded = package();
        reloaded.apply_packs(&[first]).unwrap();
        let first_warnings = reloaded.reload_packs(&[second()]).unwrap();
        let mut fresh = package();
        let fresh_warnings = fresh.apply_packs(&[second()]).unwrap();
        assert_eq!(first_warnings, fresh_warnings);
        assert_eq!(
            reloaded.package_data().encode(),
            fresh.package_data().encode()
        );
        assert_eq!(block_names(&reloaded), block_names(&fresh));
        assert_eq!(reloaded.body_names(), fresh.body_names());
    }

    #[test]
    fn a_reload_that_cannot_be_made_changes_nothing() {
        let mut content = package();
        content
            .apply_packs(&[marble_and_more(r#"{ "color": [0.9, 0.9, 1.0] }"#, &[])])
            .unwrap();
        let before = content.package_data();
        let errors = content
            .reload_packs(&[marble_and_more(r#"{ "colour": [0, 0, 0] }"#, &[])])
            .unwrap_err();
        assert!(
            errors.to_string().contains("my_pack/blocks/marble.json"),
            "{errors}"
        );
        assert_eq!(content.package_data(), before);
        assert_eq!(content.blocks.len(), 3);
        // (And the game's own blocks are still what a later reload patches.)
        content.reload_packs(&[]).unwrap();
        assert_eq!(
            content.package_data().blocks[1].1,
            Some(BlockDefinition::cube([0.5; 3]))
        );
    }
}
