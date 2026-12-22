use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::sync::Arc;

use binary_codec::DecodeError;
use content_registry::{IdentifierRegistry, Registry};
use entities::{Entity, EntityStore};
use namespaced_id::NamespacedId;
use protocol::EntityId;
use terrain::{
    GenerationOutcome, GeneratorFamily, GeneratorId, TerrainGenerator, WorldTerrain,
    WorldTerrainError,
};
use voxel_grid::{Brick, ChannelDefinition, ChannelValueKind, Grid, GridLayout, GridLayoutError};
use voxel_space::{BrickCoordinate, EntityPose, GridId, LevelIndex, WorldPosition};

use crate::calendar::SkyCalendar;
use crate::container::{ContainerError, Section, read_container, write_container};
use crate::engine_sections::{
    self as sections, ChannelRecord, GeneratorRecipe, GeneratorsRecord, GridRecord, GridsRecord,
    Header, LevelRecord, LevelToWrite, RegistryTable,
};
use crate::moving_grids::{GridStore, MovingGrid, ParkedGrid};
use crate::planet_materials::PlacedMaterials;
use crate::private_world::{Fingerprint, PrivateFile, Secrets, private_file_beside};
use crate::rail::{ParentState, RailMemo, RailTimes, origin_for_centre_of_mass, place_on_a_rail};
use crate::ship_file::{ShipFileError, ShipFormat};
use crate::ship_files::{ShipFileName, ShipFiles};
use crate::translation::{SourceTranslator, TranslationError};

/// One level of a world: the terrain recipe and the player-made changes to it.
///
/// Terrain is *regenerated* from `terrain` wherever `overrides` has no brick; a brick in `overrides`
/// replaces the generated one entirely.
#[derive(Debug)]
pub struct LevelData {
    pub terrain: WorldTerrain,
    pub overrides: Grid,
    /// The default generator the level asked for, which may be unavailable right now.
    preferred_default_generator: NamespacedId,
}

/// The three times of a world, in whole ticks (`docs/specs/time-warp-spec.md`, section 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldTimes {
    /// Ticks the world has run: never set, never faster. What bans, timers and expiry are counted in.
    pub play: u64,
    /// Time that only goes forward, faster than play time in a time warp: what grows and burns, and what ships go round their orbits by.
    pub elapsed: u64,
    /// Where the planets, moons and sun are: set to any date, forward or back.
    pub sky_date: i64,
}

/// A sky date as it is said: a day and time of the calendar where the sky has one, and else [`describe_sky_date`].
pub fn describe_date(date: i64, ticks_per_second: u32, calendar: Option<SkyCalendar>) -> String {
    calendar.map_or_else(
        || describe_sky_date(date, ticks_per_second),
        |calendar| calendar.describe(date, ticks_per_second),
    )
}

/// A sky date as an amount of time from the day the world began, in the unit that reads best ("3.0 years after the day the world began"), for a sky that has no calendar.
pub fn describe_sky_date(date: i64, ticks_per_second: u32) -> String {
    if date == 0 {
        return "the day the world began".to_owned();
    }
    let seconds = date as f64 / f64::from(ticks_per_second.max(1));
    let (number, unit) = [
        (31_557_600.0, "years"),
        (86_400.0, "days"),
        (3_600.0, "hours"),
        (60.0, "minutes"),
    ]
    .into_iter()
    .find(|(size, _)| seconds.abs() >= 2.0 * size)
    .map_or((seconds, "seconds"), |(size, unit)| (seconds / size, unit));
    let way = if number < 0.0 { "before" } else { "after" };
    format!("{:.1} {unit} {way} the day the world began", number.abs())
}

impl WorldTimes {
    /// All three at `ticks`, as a world is that has never had its date set.
    pub fn starting_at(ticks: u64) -> Self {
        Self {
            play: ticks,
            elapsed: ticks,
            sky_date: clamped(i128::from(ticks)),
        }
    }
}

/// The nearest `i64` to a number.
fn clamped(value: i128) -> i64 {
    value.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// Everything about a world that is saved: its levels, and the sections of plugins that are not
/// loaded.
///
/// Every level has its own terrain assignments and edited bricks. All levels share the world's
/// content (the channels, the registries) and its terrain generator versions, which levels differ
/// in by which of them they use.
#[derive(Debug)]
pub struct WorldData {
    pub world_seed: u64,
    /// Never empty. The first is the main level.
    levels: Vec<(NamespacedId, LevelData)>,
    /// Registry tables of kinds nobody supplied a registry for; kept so their ids stay meaningful.
    unknown_registry_tables: BTreeMap<NamespacedId, Vec<NamespacedId>>,
    opaque_sections: Vec<Section>,
    entities: EntityStore,
    /// The ships: in memory, or in files of their own that the world file lists.
    grids: GridStore,
    /// Play time: whole ticks the world has run (see `engine:clock` and [`WorldTimes::play`]).
    clock: u64,
    /// See [`WorldTimes::elapsed`] (see `engine:universe_time`).
    elapsed_time: u64,
    /// See [`WorldTimes::sky_date`] (see `engine:universe_time`).
    sky_date: i64,
    /// The calendar the world's file said its sky has (see [`WorldData::sky_calendar`] and `engine:sky_calendar`).
    remembered_calendar: Option<SkyCalendar>,
    /// See [`WorldData::sky_set_back_at`] (see `engine:universe_time`).
    sky_set_back_at: u64,
    /// The terrain generators that are data, in the order they were added (see `engine:generator_recipes`). Each is in the table of generators of every level.
    recipes: Vec<GeneratorRecipe>,
    /// What the world has of the secrets of its materials (see `private_world`).
    pub(crate) secrets: Secrets,
    /// The materials its planets place while it runs (see `planet_materials`). Not saved.
    pub(crate) placed: PlacedMaterials,
    /// What makes far files of the ships a save writes the files of: a server puts what its plugins have here, so that a save of the world makes the files of the nodes too
    /// whether the server is running or has ended. Not saved.
    far_file_maker: HeldFarFileMaker,
}

/// Where the voxels of a brick come from.
#[derive(Debug, PartialEq, Eq)]
pub enum BrickSource {
    /// Changed since generation; stored in the world file.
    Edited(Arc<Brick>),
    Generated(Brick),
    /// No generator version has been assigned to this region yet.
    Unassigned,
    /// Generated by a plugin that is not loaded, so the terrain cannot be reproduced.
    MissingGenerator(NamespacedId),
}

/// Why a recipe cannot be added to a world.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RecipeError {
    #[error("no family {0} is loaded")]
    UnknownFamily(NamespacedId),
    #[error("the family refuses the parameters of {instance}: {message}")]
    Refused {
        instance: NamespacedId,
        message: String,
    },
    #[error("the world already has a terrain generator called {0}")]
    NameTaken(NamespacedId),
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("channel {channel} holds ids from the registry {registry}, which has no table to save")]
    MissingRegistry {
        channel: NamespacedId,
        registry: NamespacedId,
    },
    #[error(
        "{0} ships are in memory, and a world file does not hold their voxels: save the world with the files of its ships"
    )]
    ShipsInMemory(usize),
    #[error(
        "the world has materials, whose secrets go in a private file: save the world with the files of its ships"
    )]
    PrivateFileNeeded,
    #[error("{grid} cannot be made into a file: {source}")]
    Ship { grid: GridId, source: ShipFileError },
}

/// Why a parked ship could not be brought back into memory.
#[derive(Debug, thiserror::Error)]
pub enum ShipLoadError {
    #[error("{0} is not a ship that is in a file")]
    NotParked(GridId),
    #[error("the file {file} of {grid} cannot be read: {source}")]
    Unreadable {
        grid: GridId,
        file: ShipFileName,
        source: io::Error,
    },
    #[error(
        "the file {file} of {grid} is not the file the world saved: its checksum is {found:#010x}, not {expected:#010x}"
    )]
    WrongFile {
        grid: GridId,
        file: ShipFileName,
        expected: u32,
        found: u32,
    },
    #[error("the file {file} of {grid} is damaged: {source}")]
    Damaged {
        grid: GridId,
        file: ShipFileName,
        source: ShipFileError,
    },
}

/// Why a ship could not be put into a file.
#[derive(Debug, thiserror::Error)]
pub enum ShipParkError {
    #[error("{0} is not a ship that is in memory")]
    NotLoaded(GridId),
    #[error("{grid} cannot be made into a file: {source}")]
    Encoding { grid: GridId, source: ShipFileError },
    #[error("the file of {grid} cannot be written: {source}")]
    Writing { grid: GridId, source: io::Error },
}

/// A world ready to be written to disk: the world file, and the files of the ships that were in memory. The files of ships that were already in
/// files are on disk and are only named.
///
/// The set is written in an order that leaves a world that can be read whatever happens: the files of the ships first, then the world file,
/// then the removal of the ship files the world file does not name. A save that stops before the world file is written leaves the
/// previous world file with every file it names; one that stops after it leaves the new one with every file it names.
#[derive(Debug)]
pub struct WorldSave {
    /// The world file.
    pub world: Vec<u8>,
    /// The files of the ships that were in memory, to write before the world file.
    pub new_ship_files: Vec<(ShipFileName, Vec<u8>)>,
    /// Every ship file the world file names: those, and those of the ships that were parked.
    pub named_ship_files: BTreeSet<ShipFileName>,
    /// For a world that holds secrets, its private file, to write before anything else.
    pub private_file: Option<PrivateFile>,
    /// The far nodes made from the new ship files (see [`crate::far_nodes`]), to write beside them: a program that keeps nodes of ships puts them here (they are of
    /// the state of the file and no other, which is why they are made when the save is: see [`WorldSave::new_ships`]). Empty when the world is saved. A far file that cannot be
    /// written costs the ship its far view and nothing else.
    pub new_far_files: Vec<(crate::far_nodes::FarFileName, Vec<u8>)>,
    /// The ships among those of the new files that are planets (have terrain): their nodes are their generators', and a planet is never left in a file.
    new_planets: BTreeSet<GridId>,
}

/// What makes the far files of the ships a save writes the files of (see [`WorldData::set_far_file_maker`]): given the ships and the format of ship files, the files, named
/// for the ship files they are made from.
pub type FarFileMaker = Arc<
    dyn Fn(&[SavedShip], &ShipFormat) -> Vec<(crate::far_nodes::FarFileName, Vec<u8>)>
        + Send
        + Sync,
>;

/// The maker a world holds, if it has one (for the world to be `Debug`).
#[derive(Clone, Default)]
struct HeldFarFileMaker(Option<FarFileMaker>);

impl std::fmt::Debug for HeldFarFileMaker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(if self.0.is_some() {
            "a far file maker"
        } else {
            "no far file maker"
        })
    }
}

/// A ship that a save made the file of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedShip {
    pub grid: GridId,
    pub file: ShipFileName,
    /// The checksum of the bytes of the file, which a far file made of the ship says it was made from.
    pub checksum: u32,
    /// The ship is a planet.
    pub has_terrain: bool,
}

impl WorldSave {
    /// The ships whose files this save makes, each with the name of the file and the checksum of its bytes (what a far file of the ship says it was made from).
    pub fn new_ships(&self) -> Vec<SavedShip> {
        self.new_ship_files
            .iter()
            .map(|(name, bytes)| SavedShip {
                grid: name.grid,
                file: *name,
                checksum: crc32fast::hash(bytes),
                has_terrain: self.new_planets.contains(&name.grid),
            })
            .collect()
    }

    /// Writes the set: the ship files into `files`, then the world file by `write_world`, then removes from `files` what the world file
    /// does not name (the files of earlier saves, and what saves that did not finish left). An error before the world file is in place
    /// leaves the previous set as it was, apart from files nobody names; the removals cannot fail the save, since the new set is
    /// complete when they are made, and are made again by the next one.
    ///
    /// For a world with no private file: a save that has one is refused, since this would leave it out ([`WorldSave::write`]).
    pub fn write_with(
        &self,
        files: &mut dyn ShipFiles,
        write_world: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.private_file.is_some() {
            return Err(io::Error::other(
                "the save has a private file, which this way of writing would leave out",
            ));
        }
        self.write_set(files, write_world)
    }

    fn write_set(
        &self,
        files: &mut dyn ShipFiles,
        write_world: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        for (name, bytes) in &self.new_ship_files {
            files.write(name, bytes)?;
        }
        // (The far nodes go beside the ship files they were made from. One that is not written is a ship with no far view, which the next save may mend.)
        for (name, bytes) in &self.new_far_files {
            let _ = files.far_files_mut().write(name, bytes);
        }
        write_world(&self.world)?;
        if let Ok(names) = files.names() {
            for name in names {
                if !self.named_ship_files.contains(&name) {
                    let _ = files.remove(&name);
                }
            }
        }
        // (The far nodes of a ship file that is gone are of a state nobody can come to again. A file that cannot be removed stays for the next save.)
        let _ = crate::far_nodes::remove_far_files_without_ship_file(
            files.far_files_mut(),
            &self.named_ship_files,
        );
        Ok(())
    }

    /// Writes the set with the world file at `path` (replaced all or nothing) and the ship files in `files`.
    ///
    /// A private file goes beside the world file first, so that nothing on the disk names a material that is not recorded.
    pub fn write(&self, path: &std::path::Path, files: &mut dyn ShipFiles) -> io::Result<()> {
        if let Some(private) = &self.private_file {
            private.write(&private_file_beside(path))?;
        }
        self.write_set(files, |bytes| crate::file::write_atomically(path, bytes))
    }
}

/// Why a level cannot be added to a world.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LevelError {
    #[error("the world already has a level {0}")]
    Duplicate(NamespacedId),
    #[error("level {0} uses different terrain generator versions than the world's other levels")]
    DifferentGenerators(NamespacedId),
    #[error("level {0} has different channels than the world's other levels")]
    DifferentChannels(NamespacedId),
}

fn generator_table(terrain: &WorldTerrain) -> Vec<NamespacedId> {
    table_of(terrain.generators())
}

/// The number of the terrain generator `identifier` in the table while a world is loaded: the one the table has (the game's own, or made from the recipe an
/// earlier name of the file's table led to), else one made by the world's recipe for the name, else a placeholder. A recipe whose family is not here, or
/// refuses its parameters, is a placeholder too (and the report says which); the recipe is kept in the world either way.
fn generator_for(
    identifier: &NamespacedId,
    recipes: &[GeneratorRecipe],
    families: &[(NamespacedId, Arc<dyn GeneratorFamily>)],
    registry: &mut Registry<Arc<dyn TerrainGenerator>>,
    report: &mut LoadReport,
) -> GeneratorId {
    if let Some(existing) = registry.runtime_id(identifier) {
        return existing;
    }
    let kind = sections::terrain_generator_registry_kind();
    let Some(recipe) = recipes.iter().find(|recipe| recipe.instance == *identifier) else {
        report.missing_content.push((kind, identifier.clone()));
        return registry.register_missing(identifier.clone());
    };
    let Some((_, family)) = families.iter().find(|(name, _)| *name == recipe.family) else {
        report.missing_content.push((kind, identifier.clone()));
        return registry.register_missing(identifier.clone());
    };
    match family.build(&recipe.parameters) {
        Ok(generator) => registry
            .register(identifier.clone(), generator)
            .expect("the name was just found to be free"),
        Err(error) => {
            report
                .refused_recipes
                .push((identifier.clone(), error.to_string()));
            registry.register_missing(identifier.clone())
        }
    }
}

fn table_of(registry: &dyn IdentifierRegistry) -> Vec<NamespacedId> {
    (0..registry.entry_count() as u32)
        .map(|raw| {
            registry
                .identifier_of_raw(raw)
                .expect("registry ids are dense")
                .clone()
        })
        .collect()
}

impl LevelData {
    pub fn new(terrain: WorldTerrain, overrides: Grid) -> Self {
        let preferred_default_generator = terrain
            .generators()
            .entry(terrain.default_generator())
            .expect("the default generator is in its own registry")
            .identifier()
            .clone();
        Self {
            terrain,
            overrides,
            preferred_default_generator,
        }
    }

    pub fn preferred_default_generator(&self) -> &NamespacedId {
        &self.preferred_default_generator
    }

    /// Chooses the generator for regions generated from now on, and remembers the choice in the file.
    pub fn set_default_generator(
        &mut self,
        generator: GeneratorId,
    ) -> Result<(), WorldTerrainError> {
        self.terrain.set_default_generator(generator)?;
        self.preferred_default_generator = self
            .terrain
            .generators()
            .entry(generator)
            .expect("set_default_generator accepted it")
            .identifier()
            .clone();
        Ok(())
    }

    /// The brick as the game should see it: the edited one if there is one, else the generated one.
    pub fn effective_brick(&self, coordinate: BrickCoordinate) -> BrickSource {
        if let Some(edited) = self.overrides.brick(coordinate) {
            return BrickSource::Edited(Arc::clone(edited));
        }
        match self.terrain.generate(self.overrides.layout(), coordinate) {
            GenerationOutcome::Generated(brick) => BrickSource::Generated(brick),
            GenerationOutcome::Unassigned => BrickSource::Unassigned,
            GenerationOutcome::MissingGenerator(identifier) => {
                BrickSource::MissingGenerator(identifier)
            }
        }
    }

    /// Drops edited bricks that are identical to what the generator produces, so the file only
    /// holds real changes. Bricks whose generator is unassigned or unavailable are kept, since they
    /// cannot be compared. Returns how many were dropped.
    pub fn prune_unmodified_overrides(&mut self) -> usize {
        let unchanged: Vec<BrickCoordinate> = self
            .overrides
            .bricks()
            .filter(|(coordinate, edited)| {
                matches!(
                    self.terrain.generate(self.overrides.layout(), *coordinate),
                    GenerationOutcome::Generated(generated) if generated == ***edited
                )
            })
            .map(|(coordinate, _)| coordinate)
            .collect();
        for coordinate in &unchanged {
            self.overrides.remove_brick(*coordinate);
        }
        unchanged.len()
    }
}

impl WorldData {
    /// The calendar of the world's sky, if it has one: that of the computed series its bodies go by, and of those it was last saved with (a body that is in a file is not asked).
    pub fn sky_calendar(&self) -> Option<SkyCalendar> {
        self.grids
            .iter()
            .filter_map(|(_, ship)| {
                let series = &ship.rail.as_ref()?.orbit.as_ref()?.series.as_ref()?.0;
                // (The range of a series is a number of seconds; one past what an `i64` holds is held to it.)
                Some(SkyCalendar {
                    first: series.valid[0] as i64,
                    last: series.valid[1] as i64,
                })
            })
            .chain(self.remembered_calendar)
            .reduce(SkyCalendar::and)
    }

    /// A world with one level, its main level, named `main_level`.
    pub fn new(world_seed: u64, main_level: NamespacedId, level: LevelData) -> Self {
        Self {
            world_seed,
            levels: vec![(main_level, level)],
            unknown_registry_tables: BTreeMap::new(),
            opaque_sections: Vec::new(),
            entities: EntityStore::new(),
            grids: GridStore::new(),
            clock: 0,
            elapsed_time: 0,
            sky_date: 0,
            sky_set_back_at: 0,
            remembered_calendar: None,
            recipes: Vec::new(),
            secrets: Secrets::default(),
            placed: PlacedMaterials::default(),
            far_file_maker: HeldFarFileMaker::default(),
        }
    }

    /// Puts every ship that is on a rail where its rail says at `time` (a planet, a ship with terrain, at the time of natural bodies, and any other at that of ships: see
    /// [`RailTimes`]) into the life of the world (see [`crate::rail`]): its place, its turn, how fast it moves
    /// and how fast it turns. Ships are taken in order of their numbers, so what a ship goes round (a ship with a lower number) has been put in its place already,
    /// and its place and speed are what the ship that goes round it starts from. A ship that goes round another is put at the other's place and its offset from it
    /// added to the place itself (exact in bricks, and the offset itself exact to a small fraction of a voxel: see [`crate::rail::ExactOffset`]), not to the other's place as plain
    /// numbers, which at a hundred thousand times the distance of the Sun is not enough to say where a moon is. A ship that only turns stays where it is. What the rail places is the ship's **centre of mass**, so the origin of its coordinates is put at the rail's place less the centre of mass turned as the ship is turned (the same for a planet, whose centre of mass is its origin). Returns the ships whose place the world cannot hold (an orbit past the end of the
    /// coordinates), which are left where they were; and ships that go round one that is not there stay as they are.
    pub fn put_ships_on_their_rails(&mut self, time: impl Into<RailTimes>) -> Vec<GridId> {
        self.put_ships_on_their_rails_remembering(time, &mut RailMemo::default())
    }

    /// As [`WorldData::put_ships_on_their_rails`], with what the orbits say remembered in `memory`: asked again at the same time of the same rails (the server does, twice a
    /// tick), nothing is worked out twice, and every ship is put where the rails say, as before.
    pub fn put_ships_on_their_rails_remembering(
        &mut self,
        time: impl Into<RailTimes>,
        memory: &mut RailMemo,
    ) -> Vec<GridId> {
        self.put_ships_on_their_rails_selected(time, memory, |_| true, None)
    }

    /// As [`WorldData::put_ships_on_their_rails_remembering`], for the ships that `selected` says yes to only (the others are left where they are; what the orbits say of all the
    /// ships on rails is kept in `memory` as before). A ship that goes round another is put by the place the other has when it is asked, so the ship it goes round is selected
    /// with it or placed already. With `levels`, only the ships of those levels are put (a level that is not in it is left as it is: see `ServerWorld::levels_with_something_in_them`;
    /// a ship must be in a level that is in it with what it goes round).
    pub fn put_ships_on_their_rails_selected(
        &mut self,
        time: impl Into<RailTimes>,
        memory: &mut RailMemo,
        selected: impl Fn(GridId) -> bool,
        levels: Option<&std::collections::BTreeSet<voxel_space::LevelIndex>>,
    ) -> Vec<GridId> {
        let times = time.into();
        let on_rails: Vec<GridId> = self
            .grids
            .iter()
            .filter(|(_, ship)| {
                ship.rail.is_some() && levels.is_none_or(|levels| levels.contains(&ship.level))
            })
            .map(|(id, _)| id)
            .collect();
        let listed: std::collections::BTreeSet<GridId> = on_rails.iter().copied().collect();
        let on_rails: Vec<GridId> = on_rails.into_iter().filter(|id| selected(*id)).collect();
        let mut not_placed = Vec::new();
        for id in on_rails {
            // A group of ships (ships coupled by their joint ends) has one rail, on its anchor, its lowest number: the rail of the centre of mass of the group. A rail on another
            // ship of a group is of no group and is not placed (the server takes it away).
            let members = self.grids.group_of(id);
            if members.first().is_some_and(|anchor| *anchor != id) {
                continue;
            }
            // (Looked at, not copied: the borrow of the rail ends with this block, before the ship is changed.)
            let (placement, rail_spins) = {
                let ship = self.grids.get(id).expect("the ship was just listed");
                let rail = ship
                    .rail
                    .as_ref()
                    .expect("the ship was listed for its rail");
                let time = if ship.terrain.is_some() {
                    times.natural
                } else {
                    times.ships
                };
                let parent = match rail.goes_round() {
                    Some(parent) => match self.grids.get(parent) {
                        Some(parent_ship) => Some(ParentState {
                            position: parent_ship.pose.position,
                            velocity: parent_ship.linear_velocity,
                        }),
                        None => continue,
                    },
                    None => None,
                };
                (
                    place_on_a_rail(id, rail, time, memory, parent),
                    rail.spin.is_some(),
                )
            };
            // (A place the world cannot hold: the ship is left where it was.)
            let Some(state) = placement else {
                not_placed.push(id);
                continue;
            };
            let position = state.middle;
            if members.len() > 1 {
                if let Some(middle) = position
                    && !self.place_group(&members, middle, state.linear_velocity)
                {
                    not_placed.push(id);
                }
                continue;
            }
            let ship = self.grids.get_mut(id).expect("the ship was just found");
            let orientation = state.orientation.unwrap_or(ship.pose.orientation);
            // What a rail has is where the centre of mass goes: the origin of the ship's coordinates is that less the centre of mass, turned as the ship is. (A planet's
            // centre of mass is its origin, and a ship that is not turned has its origin as far from its middle as it was.)
            let position = match position {
                Some(middle) => {
                    match origin_for_centre_of_mass(middle, orientation, ship.centre_of_mass) {
                        Some(origin) => Some(origin),
                        None => {
                            not_placed.push(id);
                            continue;
                        }
                    }
                }
                None => None,
            };
            if let Some(position) = position {
                ship.pose.position = position;
            }
            ship.pose.orientation = orientation;
            ship.linear_velocity = state.linear_velocity;
            // A rail with no spin has no turn to give: a ship's own turn is left to whoever turns it (the bodies, for a ship), and a planet has none.
            if rail_spins || ship.terrain.is_some() {
                ship.angular_velocity = state.angular_velocity;
            }
        }
        memory.keep_only(|ship| listed.contains(&ship));
        not_placed
    }

    /// Puts a group of ships where its rail says: **the whole group goes by the same, so that its centre of mass is at `middle`, and its speed is changed by the same, so that
    /// the speed of its centre of mass is `velocity`.** How the ships stand against each other, how they face, how fast they turn and how fast they go against each other are the
    /// bodies' (a group has joints, which move), and are not touched; a group of which every ship is frozen has no motion of its own, and all its ships go at `velocity`. Whether it
    /// was put: not if a ship of it is not in memory, or the place cannot be held (nothing changes then).
    fn place_group(
        &mut self,
        members: &[GridId],
        middle: WorldPosition,
        velocity: [f64; 3],
    ) -> bool {
        let Some(centre) = self.grids.group_centre(members) else {
            return false;
        };
        let apart = centre.position.displacement_to(middle);
        let boost = [0, 1, 2].map(|axis| velocity[axis] - centre.velocity[axis]);
        let all_frozen = members
            .iter()
            .all(|member| self.grids.get(*member).is_some_and(|ship| ship.frozen));
        let mut moved = Vec::with_capacity(members.len());
        for member in members {
            let ship = self.grids.get(*member).expect("the group centre found it");
            let Some(position) = ship.pose.position.displaced(apart) else {
                return false;
            };
            moved.push((*member, position));
        }
        for (member, position) in moved {
            let ship = self.grids.get_mut(member).expect("it was just found");
            ship.pose.position = position;
            ship.linear_velocity = if all_frozen {
                velocity
            } else {
                [0, 1, 2].map(|axis| ship.linear_velocity[axis] + boost[axis])
            };
        }
        true
    }

    /// The recipes of the terrain generators that are data, in the order they were added.
    pub fn generator_recipes(&self) -> &[GeneratorRecipe] {
        &self.recipes
    }

    /// Adds a terrain generator made from a recipe, to the table of generators of every level, after the others (the numbers of those do not move). The family is
    /// one of `families`. Nothing changes if the family is not among them, refuses the parameters, or the name is taken.
    pub fn add_generator_recipe(
        &mut self,
        recipe: GeneratorRecipe,
        families: &[(NamespacedId, Arc<dyn GeneratorFamily>)],
    ) -> Result<GeneratorId, RecipeError> {
        let (_, family) = families
            .iter()
            .find(|(name, _)| *name == recipe.family)
            .ok_or_else(|| RecipeError::UnknownFamily(recipe.family.clone()))?;
        let generator = family
            .build(&recipe.parameters)
            .map_err(|error| RecipeError::Refused {
                instance: recipe.instance.clone(),
                message: error.to_string(),
            })?;
        if self
            .main()
            .terrain
            .generators()
            .runtime_id(&recipe.instance)
            .is_some()
        {
            return Err(RecipeError::NameTaken(recipe.instance));
        }
        let mut added = None;
        for (_, level) in &mut self.levels {
            added = Some(
                level
                    .terrain
                    .register_generator(recipe.instance.clone(), Arc::clone(&generator))
                    .expect("the name is new, and every level has the same table"),
            );
        }
        self.recipes.push(recipe);
        Ok(added.expect("a world has a level"))
    }

    /// Adds a level after the existing ones. It must use the same channels and terrain generator
    /// versions as they do, and its generators must have been built from this world's seed: clients
    /// regenerate terrain from the seed they are told, so a level made with another seed shows them
    /// other terrain than the server has. Nothing here can check that.
    pub fn add_level(
        &mut self,
        id: NamespacedId,
        level: LevelData,
    ) -> Result<LevelIndex, LevelError> {
        if self.level_index(&id).is_some() {
            return Err(LevelError::Duplicate(id));
        }
        let main = self.main();
        if main.overrides.layout() != level.overrides.layout() {
            return Err(LevelError::DifferentChannels(id));
        }
        if generator_table(&main.terrain) != generator_table(&level.terrain) {
            return Err(LevelError::DifferentGenerators(id));
        }
        let index = LevelIndex::new(u32::try_from(self.levels.len()).expect("few levels"));
        self.levels.push((id, level));
        Ok(index)
    }

    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Every level with its identifier, in index order.
    pub fn levels(&self) -> impl ExactSizeIterator<Item = (LevelIndex, &NamespacedId, &LevelData)> {
        self.levels
            .iter()
            .enumerate()
            .map(|(index, (id, level))| (LevelIndex::new(index as u32), id, level))
    }

    pub fn level(&self, index: LevelIndex) -> Option<&LevelData> {
        self.levels
            .get(index.get() as usize)
            .map(|(_, level)| level)
    }

    pub fn level_mut(&mut self, index: LevelIndex) -> Option<&mut LevelData> {
        self.levels
            .get_mut(index.get() as usize)
            .map(|(_, level)| level)
    }

    pub fn level_id(&self, index: LevelIndex) -> Option<&NamespacedId> {
        self.levels.get(index.get() as usize).map(|(id, _)| id)
    }

    pub fn level_index(&self, id: &NamespacedId) -> Option<LevelIndex> {
        self.levels
            .iter()
            .position(|(level_id, _)| level_id == id)
            .map(|position| LevelIndex::new(position as u32))
    }

    /// Every level, to change what is the same in all of them (the table of generators).
    pub(crate) fn every_level_mut(&mut self) -> impl Iterator<Item = &mut LevelData> {
        self.levels.iter_mut().map(|(_, level)| level)
    }

    /// The level where players start.
    pub fn main(&self) -> &LevelData {
        &self.levels[0].1
    }

    pub fn main_mut(&mut self) -> &mut LevelData {
        &mut self.levels[0].1
    }

    /// The main level's data, dropping the rest of the world. How a game makes a level of its own
    /// kind to add to another world: build a new world and take its main level.
    pub fn into_main(mut self) -> LevelData {
        self.levels.swap_remove(0).1
    }

    /// Prunes every level; see [`LevelData::prune_unmodified_overrides`].
    pub fn prune_unmodified_overrides(&mut self) -> usize {
        self.levels
            .iter_mut()
            .map(|(_, level)| level.prune_unmodified_overrides())
            .sum()
    }

    /// The entities of the world.
    pub fn entities(&self) -> &EntityStore {
        &self.entities
    }

    pub fn entities_mut(&mut self) -> &mut EntityStore {
        &mut self.entities
    }

    /// The grids that are not the terrain of a level.
    pub fn grids(&self) -> &GridStore {
        &self.grids
    }

    pub fn grids_mut(&mut self) -> &mut GridStore {
        &mut self.grids
    }

    /// Where an entity in the frame of a ship is in the world, as a pose in the root grid of the ship's level: the place it is put at if its
    /// ship is lost. `None` for an entity that is not in a ship's frame, or in the frame of one the world does not know, or at a place
    /// the world cannot hold.
    fn place_in_the_world(&self, entity: &Entity) -> Option<EntityPose> {
        entity.pose.grid.root_level().is_none().then_some(())?;
        let (level, pose) = self.grids.frame_of(entity.pose.grid)?;
        let (position, orientation) =
            pose.place_in_world(entity.pose.position, entity.pose.orientation)?;
        Some(EntityPose::new(GridId::root(level), position, orientation))
    }

    /// Sections of plugins, in file order. Never interpreted here.
    /// Play time ([`WorldTimes::play`]): whole ticks the world has run, a twentieth of a second each. What bans, timers and expiry are counted in: **nothing that is a
    /// function of the date reads this** (see [`WorldData::elapsed_time`] and [`WorldData::sky_date`]).
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// See [`WorldTimes::elapsed`].
    pub fn elapsed_time(&self) -> u64 {
        self.elapsed_time
    }

    /// See [`WorldTimes::sky_date`].
    pub fn sky_date(&self) -> i64 {
        self.sky_date
    }

    /// The three times of the world.
    pub fn times(&self) -> WorldTimes {
        WorldTimes {
            play: self.clock,
            elapsed: self.elapsed_time,
            sky_date: self.sky_date,
        }
    }

    /// Puts the three times where they are said to be: for a world that is prepared, and for tests. A game that changes the date uses [`WorldData::set_date`].
    pub fn set_times(&mut self, times: WorldTimes) {
        self.clock = times.play;
        self.elapsed_time = times.elapsed;
        self.sky_date = times.sky_date;
    }

    /// Begins the world at `ticks`: all three times are there.
    pub fn set_clock(&mut self, ticks: u64) {
        self.set_times(WorldTimes::starting_at(ticks));
    }

    /// Lets time pass: all three times go on by `ticks`. A time stops at the greatest number it can hold.
    pub fn advance_clock(&mut self, ticks: u64) {
        self.clock = self.clock.saturating_add(ticks);
        self.elapsed_time = self.elapsed_time.saturating_add(ticks);
        self.sky_date = self.sky_date.saturating_add_unsigned(ticks);
    }

    /// Lets a tick of play pass at a rate: play time goes on by one, and the elapsed time and the sky date by `rate` (a time warp; nothing at a rate of nothing). A time
    /// stops at the greatest number it can hold.
    pub fn advance_at_rate(&mut self, rate: u64) {
        self.clock = self.clock.saturating_add(1);
        self.elapsed_time = self.elapsed_time.saturating_add(rate);
        self.sky_date = self.sky_date.saturating_add_unsigned(rate);
    }

    /// Sets the sky to `date` (a tick of the sky date). **Forward**, the elapsed time goes on by as much, so what grows has grown; **back**, only the sky moves, so that
    /// nothing un-grows (the owner, 2026-12-20). Play time is not touched.
    pub fn set_date(&mut self, date: i64) {
        if date > self.sky_date {
            self.elapsed_time = self
                .elapsed_time
                .saturating_add(date.abs_diff(self.sky_date));
        }
        if date < self.sky_date {
            self.sky_set_back_at = self.elapsed_time;
        }
        self.sky_date = date;
    }

    /// The elapsed time the sky was last set back at, or nothing if it never was. From then on the natural bodies have been where the ships' time says they are **less
    /// what was taken from the sky**; before it they were not, so what looks back along a ship's path (when it came into a moon's sphere) looks no farther than this.
    pub fn sky_set_back_at(&self) -> u64 {
        self.sky_set_back_at
    }

    pub fn opaque_sections(&self) -> &[Section] {
        &self.opaque_sections
    }

    /// Adds a plugin's section, or replaces its existing one of the same identifier.
    pub fn set_opaque_section(&mut self, section: Section) {
        match self
            .opaque_sections
            .iter_mut()
            .find(|existing| existing.identifier == section.identifier)
        {
            Some(existing) => *existing = section,
            None => self.opaque_sections.push(section),
        }
    }

    /// Serializes the world as a world file. `registries` supplies, per registry kind, the table translating raw ids
    /// to identifiers; it must include every kind a content channel uses (unless the kind came from
    /// a file whose plugin is missing, in which case the table is kept from loading).
    ///
    /// For a world in which no ship is in memory (a world of terrain, or one whose ships are all in files, which the world file names).
    /// A world with a ship in memory is saved with [`WorldData::save_with_ships`], which makes the file of the ship as well.
    pub fn save(
        &self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> Result<Vec<u8>, SaveError> {
        if !self.grids.is_empty() {
            return Err(SaveError::ShipsInMemory(self.grids.len()));
        }
        if self.private_world().is_some() {
            return Err(SaveError::PrivateFileNeeded);
        }
        let records = self.grid_records(&[]);
        let mut all = self.engine_sections(registries, Some(&records))?;
        all.extend(self.opaque_sections.iter().cloned());
        Ok(write_container(&all))
    }

    /// Says what makes the far files of the ships that a save writes the files of: it is asked in every [`WorldData::save_with_ships`] with the ships the save made files of, and
    /// what it makes goes in [`WorldSave::new_far_files`]. Kept by the world, so that a world a server has given back is saved as the server saved it.
    pub fn set_far_file_maker(&mut self, maker: FarFileMaker) {
        self.far_file_maker = HeldFarFileMaker(Some(maker));
    }

    /// Serializes the world as a world file and a file for each ship that is in memory, as they stand. The files are named with numbers the
    /// world has not used before, so none is the name of a file that the world file on the disk still names. The ships that are in files
    /// are named by the world file as they are.
    pub fn save_with_ships(
        &mut self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> Result<WorldSave, SaveError> {
        // What the save writes is taken: the materials in it are recorded first, so that the private file of this save has them.
        self.record_materials_in_stored_bricks();
        let format = self.ship_format(registries)?;
        let mut new_ship_files = Vec::with_capacity(self.grids.len());
        let mut loaded = Vec::with_capacity(self.grids.len());
        // (The files are all made before any number is taken, so a save that cannot be made does not use any up.)
        let mut made = Vec::with_capacity(self.grids.len());
        for (id, ship) in self.grids.iter() {
            let level = self
                .level_id(ship.level)
                .expect("a ship is in a level the world has");
            let bytes = format
                .encode(ship, level)
                .map_err(|source| SaveError::Ship { grid: id, source })?;
            made.push((
                id,
                level.clone(),
                ship.pose,
                ship.world_brick_bounds(),
                ship.own_brick_box(),
                ship.terrain.is_some(),
                ship.rail.is_some(),
                bytes,
            ));
        }
        for (id, level, pose, bounds, extent, has_terrain, on_a_rail, bytes) in made {
            let serial = self.grids.take_serial();
            loaded.push(GridRecord {
                id,
                level,
                pose,
                bounds,
                extent,
                serial,
                checksum: crc32fast::hash(&bytes),
                waits_for_those_aboard: false,
                has_terrain,
                on_a_rail,
            });
            new_ship_files.push((ShipFileName::new(id, serial), bytes));
        }
        let new_planets: BTreeSet<GridId> = loaded
            .iter()
            .filter(|record| record.has_terrain)
            .map(|record| record.id)
            .collect();
        let records = self.grid_records(&loaded);
        let mut named_ship_files: BTreeSet<ShipFileName> =
            new_ship_files.iter().map(|(name, _)| *name).collect();
        named_ship_files.extend(self.grids.parked().map(|(_, parked)| parked.file));
        let mut all = self.engine_sections(registries, Some(&records))?;
        all.extend(self.opaque_sections.iter().cloned());
        let mut save = WorldSave {
            world: write_container(&all),
            new_ship_files,
            named_ship_files,
            private_file: self.private_world().map(PrivateFile::new),
            new_far_files: Vec::new(),
            new_planets,
        };
        if let Some(maker) = &self.far_file_maker.0 {
            save.new_far_files = maker(&save.new_ships(), &format);
        }
        Ok(save)
    }

    /// The ships a world file lists: those that are in memory (as `loaded` records them, in order of id) and those that are in files, in
    /// order of id.
    fn grid_records(&self, loaded: &[GridRecord]) -> GridsRecord {
        let mut ships: Vec<GridRecord> = loaded.to_vec();
        ships.extend(self.grids.parked().map(|(id, parked)| {
            GridRecord {
                id,
                level: self
                    .level_id(parked.level)
                    .expect("a ship is in a level the world has")
                    .clone(),
                pose: parked.pose,
                bounds: parked.bounds,
                extent: parked.extent,
                serial: parked.file.serial,
                checksum: parked.checksum,
                waits_for_those_aboard: parked.waits_for_those_aboard,
                has_terrain: parked.has_terrain,
                on_a_rail: parked.on_a_rail,
            }
        }));
        ships.sort_by_key(|ship| ship.id);
        GridsRecord {
            next: self.grids.next_id(),
            next_serial: self.grids.next_serial(),
            ships,
            tombstones: self
                .grids
                .tombstones()
                .map(|(id, successors)| (id, successors.to_vec()))
                .collect(),
            couplings: self.grids.coupled().iter().copied().collect(),
            immobilized: self.grids.immobilized().iter().copied().collect(),
        }
    }

    /// Puts a ship that is in a file into memory, where it was and moving as it was. Nothing changes if the file cannot be read, is not
    /// the one the world saved, or is damaged.
    pub fn load_ship(
        &mut self,
        id: GridId,
        files: &dyn ShipFiles,
        format: &ShipFormat,
    ) -> Result<(), ShipLoadError> {
        let ship = self.read_ship(id, files, format)?;
        self.admit_ship(id, ship)
    }

    /// The ship that is in a file, as it would be if it were brought in, without bringing it in: for whoever wants to see where it would
    /// land, and perhaps change it, before it does. Nothing changes in the world.
    pub fn read_ship(
        &self,
        id: GridId,
        files: &dyn ShipFiles,
        format: &ShipFormat,
    ) -> Result<MovingGrid, ShipLoadError> {
        let parked = self
            .grids
            .get_parked(id)
            .ok_or(ShipLoadError::NotParked(id))?
            .clone();
        let bytes = files
            .read(&parked.file)
            .map_err(|source| ShipLoadError::Unreadable {
                grid: id,
                file: parked.file,
                source,
            })?;
        let found = crc32fast::hash(&bytes);
        if found != parked.checksum {
            return Err(ShipLoadError::WrongFile {
                grid: id,
                file: parked.file,
                expected: parked.checksum,
                found,
            });
        }
        let contents = format
            .decode(&bytes)
            .map_err(|source| ShipLoadError::Damaged {
                grid: id,
                file: parked.file,
                source,
            })?;
        // The world file says where the ship is; the file says how it moved (a file that was shared may not say).
        let flight = contents.flight;
        Ok(MovingGrid {
            hull: None,
            level: parked.level,
            pose: flight.map_or(parked.pose, |flight| flight.pose),
            linear_velocity: flight.map_or([0.0; 3], |flight| flight.linear_velocity),
            angular_velocity: flight.map_or([0.0; 3], |flight| flight.angular_velocity),
            mass: contents.terrain.map_or(0.0, |terrain| terrain.mass),
            centre_of_mass: [0.0; 3],
            held: flight.is_some_and(|flight| flight.held),
            frozen: false,
            on_pilot_logout: flight.map_or(Default::default(), |flight| flight.on_pilot_logout),
            voxels: contents.voxels,
            terrain: contents.terrain,
            rail: contents.rail,
            sections: contents.sections,
        })
    }

    /// Brings a ship that is in a file into memory as this ship (the one that [`WorldData::read_ship`] gave, changed or not). The ship
    /// that was in the file is gone from the world's list of ships in files, and the ship in memory is the one given.
    pub fn admit_ship(&mut self, id: GridId, ship: MovingGrid) -> Result<(), ShipLoadError> {
        self.grids
            .unpark(id, ship)
            .map(|_| ())
            .ok_or(ShipLoadError::NotParked(id))
    }

    /// Puts a ship that is in memory into a file, and out of memory. What is aboard it stays where it is, in the ship's frame. Nothing
    /// changes if the file cannot be written.
    pub fn park_ship(
        &mut self,
        id: GridId,
        waits_for_those_aboard: bool,
        files: &mut dyn ShipFiles,
        format: &ShipFormat,
    ) -> Result<(), ShipParkError> {
        // A body that goes into a file is not asked for its series again: the sky's calendar is taken first.
        self.remembered_calendar = self.sky_calendar();
        let ship = self.grids.get(id).ok_or(ShipParkError::NotLoaded(id))?;
        let level = self
            .level_id(ship.level)
            .expect("a ship is in a level the world has");
        let bytes = format
            .encode(ship, level)
            .map_err(|source| ShipParkError::Encoding { grid: id, source })?;
        // A ship's file is written outside a save: the materials it holds are recorded, and the private file written, before it is, so that nothing on the disk
        // names a material that is not recorded.
        let held = self.materials_in(&ship.voxels);
        if !held.is_empty() {
            for block in held {
                self.record_material_block(block);
            }
            if let Some(private) = self.private_world() {
                files
                    .write_private(&PrivateFile::new(private))
                    .map_err(|source| ShipParkError::Writing { grid: id, source })?;
            }
        }
        let file = ShipFileName::new(id, self.grids.take_serial());
        files
            .write(&file, &bytes)
            .map_err(|source| ShipParkError::Writing { grid: id, source })?;
        let ship = self
            .grids
            .get(id)
            .expect("the ship was in memory a moment ago");
        let level = ship.level;
        let parked = ParkedGrid {
            level,
            pose: ship.pose,
            bounds: ship.world_brick_bounds(),
            extent: ship.own_brick_box(),
            file,
            checksum: crc32fast::hash(&bytes),
            waits_for_those_aboard,
            has_terrain: ship.terrain.is_some(),
            on_a_rail: ship.rail.is_some(),
        };
        self.grids
            .park(id, parked)
            .expect("the ship was in memory a moment ago");
        Ok(())
    }

    /// The world's shape without its contents, as a small world file: seed, registry tables, channel
    /// layout, and each level's name and generator setup, but no generator assignments, edited
    /// bricks or plugin sections. A server sends this to a joining client, which loads it like a
    /// save and then learns the assignments and bricks it needs as they come into view.
    pub fn describe(
        &self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> Result<Vec<u8>, SaveError> {
        Ok(write_container(&self.engine_sections(registries, None)?))
    }

    /// The identifiers of the entries of each registry, in order of their numbers: those the registries give, and the tables the file had of
    /// registries nobody supplied one for this time. These are the tables a description tells a client of.
    pub fn registry_tables(
        &self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> BTreeMap<NamespacedId, Vec<NamespacedId>> {
        let mut tables = self.unknown_registry_tables.clone();
        for (kind, registry) in registries {
            tables.insert(kind.clone(), table_of(*registry));
        }
        tables
    }

    /// What it takes to write the files of this world's ships and to read them again.
    pub fn ship_format(
        &self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> Result<ShipFormat, SaveError> {
        let mut tables = self.registry_tables(registries);
        tables.insert(
            sections::terrain_generator_registry_kind(),
            generator_table(&self.main().terrain),
        );
        ShipFormat::new(
            self.world_seed,
            &tables,
            Arc::clone(self.main().overrides.layout()),
        )
    }

    fn section(identifier: NamespacedId, payload: Vec<u8>) -> Section {
        let version = if identifier == sections::entities_id() || identifier == sections::grids_id()
        {
            sections::POSES_VERSION
        } else {
            sections::SUPPORTED_VERSION
        };
        Section {
            identifier,
            version,
            payload,
        }
    }

    /// Header, registries, channels and levels, with the levels' assignments and bricks, and the entities and the ships `grids` lists,
    /// if there is a list of ships (a world's description has none, and has none of the contents).
    fn engine_sections(
        &self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
        grids: Option<&GridsRecord>,
    ) -> Result<Vec<Section>, SaveError> {
        let with_contents = grids.is_some();
        let main = self.main();
        let mut tables = self.registry_tables(registries);
        tables.insert(
            sections::terrain_generator_registry_kind(),
            generator_table(&main.terrain),
        );

        let layout = main.overrides.layout();
        let channel_records: Vec<ChannelRecord> = layout
            .channels()
            .iter()
            .map(|channel| ChannelRecord {
                identifier: channel.identifier.clone(),
                default_value: channel.default_value,
                value_kind: channel.value_kind.clone(),
            })
            .collect();
        for channel in &channel_records {
            if let ChannelValueKind::Content { registry } = &channel.value_kind
                && !tables.contains_key(registry)
            {
                return Err(SaveError::MissingRegistry {
                    channel: channel.identifier.clone(),
                    registry: registry.clone(),
                });
            }
        }

        let sorted_bricks: Vec<Vec<BrickCoordinate>> = self
            .levels
            .iter()
            .map(|(_, level)| {
                if with_contents {
                    level.overrides.sorted_brick_coordinates()
                } else {
                    Vec::new()
                }
            })
            .collect();
        let to_write: Vec<LevelToWrite<'_>> = self
            .levels
            .iter()
            .zip(&sorted_bricks)
            .map(|((id, level), coordinates)| LevelToWrite {
                id,
                generators: GeneratorsRecord {
                    default_generator: level.preferred_default_generator.clone(),
                    assignment_cube_level: level.terrain.assignment_cube_level(),
                    leaves: if with_contents {
                        level
                            .terrain
                            .assignments()
                            .leaves()
                            .into_iter()
                            .map(|(cube, generator)| (cube, generator.map(|id| id.raw())))
                            .collect()
                    } else {
                        Vec::new()
                    },
                },
                bricks: coordinates
                    .iter()
                    .map(|&coordinate| {
                        (
                            coordinate,
                            &**level
                                .overrides
                                .brick(coordinate)
                                .expect("listed brick exists"),
                        )
                    })
                    .collect(),
            })
            .collect();
        let mut written = vec![
            Self::section(
                sections::header_id(),
                sections::encode_header(&Header {
                    world_seed: self.world_seed,
                    engine_version: env!("CARGO_PKG_VERSION").to_owned(),
                }),
            ),
            Self::section(
                sections::registries_id(),
                sections::encode_registries(
                    &tables
                        .into_iter()
                        .map(|(kind, entries)| RegistryTable { kind, entries })
                        .collect::<Vec<_>>(),
                ),
            ),
            Self::section(
                sections::channels_id(),
                sections::encode_channels(&channel_records),
            ),
        ];
        // The recipes are the shape of the world, which a client needs to make the same generators: in a description too. A world with none writes no section.
        if !self.recipes.is_empty() {
            written.push(Self::section(
                sections::generator_recipes_id(),
                sections::encode_generator_recipes(&self.recipes),
            ));
        }
        written.push(Self::section(
            sections::levels_id(),
            sections::encode_levels(&to_write),
        ));
        // Entities are contents: a description does not have them, and a world that never had any does not
        // write the section, so it saves as it did before entities existed.
        if with_contents && sections::entities_are_saved(&self.entities) {
            written.push(Self::section(
                sections::entities_id(),
                sections::encode_entities_with(&self.entities, |entity| {
                    self.place_in_the_world(entity)
                }),
            ));
        }
        // The clock is contents, and a world that has not ticked does not write the section.
        if with_contents && self.clock != 0 {
            written.push(Self::section(
                sections::clock_id(),
                sections::encode_clock(self.clock),
            ));
        }
        // And the two other times only of a world whose date has been set (or warped): as how far each is from the one before it, so that a build that does not know the
        // section keeps it as it is and the times stay as far apart as they were.
        if with_contents
            && (self.times() != WorldTimes::starting_at(self.clock) || self.sky_set_back_at != 0)
        {
            written.push(Self::section(
                sections::universe_time_id(),
                sections::encode_universe_time(
                    clamped(i128::from(self.elapsed_time) - i128::from(self.clock)),
                    clamped(i128::from(self.sky_date) - i128::from(self.elapsed_time)),
                    self.sky_set_back_at,
                ),
            ));
        }
        // The calendar of a sky that has one, since the bodies that say it may be in files when it is asked for.
        if with_contents && let Some(calendar) = self.sky_calendar() {
            written.push(Self::section(
                sections::sky_calendar_id(),
                sections::encode_sky_calendar(calendar.first, calendar.last),
            ));
        }
        // The fingerprints of the world's secrets are contents (a client is told nothing of them), and a world that never had materials does
        // not write the section.
        let fingerprints = self.secrets.fingerprints();
        if with_contents && !fingerprints.is_empty() {
            written.push(Self::section(
                sections::secret_fingerprints_id(),
                sections::encode_secret_fingerprints(&fingerprints),
            ));
        }
        // Ships are contents as well, and a world that never had one does not write the section.
        if let Some(record) = grids
            && self.grids.is_worth_saving()
        {
            written.push(Self::section(
                sections::grids_id(),
                sections::encode_grids(record),
            ));
        }
        Ok(written)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Container(#[from] ContainerError),
    #[error("section {section} is malformed: {source}")]
    Section {
        section: NamespacedId,
        source: DecodeError,
    },
    #[error("the world file has no header")]
    MissingHeader,
    #[error(
        "section {section} is version {version}, newer than this program understands; loading would lose data"
    )]
    UnsupportedEngineSection { section: NamespacedId, version: u32 },
    #[error(
        "the world file has both a list of levels and the generator or brick sections of a file with one level"
    )]
    LevelsAndLegacySections,
    #[error(
        "the world file has a recipe for {0}, which is a terrain generator that the game makes itself"
    )]
    RecipeShadowsGenerator(NamespacedId),
    #[error("registry {0} is listed twice")]
    DuplicateRegistry(NamespacedId),
    #[error("registry {registry} lists {entry} twice")]
    DuplicateRegistryEntry {
        registry: NamespacedId,
        entry: NamespacedId,
    },
    #[error("channel {0} is listed twice")]
    DuplicateChannel(NamespacedId),
    #[error(
        "channel {channel} is defined by the game with different value meaning than the file records"
    )]
    ChannelKindMismatch { channel: NamespacedId },
    #[error(
        "the game defines channel {channel} using registry {registry}, but supplied no such registry"
    )]
    RegistryNotSupplied {
        channel: NamespacedId,
        registry: NamespacedId,
    },
    #[error("the file's tables do not account for its contents: {0}")]
    Translation(#[from] TranslationError),
    #[error("the world's channels do not form a valid layout: {0}")]
    Layout(#[from] GridLayoutError),
    #[error("the terrain could not be set up: {0}")]
    Terrain(#[from] WorldTerrainError),
    #[error("{ship} is listed in level {level}, which the world does not have")]
    ShipInUnknownLevel { ship: GridId, level: NamespacedId },
}

/// What the game supplies so a world file can be turned into runtime data.
pub struct LoadContext<'a> {
    /// The game's own channels, in its order. They keep their indices in the loaded grid; channels
    /// found only in the file are appended after them.
    pub channels: Vec<ChannelDefinition>,
    /// The content registries, by kind. Ids in the file are translated into these; identifiers the
    /// registry does not know become placeholders.
    pub registries: Vec<(NamespacedId, &'a mut dyn IdentifierRegistry)>,
    /// The terrain generator versions currently available.
    pub generators: Registry<Arc<dyn TerrainGenerator>>,
    /// The families of terrain generators currently available, by name: what a world's recipes are made with.
    pub families: Vec<(NamespacedId, Arc<dyn GeneratorFamily>)>,
    /// Used as the default generator when the one a level asked for is unavailable.
    pub fallback_default_generator: NamespacedId,
    /// Used when the file has no generator section.
    pub assignment_cube_level: u8,
    /// The name of the one level of a file written before worlds had levels, which does not name it.
    pub legacy_level: NamespacedId,
}

impl std::fmt::Debug for LoadContext<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoadContext")
            .field("channels", &self.channels.len())
            .field(
                "registries",
                &self
                    .registries
                    .iter()
                    .map(|(kind, _)| kind.as_str())
                    .collect::<Vec<_>>(),
            )
            .field("generators", &self.generators.len())
            .field("families", &self.families.len())
            .field(
                "fallback_default_generator",
                &self.fallback_default_generator,
            )
            .finish()
    }
}

/// What was not as the game expected while loading. None of it is an error: the data is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// Content named in the file that no loaded plugin provides, as (registry kind, identifier).
    pub missing_content: Vec<(NamespacedId, NamespacedId)>,
    /// Channels in the file that the game does not define; their data is kept.
    pub extra_channels: Vec<NamespacedId>,
    /// Channels whose default value in the file differs from the game's; the game's is used.
    pub changed_channel_defaults: Vec<NamespacedId>,
    /// Plugin sections kept without being interpreted.
    pub opaque_sections: Vec<NamespacedId>,
    /// Registry kinds in the file that the game supplied no registry for.
    pub unknown_registry_kinds: Vec<NamespacedId>,
    /// Levels whose preferred default generator is unavailable, as (level, the generator it asked for).
    pub unavailable_default_generators: Vec<(NamespacedId, NamespacedId)>,
    /// Recipes whose family refused the parameters, as (the instance, why). The generator is a placeholder and the recipe is kept.
    pub refused_recipes: Vec<(NamespacedId, String)>,
}

impl LoadReport {
    /// The plugins (namespaces) whose content is missing.
    pub fn missing_namespaces(&self) -> BTreeSet<String> {
        self.missing_content
            .iter()
            .map(|(_, identifier)| identifier.namespace().to_owned())
            .collect()
    }
}

/// The levels of a file, as they were written.
#[derive(Debug)]
enum ParsedLevels {
    Listed(Vec<LevelRecord>),
    /// A file written before worlds had levels: one level, with its generators and bricks in
    /// sections of their own.
    Legacy {
        generators: Option<GeneratorsRecord>,
        bricks: Vec<(BrickCoordinate, Brick)>,
    },
}

/// A level read from a file, before it is turned into runtime data. A file written before worlds had
/// levels may have no generator setup.
struct LevelToLoad {
    id: NamespacedId,
    generators: Option<GeneratorsRecord>,
    bricks: Vec<(BrickCoordinate, Brick)>,
}

/// A world file that has been read and checked but not yet turned into runtime data. This split lets
/// a game read the seed first and build its terrain generators from it.
#[derive(Debug)]
pub struct ParsedWorld {
    header: Header,
    registries: Vec<RegistryTable>,
    channels: Vec<ChannelRecord>,
    levels: ParsedLevels,
    entities: EntityStore,
    /// Where the entities in the frames of ships fall back to if their ships are lost.
    entity_fallbacks: BTreeMap<EntityId, EntityPose>,
    grids: Option<GridsRecord>,
    clock: u64,
    /// How far the elapsed time is from play time, and the sky date from the elapsed time.
    time_offsets: Option<(i64, i64, u64)>,
    sky_calendar: Option<SkyCalendar>,
    recipes: Vec<GeneratorRecipe>,
    secret_fingerprints: Vec<Fingerprint>,
    opaque_sections: Vec<Section>,
}

impl ParsedWorld {
    pub fn parse(bytes: &[u8]) -> Result<Self, LoadError> {
        let mut header = None;
        let mut registries = Vec::new();
        let mut channels = Vec::new();
        let mut listed_levels = None;
        let mut legacy_generators = None;
        let mut legacy_bricks = None;
        let mut entities = EntityStore::new();
        let mut entity_fallbacks = BTreeMap::new();
        let mut grids = None;
        let mut clock = 0;
        let mut time_offsets = None;
        let mut sky_calendar = None;
        let mut recipes = Vec::new();
        let mut secret_fingerprints = Vec::new();
        let mut opaque_sections = Vec::new();
        for section in read_container(bytes)? {
            let known = [
                sections::header_id(),
                sections::registries_id(),
                sections::channels_id(),
                sections::levels_id(),
                sections::generators_id(),
                sections::override_bricks_id(),
                sections::entities_id(),
                sections::grids_id(),
                sections::clock_id(),
                sections::universe_time_id(),
                sections::sky_calendar_id(),
                sections::generator_recipes_id(),
                sections::secret_fingerprints_id(),
            ]
            .contains(&section.identifier);
            if !known {
                opaque_sections.push(section);
                continue;
            }
            if !sections::reads_version(&section.identifier, section.version) {
                return Err(LoadError::UnsupportedEngineSection {
                    section: section.identifier,
                    version: section.version,
                });
            }
            let wrap = |source| LoadError::Section {
                section: section.identifier.clone(),
                source,
            };
            let payload = &section.payload[..];
            if section.identifier == sections::header_id() {
                header = Some(sections::decode_header(payload).map_err(wrap)?);
            } else if section.identifier == sections::registries_id() {
                registries = sections::decode_registries(payload).map_err(wrap)?;
            } else if section.identifier == sections::channels_id() {
                channels = sections::decode_channels(payload).map_err(wrap)?;
            } else if section.identifier == sections::levels_id() {
                listed_levels = Some(sections::decode_levels(payload).map_err(wrap)?);
            } else if section.identifier == sections::entities_id() {
                (entities, entity_fallbacks) =
                    sections::decode_entities_with_fallbacks(payload).map_err(wrap)?;
            } else if section.identifier == sections::grids_id() {
                grids = Some(sections::decode_grids(payload).map_err(wrap)?);
            } else if section.identifier == sections::clock_id() {
                clock = sections::decode_clock(payload).map_err(wrap)?;
            } else if section.identifier == sections::universe_time_id() {
                time_offsets = Some(sections::decode_universe_time(payload).map_err(wrap)?);
            } else if section.identifier == sections::sky_calendar_id() {
                let (first, last) = sections::decode_sky_calendar(payload).map_err(wrap)?;
                sky_calendar = Some(SkyCalendar { first, last });
            } else if section.identifier == sections::generator_recipes_id() {
                recipes = sections::decode_generator_recipes(payload).map_err(wrap)?;
            } else if section.identifier == sections::secret_fingerprints_id() {
                secret_fingerprints =
                    sections::decode_secret_fingerprints(payload).map_err(wrap)?;
            } else if section.identifier == sections::generators_id() {
                legacy_generators = Some(sections::decode_generators(payload).map_err(wrap)?);
            } else {
                legacy_bricks = Some(sections::decode_override_bricks(payload).map_err(wrap)?);
            }
        }
        let levels = match listed_levels {
            Some(levels) => {
                if legacy_generators.is_some() || legacy_bricks.is_some() {
                    return Err(LoadError::LevelsAndLegacySections);
                }
                ParsedLevels::Listed(levels)
            }
            None => ParsedLevels::Legacy {
                generators: legacy_generators,
                bricks: legacy_bricks.unwrap_or_default(),
            },
        };
        Ok(Self {
            header: header.ok_or(LoadError::MissingHeader)?,
            registries,
            channels,
            levels,
            entities,
            entity_fallbacks,
            grids,
            clock,
            time_offsets,
            sky_calendar,
            recipes,
            secret_fingerprints,
            opaque_sections,
        })
    }

    pub fn world_seed(&self) -> u64 {
        self.header.world_seed
    }

    /// Turns the file into runtime data, translating ids and keeping everything the game cannot
    /// interpret.
    pub fn load(self, context: LoadContext<'_>) -> Result<(WorldData, LoadReport), LoadError> {
        self.load_with_translator(context)
            .map(|(world, report, _)| (world, report))
    }

    /// Like [`ParsedWorld::load`], and also returns the translator for what the source supplies
    /// later. A client that learns a world from a server (which sends this same description, then
    /// bricks as they come into view) needs it to understand those bricks.
    pub fn load_with_translator(
        self,
        context: LoadContext<'_>,
    ) -> Result<(WorldData, LoadReport, SourceTranslator), LoadError> {
        let LoadContext {
            channels: game_channels,
            mut registries,
            generators: mut generator_registry,
            families,
            fallback_default_generator,
            assignment_cube_level,
            legacy_level,
        } = context;
        let mut report = LoadReport::default();

        // Registry tables: file id -> runtime id, per kind.
        let mut file_tables: HashMap<&NamespacedId, &Vec<NamespacedId>> = HashMap::new();
        for table in &self.registries {
            if file_tables.insert(&table.kind, &table.entries).is_some() {
                return Err(LoadError::DuplicateRegistry(table.kind.clone()));
            }
            let mut seen = BTreeSet::new();
            for entry in &table.entries {
                if !seen.insert(entry) {
                    return Err(LoadError::DuplicateRegistryEntry {
                        registry: table.kind.clone(),
                        entry: entry.clone(),
                    });
                }
            }
        }
        let generator_kind = sections::terrain_generator_registry_kind();
        let mut mappings: HashMap<NamespacedId, Vec<u32>> = HashMap::new();
        let mut unknown_registry_tables = BTreeMap::new();
        for table in &self.registries {
            if table.kind == generator_kind {
                continue;
            }
            match registries.iter_mut().find(|(kind, _)| *kind == table.kind) {
                Some((_, registry)) => {
                    let mapping = table
                        .entries
                        .iter()
                        .map(|identifier| match registry.raw_id_of(identifier) {
                            Some(raw) => raw,
                            None => {
                                report
                                    .missing_content
                                    .push((table.kind.clone(), identifier.clone()));
                                registry.register_missing_raw(identifier.clone())
                            }
                        })
                        .collect();
                    mappings.insert(table.kind.clone(), mapping);
                }
                None => {
                    report.unknown_registry_kinds.push(table.kind.clone());
                    unknown_registry_tables.insert(table.kind.clone(), table.entries.clone());
                }
            }
        }

        // Terrain generators, shared by every level: in the order of the file's table, so that a saved world is the file it was read from. A name that is the
        // instance of a recipe of the world is made by the recipe, and a recipe the file's table does not list is made after the others.
        if let Some(recipe) = self
            .recipes
            .iter()
            .find(|recipe| generator_registry.runtime_id(&recipe.instance).is_some())
        {
            return Err(LoadError::RecipeShadowsGenerator(recipe.instance.clone()));
        }
        let generator_file_entries: &[NamespacedId] = file_tables
            .get(&generator_kind)
            .map_or(&[][..], |entries| &entries[..]);
        let mut generator_in_the_table = |identifier: &NamespacedId| {
            generator_for(
                identifier,
                &self.recipes,
                &families,
                &mut generator_registry,
                &mut report,
            )
        };
        let generator_mapping: Vec<GeneratorId> = generator_file_entries
            .iter()
            .map(&mut generator_in_the_table)
            .collect();
        for recipe in &self.recipes {
            generator_in_the_table(&recipe.instance);
        }
        let available = |identifier: &NamespacedId,
                         registry: &Registry<Arc<dyn TerrainGenerator>>| {
            registry
                .runtime_id(identifier)
                .filter(|id| registry.entry(*id).is_some_and(|entry| !entry.is_missing()))
        };

        // Each level's terrain; its bricks wait until the channels are known.
        let level_records: Vec<LevelToLoad> = match self.levels {
            ParsedLevels::Listed(records) => records
                .into_iter()
                .map(|record| LevelToLoad {
                    id: record.id,
                    generators: Some(record.generators),
                    bricks: record.bricks,
                })
                .collect(),
            ParsedLevels::Legacy { generators, bricks } => vec![LevelToLoad {
                id: legacy_level,
                generators,
                bricks,
            }],
        };

        let mut levels = Vec::with_capacity(level_records.len());
        for LevelToLoad {
            id,
            generators,
            bricks,
        } in level_records
        {
            let preferred_default = generators.as_ref().map_or_else(
                || fallback_default_generator.clone(),
                |record| record.default_generator.clone(),
            );
            let default_generator = match available(&preferred_default, &generator_registry) {
                Some(generator) => generator,
                None => {
                    report
                        .unavailable_default_generators
                        .push((id.clone(), preferred_default.clone()));
                    available(&fallback_default_generator, &generator_registry).ok_or_else(
                        || {
                            WorldTerrainError::GeneratorUnavailable(
                                fallback_default_generator.clone(),
                            )
                        },
                    )?
                }
            };
            let cube_level = generators
                .as_ref()
                .map_or(assignment_cube_level, |record| record.assignment_cube_level);
            let mut terrain =
                WorldTerrain::new(generator_registry.clone(), default_generator, cube_level)?;
            if let Some(record) = &generators {
                for (cube, file_id) in &record.leaves {
                    let generator = match file_id {
                        None => None,
                        Some(file_id) => Some(
                            *generator_mapping
                                .get(*file_id as usize)
                                .ok_or(TranslationError::GeneratorOutsideTable(*file_id))?,
                        ),
                    };
                    terrain.set_assignment(*cube, generator);
                }
            }
            levels.push((id, terrain, preferred_default, bricks));
        }

        // Channels: the game's first, then any only the file knows.
        for channel in &game_channels {
            if let ChannelValueKind::Content { registry } = &channel.value_kind
                && !registries.iter().any(|(kind, _)| kind == registry)
            {
                return Err(LoadError::RegistryNotSupplied {
                    channel: channel.identifier.clone(),
                    registry: registry.clone(),
                });
            }
        }
        let mut file_channel_index: HashMap<&NamespacedId, usize> = HashMap::new();
        for (index, record) in self.channels.iter().enumerate() {
            if file_channel_index
                .insert(&record.identifier, index)
                .is_some()
            {
                return Err(LoadError::DuplicateChannel(record.identifier.clone()));
            }
        }
        let translate_default = |record: &ChannelRecord| -> Result<u32, LoadError> {
            let ChannelValueKind::Content { registry } = &record.value_kind else {
                return Ok(record.default_value);
            };
            let table = file_tables.get(registry).ok_or_else(|| {
                TranslationError::ChannelRegistryNotInSource {
                    channel: record.identifier.clone(),
                    registry: registry.clone(),
                }
            })?;
            match mappings.get(registry) {
                Some(mapping) => mapping
                    .get(record.default_value as usize)
                    .copied()
                    .ok_or_else(|| {
                        TranslationError::ValueOutsideRegistry {
                            channel: record.identifier.clone(),
                            registry: registry.clone(),
                            value: record.default_value,
                            entries: table.len(),
                        }
                        .into()
                    }),
                None => Ok(record.default_value),
            }
        };
        let mut definitions = game_channels.clone();
        for definition in &game_channels {
            if let Some(&index) = file_channel_index.get(&definition.identifier) {
                let record = &self.channels[index];
                if record.value_kind != definition.value_kind {
                    return Err(LoadError::ChannelKindMismatch {
                        channel: definition.identifier.clone(),
                    });
                }
                if translate_default(record)? != definition.default_value {
                    report
                        .changed_channel_defaults
                        .push(definition.identifier.clone());
                }
            }
        }
        for record in &self.channels {
            if !game_channels
                .iter()
                .any(|channel| channel.identifier == record.identifier)
            {
                report.extra_channels.push(record.identifier.clone());
                definitions.push(ChannelDefinition {
                    identifier: record.identifier.clone(),
                    default_value: translate_default(record)?,
                    value_kind: record.value_kind.clone(),
                });
            }
        }
        let layout = Arc::new(GridLayout::new(definitions)?);
        let translator = SourceTranslator::new(
            Arc::clone(&layout),
            &self.channels,
            &file_tables,
            mappings,
            generator_mapping,
        )?;

        let levels = levels
            .into_iter()
            .map(|(id, terrain, preferred_default_generator, bricks)| {
                let mut overrides = Grid::new(Arc::clone(&layout));
                for (coordinate, brick) in bricks {
                    overrides
                        .insert_brick(coordinate, Arc::new(translator.translate_brick(brick)?))
                        .expect("the translated brick has one storage per layout channel");
                }
                Ok((
                    id,
                    LevelData {
                        terrain,
                        overrides,
                        preferred_default_generator,
                    },
                ))
            })
            .collect::<Result<Vec<_>, LoadError>>()?;

        // Every ship the file lists starts in its file: the server brings in those that are wanted.
        let level_index = |name: &NamespacedId| {
            levels
                .iter()
                .position(|(id, _)| id == name)
                .map(|position| LevelIndex::new(position as u32))
        };
        let grids = match self.grids {
            None => GridStore::new(),
            Some(record) => {
                let mut parked = Vec::with_capacity(record.ships.len());
                for ship in record.ships {
                    let level =
                        level_index(&ship.level).ok_or_else(|| LoadError::ShipInUnknownLevel {
                            ship: ship.id,
                            level: ship.level.clone(),
                        })?;
                    parked.push((
                        ship.id,
                        ParkedGrid {
                            level,
                            pose: ship.pose,
                            bounds: ship.bounds,
                            extent: ship.extent,
                            file: ShipFileName::new(ship.id, ship.serial),
                            checksum: ship.checksum,
                            waits_for_those_aboard: ship.waits_for_those_aboard,
                            has_terrain: ship.has_terrain,
                            on_a_rail: ship.on_a_rail,
                        },
                    ));
                }
                GridStore::from_saved(
                    record.next,
                    record.next_serial,
                    parked,
                    record.tombstones,
                    record.couplings,
                    record.immobilized,
                )
            }
        };
        // What the file puts in the frame of a ship it does not list is put where it was in the world: not in a frame that is not there.
        let mut entities = self.entities;
        let stranded: Vec<(EntityId, EntityPose)> = entities
            .iter()
            .filter(|entity| {
                entity.pose.grid.root_level().is_none() && !grids.knows(entity.pose.grid)
            })
            .map(|entity| {
                let place =
                    self.entity_fallbacks
                        .get(&entity.id)
                        .copied()
                        .unwrap_or(EntityPose::new(
                            GridId::MAIN,
                            entity.pose.position,
                            entity.pose.orientation,
                        ));
                (entity.id, place)
            })
            .collect();
        for (id, place) in stranded {
            entities
                .set_pose(id, place)
                .expect("an entity that is in the store can be moved in it");
        }
        // (That is a change to the entities that nobody was told of.)
        let _ = entities.take_changed();

        report.opaque_sections = self
            .opaque_sections
            .iter()
            .map(|s| s.identifier.clone())
            .collect();
        let times = match self.time_offsets {
            None => WorldTimes::starting_at(self.clock),
            Some((elapsed_ahead, sky_ahead, _)) => {
                let elapsed = self.clock.saturating_add_signed(elapsed_ahead);
                WorldTimes {
                    play: self.clock,
                    elapsed,
                    sky_date: clamped(i128::from(elapsed) + i128::from(sky_ahead)),
                }
            }
        };
        let world = WorldData {
            world_seed: self.header.world_seed,
            levels,
            unknown_registry_tables,
            opaque_sections: self.opaque_sections,
            entities,
            grids,
            clock: times.play,
            elapsed_time: times.elapsed,
            sky_date: times.sky_date,
            sky_set_back_at: self.time_offsets.map_or(0, |(.., set_back_at)| set_back_at),
            remembered_calendar: self.sky_calendar,
            recipes: self.recipes,
            // (Until its private file is opened, a world with materials makes none.)
            secrets: Secrets::from_world_file(self.secret_fingerprints),
            placed: PlacedMaterials::default(),
            far_file_maker: HeldFarFileMaker::default(),
        };
        Ok((world, report, translator))
    }
}
