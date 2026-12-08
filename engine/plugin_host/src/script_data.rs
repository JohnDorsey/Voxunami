//! What a script can read of the game: the things it can hold (players, ships, planets, levels), the attributes they have,
//! and who may read them (`docs/specs/scripting-data-review.md`).
//!
//! **Each plugin declares what it shows**, as it declares its commands ([`crate::Registrar::script_attribute`]): the kind of
//! thing, the name, who may read it, one line about it and how to read it. The engine declares what the world itself holds
//! (the grids that are ships and planets, the levels, who is connected); two declarations of one name stop the server from
//! starting. Reading never changes anything: no read makes terrain or brings a ship out of its file.
//!
//! Positions say what they are measured in. A thing has `position_in_level`; what is on or in something else also has
//! `position_in_planet` and `position_in_ship` (the owner, 2026-12-02), and more of the kind will come with what holds
//! planets (stars, galaxies).

use protocol::{ClientId, PlayerKey};
use server::ServerWorld;
use voxel_space::{BRICK_EDGE_LENGTH, GridId, GridPose, LevelIndex, Orientation, WorldPosition};
use world_storage::{MovingGrid, PilotLogout, WorldData};

/// A kind of thing a script can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// The server itself, `server`: there is one.
    Server,
    Player,
    Ship,
    /// A grid whose terrain a generator makes.
    Planet,
    Level,
}

impl Subject {
    /// The name of the type a script sees.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Server => "Server",
            Self::Player => "Player",
            Self::Ship => "Ship",
            Self::Planet => "Planet",
            Self::Level => "Level",
        }
    }

    /// The word for one in a message.
    pub fn noun(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Player => "player",
            Self::Ship => "ship",
            Self::Planet => "planet",
            Self::Level => "level",
        }
    }
}

/// One thing of the game, named by what stays the same: a player's key, a grid's id, a level's index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Thing {
    Server,
    Player(PlayerKey),
    /// The console, which code sees as the player `CONSOLE_PLAYER`: it is in no place and has no key.
    Console,
    /// A command block with no owner, which code sees as the player `OWNERLESS_BLOCK_PLAYER`.
    OwnerlessBlock,
    Ship(GridId),
    Planet(GridId),
    Level(LevelIndex),
}

impl Thing {
    pub fn subject(self) -> Subject {
        match self {
            Self::Server => Subject::Server,
            Self::Player(_) | Self::Console | Self::OwnerlessBlock => Subject::Player,
            Self::Ship(_) => Subject::Ship,
            Self::Planet(_) => Subject::Planet,
            Self::Level(_) => Subject::Level,
        }
    }
}

/// What an attribute gives.
#[derive(Clone, Debug, PartialEq)]
pub enum Datum {
    None,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    List(Vec<Datum>),
    Tuple(Vec<Datum>),
    /// A place, in whatever the attribute's name says it is measured in. A script gets an object with `.x`, `.y` and `.z`
    /// in voxels, which has no arithmetic.
    Position(WorldPosition),
    /// The voxel a place is in, as three whole numbers.
    Voxel(WorldPosition),
    /// Voxels a second, along the world's axes.
    Velocity([f64; 3]),
    /// Radians a second, round the world's axes.
    Spin([f64; 3]),
    /// Another thing, which the script can read in its turn.
    Thing(Thing),
}

/// Who may read an attribute of a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    ByAnyone,
    /// The thing itself (a player reading their own, whoever is aboard a ship reading it), and whoever may observe other
    /// players (`engine:script.observe_other_players`).
    ByThoseItConcerns,
}

/// An attribute as a plugin declares it.
#[derive(Clone, Copy, Debug)]
pub struct ScriptAttribute {
    pub(crate) subject: Subject,
    pub(crate) name: &'static str,
    pub(crate) summary: &'static str,
    pub(crate) seen: Seen,
}

impl ScriptAttribute {
    /// An attribute of the things of a kind, with the line that says what it is. It is read by those it concerns unless
    /// said otherwise: what is open to anyone is said ([`ScriptAttribute::seen_by_anyone`]).
    pub fn new(subject: Subject, name: &'static str, summary: &'static str) -> Self {
        Self {
            subject,
            name,
            summary,
            seen: Seen::ByThoseItConcerns,
        }
    }

    pub fn seen_by_anyone(mut self) -> Self {
        self.seen = Seen::ByAnyone;
        self
    }

    pub fn subject(&self) -> Subject {
        self.subject
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn summary(&self) -> &'static str {
        self.summary
    }

    pub fn seen(&self) -> Seen {
        self.seen
    }
}

/// What a reader is given: the world, and who is reading.
pub struct Reading<'a> {
    pub(crate) world: &'a ServerWorld,
    pub(crate) me: Option<PlayerKey>,
    pub(crate) observes: bool,
}

impl std::fmt::Debug for Reading<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Reading")
            .field("me", &self.me)
            .field("observes", &self.observes)
            .finish_non_exhaustive()
    }
}

impl<'a> Reading<'a> {
    pub fn world(&self) -> &'a ServerWorld {
        self.world
    }

    /// The player reading; `None` for the console.
    pub fn me(&self) -> Option<PlayerKey> {
        self.me
    }

    /// Whether the reader may observe other players: what a list of things keeps back from one who may not.
    pub fn may_observe_other_players(&self) -> bool {
        self.observes
    }

    /// The connection of the player of a key, if they are here.
    pub fn client_of(&self, key: PlayerKey) -> Option<ClientId> {
        self.world
            .clients()
            .find(|&client| self.world.player_key(client) == Some(key))
    }

    /// Who is connected, in the order the world has them.
    pub fn connected_players(&self) -> Vec<PlayerKey> {
        self.world
            .clients()
            .filter_map(|client| self.world.player_key(client))
            .collect()
    }

    /// The ship the reader is aboard, if they are aboard one.
    pub fn my_ship(&self) -> Option<GridId> {
        let frame = frame_of_client(self.world, self.client_of(self.me?)?)?;
        is_ship(self.world.data(), frame).then_some(frame)
    }

    /// Whether a thing is the reader's own business: themselves, or the ship they are aboard.
    pub(crate) fn concerns(&self, thing: Thing) -> bool {
        match thing {
            Thing::Player(key) => self.me == Some(key),
            Thing::Ship(ship) => self.my_ship() == Some(ship),
            Thing::Server
            | Thing::Planet(_)
            | Thing::Level(_)
            | Thing::Console
            | Thing::OwnerlessBlock => false,
        }
    }
}

/// How an attribute is read. The error is why it cannot be read now (`that ship is put away in a file`).
pub(crate) type Reader = Box<dyn Fn(&Reading<'_>, Thing) -> Result<Datum, String> + Send + Sync>;

/// The grid a player's entity is in: a level's root grid, or a ship or planet they are aboard.
fn frame_of_client(world: &ServerWorld, client: ClientId) -> Option<GridId> {
    let entity = world.entities().get(world.client_focus(client)?)?;
    Some(entity.pose.grid)
}

/// Whether a grid is a planet: a generator makes its terrain.
pub fn is_planet(world: &WorldData, grid: GridId) -> bool {
    let grids = world.grids();
    grids.get(grid).is_some_and(|grid| grid.terrain.is_some())
        || grids
            .get_parked(grid)
            .is_some_and(|parked| parked.has_terrain)
}

/// Whether a grid is a ship: a grid of the world that is no level's terrain and no planet, in memory or in a file.
pub fn is_ship(world: &WorldData, grid: GridId) -> bool {
    grid.root_level().is_none() && world.grids().knows(grid) && !is_planet(world, grid)
}

/// What a ship or planet is called by its number, as the commands say it.
pub fn grid_number(grid: GridId) -> i64 {
    i64::try_from(grid.get().saturating_sub(GridId::FIRST_ALLOCATED)).unwrap_or(i64::MAX)
}

/// The planet a place belongs to: `frame` itself if it is a planet (what stands on it), and otherwise the planet whose
/// sphere holds the place, on a rail or not ([`ServerWorld::planet_near`]), with `carried_by` what carried it so far.
pub fn planet_around(
    world: &ServerWorld,
    level: LevelIndex,
    position: WorldPosition,
    frame: GridId,
    carried_by: Option<GridId>,
) -> Option<GridId> {
    if is_planet(world.data(), frame) {
        return Some(frame);
    }
    world.planet_near(level, position, carried_by)
}

/// A place of a level in the own coordinates of a grid of it, which turn and move with the grid.
pub fn position_in_grid(
    world: &WorldData,
    grid: GridId,
    position: WorldPosition,
) -> Option<WorldPosition> {
    let (_, pose) = world.grids().frame_of(grid)?;
    let (local, _) = pose.place_in_grid(position, Orientation::IDENTITY)?;
    Some(local)
}

/// How fast something goes against a grid, in the grid's own axes, which turn with it: its speed in the level less the
/// speed the grid gives the place it is at ([`world_storage::MovingGrid::velocity_at`]). `None` for a grid that is not in
/// memory.
pub fn velocity_in_grid(
    world: &WorldData,
    grid: GridId,
    position_in_level: WorldPosition,
    velocity_in_level: [f64; 3],
) -> Option<[f64; 3]> {
    let grid = world.grids().get(grid)?;
    let carried = grid.velocity_at(position_in_level);
    let against = [0, 1, 2].map(|axis| velocity_in_level[axis] - carried[axis]);
    Some(grid.pose.direction_to_local(against))
}

/// The three whole numbers of the voxel a position is in; `None` where they are more than a script's whole numbers hold.
pub(crate) fn voxel_of(position: WorldPosition) -> Option<[i64; 3]> {
    let (brick, offset) = (position.brick(), position.offset());
    let edge = BRICK_EDGE_LENGTH as i128;
    let along = |brick: i128, offset: f64| {
        let voxel = brick
            .checked_mul(edge)?
            .checked_add(offset.floor() as i128)?;
        i64::try_from(voxel).ok()
    };
    Some([
        along(brick.x(), offset[0])?,
        along(brick.y(), offset[1])?,
        along(brick.z(), offset[2])?,
    ])
}

// --- what the engine itself shows ---

/// A grid as it is held: in memory, or only what is known of one in a file.
enum Held<'a> {
    InMemory(&'a MovingGrid),
    InAFile(LevelIndex, GridPose),
}

fn held(world: &WorldData, grid: GridId) -> Option<Held<'_>> {
    if let Some(grid) = world.grids().get(grid) {
        return Some(Held::InMemory(grid));
    }
    let parked = world.grids().get_parked(grid)?;
    Some(Held::InAFile(parked.level, parked.pose))
}

fn grid_of(thing: Thing) -> GridId {
    match thing {
        Thing::Ship(grid) | Thing::Planet(grid) => grid,
        Thing::Server
        | Thing::Player(_)
        | Thing::Console
        | Thing::OwnerlessBlock
        | Thing::Level(_) => {
            unreachable!("declared for ships and planets")
        }
    }
}

/// The level and the place of a ship or planet: the middle of its mass, or where it was put away.
fn whereabouts(world: &WorldData, grid: GridId) -> Result<(LevelIndex, WorldPosition), String> {
    match held(world, grid) {
        Some(Held::InMemory(grid)) => Ok((grid.level, grid.middle().unwrap_or(grid.pose.position))),
        Some(Held::InAFile(level, pose)) => Ok((level, pose.position)),
        None => Err("that is not there any more".to_owned()),
    }
}

/// A grid that is in memory; one in a file has only its number, its level and its position to read.
fn in_memory<'a>(reading: &Reading<'a>, thing: Thing) -> Result<&'a MovingGrid, String> {
    let noun = thing.subject().noun();
    match held(reading.world.data(), grid_of(thing)) {
        Some(Held::InMemory(grid)) => Ok(grid),
        Some(Held::InAFile(..)) => Err(format!(
            "that {noun} is put away in a file: only its number, level and position can be read"
        )),
        None => Err(format!("that {noun} is not there any more")),
    }
}

/// The planet a ship is on or near, if any.
fn planet_of_ship(reading: &Reading<'_>, ship: GridId) -> Result<Option<GridId>, String> {
    let (level, position) = whereabouts(reading.world.data(), ship)?;
    Ok(planet_around(
        reading.world,
        level,
        position,
        ship,
        reading.world.carrier_of(ship),
    ))
}

/// Who is connected and has their body in a frame.
fn players_in(world: &ServerWorld, frame: impl Fn(GridId) -> bool) -> Vec<PlayerKey> {
    world
        .clients()
        .filter(|&client| frame_of_client(world, client).is_some_and(&frame))
        .filter_map(|client| world.player_key(client))
        .collect()
}

/// The level a grid is in: its own for a level's root grid.
fn level_of_frame(world: &WorldData, frame: GridId) -> Option<LevelIndex> {
    frame
        .root_level()
        .or_else(|| Some(world.grids().frame_of(frame)?.0))
}

/// Every grid of a level that is a planet (or, with `planets` false, a ship), in memory or in a file, in order of number.
pub(crate) fn grids_of(world: &WorldData, level: Option<LevelIndex>, planets: bool) -> Vec<GridId> {
    let grids = world.grids();
    let mut found: Vec<GridId> = grids
        .iter()
        .map(|(id, grid)| (id, grid.level))
        .chain(grids.parked().map(|(id, parked)| (id, parked.level)))
        .filter(|&(id, of)| {
            level.is_none_or(|level| level == of) && is_planet(world, id) == planets
        })
        .map(|(id, _)| id)
        .collect();
    found.sort();
    found
}

/// The generator that makes a planet's terrain, which is what it is called.
pub(crate) fn planet_name(world: &WorldData, planet: GridId) -> Option<String> {
    let grid = world.grids().get(planet)?;
    let terrain = grid.terrain?;
    let level = world.level(grid.level)?;
    let entry = level.terrain.generators().entry(terrain.generator)?;
    Some(entry.identifier().to_string())
}

type Declared = (ScriptAttribute, Reader);

fn declare(
    subject: Subject,
    name: &'static str,
    summary: &'static str,
    seen: Seen,
    read: impl Fn(&Reading<'_>, Thing) -> Result<Datum, String> + Send + Sync + 'static,
) -> Declared {
    let attribute = ScriptAttribute {
        subject,
        name,
        summary,
        seen,
    };
    (attribute, Box::new(read))
}

/// The attributes the engine declares for itself: what the world holds, whoever's plugins it runs.
pub(crate) fn engine_attributes() -> Vec<Declared> {
    use Seen::{ByAnyone, ByThoseItConcerns as Concerned};
    use Subject::{Level, Planet, Player, Server, Ship};
    let mut declared = vec![
        declare(
            Server,
            "ticks",
            "the world's clock, in ticks",
            ByAnyone,
            |reading, _| {
                Ok(Datum::Integer(
                    i64::try_from(reading.world.world_tick()).unwrap_or(i64::MAX),
                ))
            },
        ),
        declare(
            Player,
            "key",
            "who they are, 64 hexadecimal digits",
            ByAnyone,
            |_, thing| {
                let Thing::Player(key) = thing else {
                    unreachable!("declared for players");
                };
                Ok(Datum::Text(key.to_string()))
            },
        ),
        declare(
            Player,
            "nickname",
            "what they are called while they are here",
            ByAnyone,
            |reading, thing| {
                let Thing::Player(key) = thing else {
                    unreachable!("declared for players");
                };
                reading
                    .client_of(key)
                    .and_then(|client| reading.world.nickname(client))
                    .map(|nickname| Datum::Text(nickname.as_str().to_owned()))
                    .ok_or_else(|| "that player is not here".to_owned())
            },
        ),
        // --- ships
        declare(
            Ship,
            "number",
            "the number the commands say it by",
            ByAnyone,
            |_, thing| Ok(Datum::Integer(grid_number(grid_of(thing)))),
        ),
        declare(
            Ship,
            "loaded",
            "whether it is in memory, and not put away in a file",
            Concerned,
            |reading, thing| {
                Ok(Datum::Boolean(
                    reading.world.data().grids().get(grid_of(thing)).is_some(),
                ))
            },
        ),
        declare(Ship, "mass", "in kilograms", Concerned, |reading, thing| {
            Ok(Datum::Float(in_memory(reading, thing)?.mass))
        }),
        declare(
            Ship,
            "held",
            "whether it is held where it is",
            Concerned,
            |reading, thing| Ok(Datum::Boolean(in_memory(reading, thing)?.held)),
        ),
        declare(
            Ship,
            "vanishes",
            "whether it is put away with its pilot when they leave",
            Concerned,
            |reading, thing| {
                Ok(Datum::Boolean(
                    in_memory(reading, thing)?.on_pilot_logout == PilotLogout::Vanish,
                ))
            },
        ),
        declare(
            Ship,
            "players",
            "who is aboard",
            Concerned,
            |reading, thing| {
                let ship = grid_of(thing);
                let aboard = players_in(reading.world, |frame| frame == ship);
                Ok(Datum::List(
                    aboard
                        .into_iter()
                        .map(|key| Datum::Thing(Thing::Player(key)))
                        .collect(),
                ))
            },
        ),
        declare(
            Ship,
            "coupled",
            "the ships joined to it",
            Concerned,
            |reading, thing| {
                let ship = grid_of(thing);
                let others = reading
                    .world
                    .coupled_ships()
                    .iter()
                    .filter_map(|&(first, second)| {
                        (first == ship)
                            .then_some(second)
                            .or_else(|| (second == ship).then_some(first))
                    });
                Ok(Datum::List(
                    others
                        .map(|other| Datum::Thing(Thing::Ship(other)))
                        .collect(),
                ))
            },
        ),
        declare(
            Ship,
            "planet",
            "the planet it is on or near, or None",
            Concerned,
            |reading, thing| {
                Ok(planet_of_ship(reading, grid_of(thing))?
                    .map_or(Datum::None, |planet| Datum::Thing(Thing::Planet(planet))))
            },
        ),
        declare(
            Ship,
            "position_in_planet",
            "its place in the planet's own coordinates, or None",
            Concerned,
            |reading, thing| {
                let ship = grid_of(thing);
                let Some(planet) = planet_of_ship(reading, ship)? else {
                    return Ok(Datum::None);
                };
                let (_, position) = whereabouts(reading.world.data(), ship)?;
                Ok(position_in_grid(reading.world.data(), planet, position)
                    .map_or(Datum::None, Datum::Position))
            },
        ),
        declare(
            Ship,
            "velocity_in_planet",
            "how fast it goes against the planet, in the planet's own axes, or None",
            Concerned,
            |reading, thing| {
                let ship = grid_of(thing);
                let Some(planet) = planet_of_ship(reading, ship)? else {
                    return Ok(Datum::None);
                };
                let moving = in_memory(reading, thing)?;
                let (_, position) = whereabouts(reading.world.data(), ship)?;
                Ok(velocity_in_grid(
                    reading.world.data(),
                    planet,
                    position,
                    moving.linear_velocity,
                )
                .map_or(Datum::None, Datum::Velocity))
            },
        ),
        // --- planets
        declare(
            Planet,
            "number",
            "the number the commands say it by",
            ByAnyone,
            |_, thing| Ok(Datum::Integer(grid_number(grid_of(thing)))),
        ),
        declare(
            Planet,
            "name",
            "the generator that makes its terrain",
            ByAnyone,
            |reading, thing| {
                in_memory(reading, thing)?;
                planet_name(reading.world.data(), grid_of(thing))
                    .map(Datum::Text)
                    .ok_or_else(|| "the generator of that planet is not known".to_owned())
            },
        ),
        declare(
            Planet,
            "ships",
            "the ships on or near it (all of them for who may observe other players, else the reader's own)",
            ByAnyone,
            |reading, thing| {
                let planet = grid_of(thing);
                let (level, _) = whereabouts(reading.world.data(), planet)?;
                let mine = reading.my_ship();
                let ships = grids_of(reading.world.data(), Some(level), false)
                    .into_iter()
                    .filter(|&ship| reading.observes || mine == Some(ship))
                    .filter(|&ship| planet_of_ship(reading, ship).ok().flatten() == Some(planet));
                Ok(Datum::List(
                    ships.map(|ship| Datum::Thing(Thing::Ship(ship))).collect(),
                ))
            },
        ),
        // --- levels
        declare(
            Level,
            "name",
            "its identifier",
            ByAnyone,
            |reading, thing| {
                let Thing::Level(level) = thing else {
                    unreachable!("declared for levels");
                };
                reading
                    .world
                    .data()
                    .level_id(level)
                    .map(|id| Datum::Text(id.to_string()))
                    .ok_or_else(|| "that level is not there".to_owned())
            },
        ),
        declare(
            Level,
            "planets",
            "the planets in it",
            ByAnyone,
            |reading, thing| {
                let Thing::Level(level) = thing else {
                    unreachable!("declared for levels");
                };
                let planets = grids_of(reading.world.data(), Some(level), true);
                Ok(Datum::List(
                    planets
                        .into_iter()
                        .map(|planet| Datum::Thing(Thing::Planet(planet)))
                        .collect(),
                ))
            },
        ),
        declare(
            Level,
            "ships",
            "the ships in it (all of them for who may observe other players, else the reader's own)",
            ByAnyone,
            |reading, thing| {
                let Thing::Level(level) = thing else {
                    unreachable!("declared for levels");
                };
                let mine = reading.my_ship();
                let ships = grids_of(reading.world.data(), Some(level), false)
                    .into_iter()
                    .filter(|&ship| reading.observes || mine == Some(ship));
                Ok(Datum::List(
                    ships.map(|ship| Datum::Thing(Thing::Ship(ship))).collect(),
                ))
            },
        ),
        declare(
            Level,
            "players",
            "who is in it (all of them for who may observe other players, else the reader)",
            ByAnyone,
            |reading, thing| {
                let Thing::Level(level) = thing else {
                    unreachable!("declared for levels");
                };
                let world = reading.world;
                let there = players_in(world, |frame| {
                    level_of_frame(world.data(), frame) == Some(level)
                });
                let seen = there
                    .into_iter()
                    .filter(|&key| reading.observes || reading.me == Some(key));
                Ok(Datum::List(
                    seen.map(|key| Datum::Thing(Thing::Player(key))).collect(),
                ))
            },
        ),
    ];
    // what ships and planets share, read the same way: a planet's are open to anyone, a ship's to those it concerns
    for (subject, seen) in [(Ship, Concerned), (Planet, ByAnyone)] {
        declared.extend([
            declare(
                subject,
                "level",
                "the level it is in",
                seen,
                |reading, thing| {
                    let (level, _) = whereabouts(reading.world.data(), grid_of(thing))?;
                    Ok(Datum::Thing(Thing::Level(level)))
                },
            ),
            declare(
                subject,
                "position_in_level",
                "the middle of its mass in the level",
                seen,
                |reading, thing| {
                    Ok(Datum::Position(
                        whereabouts(reading.world.data(), grid_of(thing))?.1,
                    ))
                },
            ),
            declare(
                subject,
                "voxel_in_level",
                "the voxel that middle is in",
                seen,
                |reading, thing| {
                    Ok(Datum::Voxel(
                        whereabouts(reading.world.data(), grid_of(thing))?.1,
                    ))
                },
            ),
            declare(
                subject,
                "velocity_in_level",
                "voxels a second, along the level's axes",
                seen,
                |reading, thing| Ok(Datum::Velocity(in_memory(reading, thing)?.linear_velocity)),
            ),
            declare(
                subject,
                "spin",
                "radians a second",
                seen,
                |reading, thing| Ok(Datum::Spin(in_memory(reading, thing)?.angular_velocity)),
            ),
        ]);
    }
    declared
}
