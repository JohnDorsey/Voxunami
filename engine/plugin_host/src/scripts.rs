//! Code on the server: who owns a session, what a script reads of the server, the commands it finds as functions, and how
//! it runs (scripting-spec.md section 9 and `scripting-data-review.md`).
//!
//! This is the engine's part of what a script sees: the players who are connected, the clock, and the script's own player.
//! What a game's plugins show (positions, ships) comes later, declared by the plugins. Running a command that code calls
//! needs the whole host, so that is in `host`; what is here is lent to it for the run ([`Loan`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use line_language::CommandValue;
use protocol::{ClientId, PlayerKey};
use rand_core::{OsRng, RngCore};
use script_host::{
    ErrorKind, FailureKind, KeptSession, KeptValue, ObjectId, Returned, RunSettings, ScriptCall,
    ScriptClass, ScriptEngine, ScriptError, ScriptLimits, ScriptObject, ScriptSession, ScriptValue,
    ScriptWorld,
};
use server::ServerWorld;
use voxel_space::{GridId, LevelIndex};
use world_storage::Section;

use crate::command::{CommandClass, CommandId, CommandNode, DefaultAccess};
use crate::registry::Registry;
use crate::script_data::{
    Datum, Reading, Seen, Subject, Thing, grid_number, grids_of, is_planet, is_ship, planet_name,
    voxel_of,
};
use crate::script_functions;
use crate::script_saves::{self, SavedScripts};
use crate::script_screens;
use crate::script_sharing;
use crate::shared_functions::SharedFunctions;
use crate::shared_variables::SharedVariables;

/// Whose variables a script has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owner {
    Console,
    Player(PlayerKey),
}

/// The permission to run code: `>` lines and `{>}` holes. It is for ops until an administrator says otherwise
/// (`scripting-spec.md` S2), and it is in the class of what makes things happen by themselves.
pub(crate) fn run_permission() -> CommandNode {
    CommandNode {
        id: CommandId::new("engine", &["script", "run"]),
        class: Some(CommandClass::Automation),
        runs: true,
        access: DefaultAccess::Ops,
        typed_as: Some("code".into()),
    }
}

/// The permission to read what a script's runner has no part in: other players, and ships they are not aboard. For ops
/// until an administrator says otherwise (`scripting-data-review.md` D3).
pub(crate) fn observe_permission() -> CommandNode {
    CommandNode {
        id: CommandId::new("engine", &["script", "observe_other_players"]),
        class: Some(CommandClass::Read),
        runs: true,
        access: DefaultAccess::Ops,
        typed_as: Some("observe_other_players".into()),
    }
}

/// To create shared variables: of who may run code, everyone, until an administrator says otherwise
/// (`scripting-sharing-review.md` V7). Using one is a matter of its own grants.
pub(crate) fn create_shared_permission() -> CommandNode {
    CommandNode {
        id: CommandId::new("engine", &["script", "create_shared_variables"]),
        class: Some(CommandClass::Automation),
        runs: true,
        access: DefaultAccess::Everyone,
        typed_as: Some("create_shared_variables".into()),
    }
}

/// To create shared functions: of who may run code, everyone, until an administrator says otherwise
/// (`scripting-functions-review.md` F2). Calling one is a matter of its own grants.
pub(crate) fn create_shared_functions_permission() -> CommandNode {
    CommandNode {
        id: CommandId::new("engine", &["script", "create_shared_functions"]),
        class: Some(CommandClass::Automation),
        runs: true,
        access: DefaultAccess::Everyone,
        typed_as: Some("create_shared_functions".into()),
    }
}

/// To put a screen in front of another player (`screens-spec.md` 6): for ops until an administrator says otherwise.
pub(crate) fn show_screens_permission() -> CommandNode {
    CommandNode {
        id: CommandId::new("engine", &["script", "show_screens_to_others"]),
        class: Some(CommandClass::Automation),
        runs: true,
        access: DefaultAccess::Ops,
        typed_as: Some("show_screens_to_others".into()),
    }
}

/// The permissions that are not commands, which the list of what can be granted holds besides the commands.
pub(crate) fn permission_nodes() -> Vec<CommandNode> {
    vec![
        run_permission(),
        observe_permission(),
        create_shared_permission(),
        create_shared_functions_permission(),
        show_screens_permission(),
    ]
}

/// The function a script's `commands` calls to have a command run (`commands.py`).
pub(crate) const RUN_COMMAND_FUNCTION: &str = "_run_command";

/// The function a script's `help()` asks what a handle or an object of three numbers has (`commands.py`).
pub(crate) const DESCRIBE_FUNCTION: &str = "_describe";

/// The function `get_calling_player()` asks who is calling (`commands.py`).
pub(crate) const CALLING_PLAYER_FUNCTION: &str = "_calling_player";

/// The method of a player that says whether they may use a command.
pub(crate) const MAY_METHOD: &str = "may";

/// What `help()` says of that method.
const MAY_LINE: &str =
    "  may(command): whether they may use a command, such as 'tp' or 'ship.push'";

/// What follows a line of `help()` for what the one asking may not read of the thing.
const NEEDS_TO_OBSERVE: &str = " (needs engine:script.observe_other_players)";

/// The ways of finding things that each of `server`'s collections has, as `help()` says them.
const PLAYER_WAYS: &[(&str, &str)] = &[
    ("get_all()", "every player who is connected"),
    ("get_by_nickname(name)", "the player of a nickname"),
    ("get_by_key(key)", "the player of a key"),
];
const SHIP_WAYS: &[(&str, &str)] = &[
    ("get_all()", "every ship"),
    ("get_by_number(number)", "the ship of a number"),
];
const PLANET_WAYS: &[(&str, &str)] = &[
    ("get_all()", "every planet"),
    ("get_by_number(number)", "the planet of a number"),
    (
        "get_by_name(name)",
        "the planet of the generator a name names",
    ),
];
const LEVEL_WAYS: &[(&str, &str)] = &[
    ("get_all()", "every level"),
    ("get_by_name(name)", "the level of a name"),
];

/// The most commands one line of code may call. The step budget does not see what a command costs the server, so this is
/// what bounds it.
pub(crate) const MAXIMUM_COMMANDS_PER_RUN: u32 = 100;

/// The function of the prelude that says what an object of the session is worth in a hole.
const HOLE_VALUE_FUNCTION: &str = "_hole_value";

/// What every session starts with: `commands.py`, and a line for every command and subcommand there is.
pub(crate) fn prelude(nodes: &[CommandNode]) -> Arc<str> {
    let mut source = include_str!("commands.py").replace("\r\n", "\n");
    source.push_str(&include_str!("shared.py").replace("\r\n", "\n"));
    source.push_str(&include_str!("screens.py").replace("\r\n", "\n"));
    for node in nodes.iter().filter(|node| node.typed_as.is_none()) {
        let kind = if node.runs { "_Command" } else { "_Group" };
        // (the names of commands are letters, digits and `_`: they need no escaping)
        source.push_str(&format!(
            "_add_command('{}', {kind})\n",
            node.id.path().join(" ")
        ));
    }
    source.into()
}

const SERVER_ID: ObjectId = ObjectId(1);
const PLAYERS_ID: ObjectId = ObjectId(2);
const SHIPS_ID: ObjectId = ObjectId(3);
const PLANETS_ID: ObjectId = ObjectId(4);
const LEVELS_ID: ObjectId = ObjectId(5);

// the classes a script sees, by number: what tells two classes apart
const SERVER_CLASS: u128 = 1;
const PLAYERS_CLASS: u128 = 2;
const PLAYER_CLASS: u128 = 3;
const SHIPS_CLASS: u128 = 4;
const SHIP_CLASS: u128 = 5;
const PLANETS_CLASS: u128 = 6;
const PLANET_CLASS: u128 = 7;
const LEVELS_CLASS: u128 = 8;
const LEVEL_CLASS: u128 = 9;
const POSITION_CLASS: u128 = 10;
const VELOCITY_CLASS: u128 = 11;
const SPIN_CLASS: u128 = 12;

/// The classes whose handles a script may keep as references, in a saved session and in a shared variable: the things that are
/// somewhere in the game. **Their numbers are in saved worlds** (a reference holds the class it was made of), so none of the
/// numbers above changes. A handle of three numbers (a place, a speed) and the server are not among them.
pub(crate) const REFERENCE_CLASSES: [u128; 4] =
    [PLAYER_CLASS, SHIP_CLASS, PLANET_CLASS, LEVEL_CLASS];

// what the top bits of a handle's id say it stands for (a player's has the highest bit set)
const SHIP_IDS: u128 = 2 << 120;
const PLANET_IDS: u128 = 3 << 120;
const LEVEL_IDS: u128 = 4 << 120;
const NUMBER_IDS: u128 = 5 << 120;
const STAND_IN_IDS: u128 = 6 << 120;
const PLAYER_BIT: u128 = 1 << 127;

// the two players that are no one: the console, and a block with no owner
const CONSOLE_ID: ObjectId = ObjectId(STAND_IN_IDS | 1);
const OWNERLESS_BLOCK_ID: ObjectId = ObjectId(STAND_IN_IDS | 2);

// what they are called, which no real player is (the server leaves these names out when it names players), and which tells
// the two apart: what a handle carries is what makes two handles two
const CONSOLE_NICKNAME: &str = "console";
const OWNERLESS_BLOCK_NICKNAME: &str = "server_block";

/// Whether a handle's id stands for a player, one of the game's or one of the two that are no one.
pub(crate) fn is_a_player(id: ObjectId) -> bool {
    id.0 & PLAYER_BIT != 0 || id == CONSOLE_ID || id == OWNERLESS_BLOCK_ID
}

/// A player's handle is made from their key, so it names the same player whenever it is read, whatever the connection.
fn player_id(key: &PlayerKey) -> ObjectId {
    let mut high = [0; 16];
    high.copy_from_slice(&key.bytes()[..16]);
    ObjectId(u128::from_be_bytes(high) | PLAYER_BIT)
}

fn object(
    class: &str,
    class_id: u128,
    id: ObjectId,
    fixed: Vec<(&str, ScriptValue)>,
) -> ScriptValue {
    ScriptValue::Object(ScriptObject {
        class: ScriptClass::new(class, class_id),
        id,
        // what is carried is what makes two things two: nothing that can change
        fixed: fixed
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    })
}

/// The handle of a thing. What it carries is what names it, which is read without asking.
/// The player an owner is, as a script holds them: the player, or the console's stand-in.
pub(crate) fn owner_handle(owner: Owner, world: &ServerWorld) -> ScriptValue {
    handle(
        match owner {
            Owner::Console => Thing::Console,
            Owner::Player(key) => Thing::Player(key),
        },
        world,
    )
}

/// The player a handle that arrived as data stands for: a player (who need not be here), the console, or a block with no
/// owner. `None` for anything else.
pub(crate) fn player_of_reference(value: &KeptValue) -> Option<Thing> {
    let KeptValue::Reference(reference) = value else {
        return None;
    };
    if reference.class_id != PLAYER_CLASS {
        return None;
    }
    let id = ObjectId(reference.id);
    match id {
        CONSOLE_ID => Some(Thing::Console),
        OWNERLESS_BLOCK_ID => Some(Thing::OwnerlessBlock),
        _ => reference.carries.iter().find_map(|(name, carried)| {
            let KeptValue::Text(key) = carried else {
                return None;
            };
            let key: PlayerKey = key.parse().ok()?;
            (name == "key" && player_id(&key) == id).then_some(Thing::Player(key))
        }),
    }
}

fn handle(thing: Thing, world: &ServerWorld) -> ScriptValue {
    let name = thing.subject().type_name();
    match thing {
        Thing::Server => object(name, SERVER_CLASS, SERVER_ID, Vec::new()),
        Thing::Player(key) => object(
            name,
            PLAYER_CLASS,
            player_id(&key),
            vec![("key", ScriptValue::Text(key.to_string()))],
        ),
        Thing::Console => object(
            name,
            PLAYER_CLASS,
            CONSOLE_ID,
            vec![
                ("key", ScriptValue::None),
                ("nickname", ScriptValue::text(CONSOLE_NICKNAME)),
            ],
        ),
        Thing::OwnerlessBlock => object(
            name,
            PLAYER_CLASS,
            OWNERLESS_BLOCK_ID,
            vec![
                ("key", ScriptValue::None),
                ("nickname", ScriptValue::text(OWNERLESS_BLOCK_NICKNAME)),
            ],
        ),
        Thing::Ship(grid) => object(
            name,
            SHIP_CLASS,
            ObjectId(SHIP_IDS | u128::from(grid.get())),
            vec![("number", ScriptValue::Integer(grid_number(grid)))],
        ),
        Thing::Planet(grid) => object(
            name,
            PLANET_CLASS,
            ObjectId(PLANET_IDS | u128::from(grid.get())),
            vec![("number", ScriptValue::Integer(grid_number(grid)))],
        ),
        Thing::Level(level) => object(
            name,
            LEVEL_CLASS,
            ObjectId(LEVEL_IDS | u128::from(level.get())),
            vec![(
                "name",
                world
                    .data()
                    .level_id(level)
                    .map_or(ScriptValue::None, |id| ScriptValue::Text(id.to_string())),
            )],
        ),
    }
}

/// Three numbers as an object with `.x`, `.y` and `.z`, which has no arithmetic. All of it is carried, so two are equal
/// when their numbers are; its id is made of them.
fn three_numbers(class: &str, class_id: u128, numbers: [f64; 3]) -> ScriptValue {
    // (FNV-1a, so that the id is the same on every machine)
    let mut hash: u128 = 0x6c62272e07bb014262b821756295c58d;
    let bytes = class_id.to_le_bytes().into_iter().chain(
        numbers
            .iter()
            .flat_map(|number| number.to_bits().to_le_bytes()),
    );
    for byte in bytes {
        hash = (hash ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013b);
    }
    let [x, y, z] = numbers.map(ScriptValue::Float);
    object(
        class,
        class_id,
        ObjectId(NUMBER_IDS | (hash >> 8)),
        vec![("x", x), ("y", y), ("z", z)],
    )
}

/// What an attribute gave, as the script holds it. The error: a place too far out for whole numbers.
fn script_datum(datum: &Datum, world: &ServerWorld) -> Result<ScriptValue, String> {
    let all = |items: &[Datum]| {
        items
            .iter()
            .map(|item| script_datum(item, world))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match datum {
        Datum::None => ScriptValue::None,
        Datum::Boolean(value) => ScriptValue::Boolean(*value),
        Datum::Integer(value) => ScriptValue::Integer(*value),
        Datum::Float(value) => ScriptValue::Float(*value),
        Datum::Text(value) => ScriptValue::Text(value.clone()),
        Datum::List(items) => ScriptValue::List(all(items)?),
        Datum::Tuple(items) => ScriptValue::Tuple(all(items)?),
        Datum::Position(position) => {
            three_numbers("Position", POSITION_CLASS, position.in_voxels())
        }
        Datum::Velocity(velocity) => three_numbers("Velocity", VELOCITY_CLASS, *velocity),
        Datum::Spin(spin) => three_numbers("Spin", SPIN_CLASS, *spin),
        Datum::Voxel(position) => {
            let voxel = voxel_of(*position)
                .ok_or_else(|| "that place is too far out for whole numbers".to_owned())?;
            ScriptValue::Tuple(voxel.map(ScriptValue::Integer).to_vec())
        }
        Datum::Thing(thing) => handle(*thing, world),
    })
}

/// Why a script could not be given what it asked for.
pub(crate) enum Unread {
    Error(ScriptError),
    /// It is not the reader's to see without the permission to observe: what it is, for the message.
    NotForYou(String),
}

impl From<ScriptError> for Unread {
    fn from(error: ScriptError) -> Self {
        Self::Error(error)
    }
}

fn not_an_argument() -> ScriptError {
    ScriptError::new(
        ErrorKind::Type,
        "a command takes numbers, truths, texts, lists of these, and players, ships, planets and levels",
    )
}

/// The key of the player a handle stands for, from what the handle carries: the id of a player's handle is made of a part of
/// their key, so a handle whose key and id do not belong together (one that came out of a damaged or invented record) is
/// no one's.
fn player_argument(object: &ScriptObject) -> Result<PlayerKey, ScriptError> {
    object
        .fixed
        .iter()
        .find_map(|(name, value)| match (name.as_str(), value) {
            ("key", ScriptValue::Text(key)) => key.parse::<PlayerKey>().ok(),
            _ => None,
        })
        .filter(|key| player_id(key) == object.id)
        .ok_or_else(not_an_argument)
}

fn missing(message: impl Into<String>) -> ScriptError {
    ScriptError::new(ErrorKind::Missing, message)
}

/// What the server is, to a script that reads it, as one player (or the console) may see it. Running commands is not
/// reading, and is the host's.
pub(crate) struct ServerView<'world> {
    pub world: &'world ServerWorld,
    pub registry: &'world Registry,
    pub me: Option<PlayerKey>,
    /// Whether the reader may observe other players.
    pub observes: bool,
}

impl<'world> ServerView<'world> {
    fn reading(&self) -> Reading<'world> {
        Reading {
            world: self.world,
            me: self.me,
            observes: self.observes,
        }
    }

    /// Who is connected, in the order they joined (client numbers come from a counter, so every machine gives the same
    /// order).
    fn players(&self) -> Vec<PlayerKey> {
        self.world
            .clients()
            .filter_map(|client| self.world.player_key(client))
            .collect()
    }

    /// The thing a handle's id stands for, if it is still there. `None` for the id of an object that stands for no thing
    /// (three numbers).
    pub(crate) fn thing(&self, id: ObjectId) -> Result<Option<Thing>, ScriptError> {
        match id {
            CONSOLE_ID => return Ok(Some(Thing::Console)),
            OWNERLESS_BLOCK_ID => return Ok(Some(Thing::OwnerlessBlock)),
            _ => {}
        }
        if id.0 & PLAYER_BIT != 0 {
            return self
                .players()
                .into_iter()
                .find(|key| player_id(key) == id)
                .map(|key| Some(Thing::Player(key)))
                .ok_or_else(|| missing("that player is not here"));
        }
        let (kind, low) = (id.0 & (0x7f << 120), id.0 as u64);
        let data = self.world.data();
        match kind {
            SHIP_IDS if is_ship(data, GridId::new(low)) => Ok(Some(Thing::Ship(GridId::new(low)))),
            SHIP_IDS => Err(missing("that ship is not there any more")),
            PLANET_IDS if is_planet(data, GridId::new(low)) => {
                Ok(Some(Thing::Planet(GridId::new(low))))
            }
            PLANET_IDS => Err(missing("that planet is not there any more")),
            LEVEL_IDS => Ok(Some(Thing::Level(LevelIndex::new(low as u32)))),
            _ => Ok(None),
        }
    }

    /// As [`ScriptWorld::global`].
    pub(crate) fn global(&self, name: &str) -> Result<Option<ScriptValue>, ScriptError> {
        Ok(match name {
            "server" => Some(handle(Thing::Server, self.world)),
            "CONSOLE_PLAYER" => Some(handle(Thing::Console, self.world)),
            "OWNERLESS_BLOCK_PLAYER" => Some(handle(Thing::OwnerlessBlock, self.world)),
            _ => None,
        })
    }

    /// What a value a script gives a command is to the command: plain data as it is, and a thing of the game as what the
    /// commands call it: a player by their key, a ship or a planet by its number, a level by its name. A thing that is gone
    /// is the `LookupError` it is anywhere else (a player who is away is still who they were).
    pub(crate) fn command_argument(
        &self,
        value: &ScriptValue,
    ) -> Result<CommandValue, ScriptError> {
        match value {
            ScriptValue::List(items) | ScriptValue::Tuple(items) => items
                .iter()
                .map(|item| self.command_argument(item))
                .collect::<Result<Vec<_>, _>>()
                .map(CommandValue::List),
            ScriptValue::Object(object) => self.thing_as_argument(object),
            other => command_value(other).ok_or_else(not_an_argument),
        }
    }

    fn thing_as_argument(&self, object: &ScriptObject) -> Result<CommandValue, ScriptError> {
        if object.id == CONSOLE_ID || object.id == OWNERLESS_BLOCK_ID {
            return Err(ScriptError::new(
                ErrorKind::Type,
                "a command cannot name the console or a block with no owner as a player",
            ));
        }
        if object.id.0 & PLAYER_BIT != 0 {
            return player_argument(object).map(|key| CommandValue::Text(key.to_string()));
        }
        match self.thing(object.id)? {
            Some(Thing::Ship(grid) | Thing::Planet(grid)) => {
                Ok(CommandValue::Integer(grid_number(grid)))
            }
            Some(Thing::Level(level)) => self
                .world
                .data()
                .level_id(level)
                .map(|name| CommandValue::Text(name.to_string()))
                .ok_or_else(|| missing("that level is not there any more")),
            _ => Err(not_an_argument()),
        }
    }

    /// The player a key stands for, or for `None` the console's: what a shared variable's `owner` is when it is made again
    /// from a record, from the key alone (the player need not be here).
    pub(crate) fn owner_from_key(&self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        let owner = match call.arguments.as_slice() {
            [ScriptValue::None] => Owner::Console,
            [ScriptValue::Text(text)] => Owner::Player(text.parse().map_err(|_| {
                ScriptError::new(
                    ErrorKind::Value,
                    format!("'{text}' is not a key: a key is 64 hexadecimal digits"),
                )
            })?),
            _ => {
                return Err(ScriptError::new(
                    ErrorKind::Type,
                    format!("{} takes a key, or None", call.function),
                ));
            }
        };
        Ok(owner_handle(owner, self.world))
    }

    /// The player whose line this is: the player who typed it, or for the console the player that stands for it.
    pub(crate) fn calling_player(&self) -> ScriptValue {
        handle(self.me.map_or(Thing::Console, Thing::Player), self.world)
    }

    /// What is asked of a player that is no one beyond the name and key it carries: that it is not in the world, if a player
    /// has such a thing. What nothing declares is no attribute at all.
    fn stand_in_attribute(&self, thing: Thing, name: &str) -> Result<Option<ScriptValue>, Unread> {
        let noun = match thing {
            Thing::Console => "the console",
            _ => "a block with no owner",
        };
        let declared = self
            .registry
            .script_attributes
            .iter()
            .any(|((of, called), _)| *of == Subject::Player && *called == name);
        if declared {
            return Err(missing(format!("{noun} is not in the world")).into());
        }
        Ok(None)
    }

    /// As [`ScriptWorld::attribute`].
    pub(crate) fn attribute(
        &self,
        id: ObjectId,
        name: &str,
    ) -> Result<Option<ScriptValue>, Unread> {
        if [PLAYERS_ID, SHIPS_ID, PLANETS_ID, LEVELS_ID].contains(&id) {
            return Ok(None);
        }
        let thing = if id == SERVER_ID {
            let collection = |type_name, class, id| Some(object(type_name, class, id, Vec::new()));
            match name {
                "players" => return Ok(collection("Players", PLAYERS_CLASS, PLAYERS_ID)),
                "ships" => return Ok(collection("Ships", SHIPS_CLASS, SHIPS_ID)),
                "planets" => return Ok(collection("Planets", PLANETS_CLASS, PLANETS_ID)),
                "levels" => return Ok(collection("Levels", LEVELS_CLASS, LEVELS_ID)),
                // an object of the script's own prelude, since it has behaviour of its own
                "shared_variables" => {
                    return Ok(Some(ScriptValue::Offered(
                        script_sharing::OFFERED.to_owned(),
                    )));
                }
                "shared_functions" => {
                    return Ok(Some(ScriptValue::Offered(
                        script_functions::OFFERED.to_owned(),
                    )));
                }
                "screens" => {
                    return Ok(Some(ScriptValue::Offered(
                        script_screens::OFFERED.to_owned(),
                    )));
                }
                // anything else of the server is declared like an attribute of any thing
                _ => Thing::Server,
            }
        } else {
            let Some(thing) = self.thing(id)? else {
                return Ok(None);
            };
            thing
        };
        if matches!(thing, Thing::Console | Thing::OwnerlessBlock) {
            return self.stand_in_attribute(thing, name);
        }
        let subject = thing.subject();
        let Some((attribute, read)) = self
            .registry
            .script_attributes
            .iter()
            .find(|((of, called), _)| *of == subject && *called == name)
            .map(|(_, declared)| declared)
        else {
            return Ok(None);
        };
        let reading = self.reading();
        if attribute.seen == Seen::ByThoseItConcerns && !self.observes && !reading.concerns(thing) {
            return Err(Unread::NotForYou(match subject {
                Subject::Server => format!("the server's {name}"),
                Subject::Ship => format!("the {name} of a ship you are not aboard"),
                other => format!("the {name} of another {}", other.noun()),
            }));
        }
        let datum = read(&reading, thing).map_err(missing)?;
        Ok(Some(script_datum(&datum, self.world).map_err(missing)?))
    }

    /// What `help()` prints of a handle, or of an object of three numbers: its attributes in the words they were declared
    /// with, those the reader may not read of that thing marked; a collection's ways of finding; what three numbers are.
    pub(crate) fn describe(&self, value: &ScriptValue) -> Result<Vec<String>, ScriptError> {
        let unknown = || ScriptError::new(ErrorKind::Type, "help() has nothing to say of that");
        let ScriptValue::Object(described) = value else {
            return Err(unknown());
        };
        let ways = |collection: &str, ways: &[(&str, &str)]| {
            std::iter::once(format!("server.{collection} has:"))
                .chain(ways.iter().map(|(way, does)| format!("  {way}: {does}")))
                .collect::<Vec<_>>()
        };
        let numbers = |what: &str, unit: &str| {
            vec![format!(
                "a {what}: .x .y .z in {unit}; it has no arithmetic"
            )]
        };
        Ok(match described.class.id {
            SERVER_CLASS => {
                let mut lines = vec!["server has:".to_owned()];
                for (collection, what) in [
                    ("players", "the players who are connected"),
                    ("ships", "the ships"),
                    ("planets", "the planets"),
                    ("levels", "the levels"),
                    (
                        "shared_variables",
                        "variables the server keeps for scripts to share",
                    ),
                    (
                        "shared_functions",
                        "functions the server keeps for scripts to share",
                    ),
                    ("screens", "screens a script shows a player"),
                ] {
                    lines.push(format!("  {collection}: {what}: help(server.{collection})"));
                }
                lines.extend(self.attribute_lines(Subject::Server, Some(Thing::Server)));
                lines
            }
            PLAYERS_CLASS => ways("players", PLAYER_WAYS),
            SHIPS_CLASS => ways("ships", SHIP_WAYS),
            PLANETS_CLASS => ways("planets", PLANET_WAYS),
            LEVELS_CLASS => ways("levels", LEVEL_WAYS),
            POSITION_CLASS => numbers("position", "voxels"),
            VELOCITY_CLASS => numbers("velocity", "voxels a second"),
            SPIN_CLASS => numbers("spin", "radians a second"),
            class => {
                let subject = match class {
                    PLAYER_CLASS => Subject::Player,
                    SHIP_CLASS => Subject::Ship,
                    PLANET_CLASS => Subject::Planet,
                    LEVEL_CLASS => Subject::Level,
                    _ => return Err(unknown()),
                };
                // (a thing that is gone has the attributes of its kind all the same; it is then nobody's own)
                let thing = self.thing(described.id).ok().flatten();
                let mut lines = vec![format!("a {} has:", subject.noun())];
                lines.extend(self.attribute_lines(subject, thing));
                if subject == Subject::Player {
                    lines.push(MAY_LINE.to_owned());
                }
                lines
            }
        })
    }

    /// A line of `help()` for each attribute declared of a kind of thing, in order of name.
    fn attribute_lines(&self, subject: Subject, thing: Option<Thing>) -> Vec<String> {
        let reading = self.reading();
        let own = thing.is_some_and(|thing| reading.concerns(thing));
        self.registry
            .script_attributes
            .iter()
            .filter(|((of, _), _)| *of == subject)
            .map(|(_, (attribute, _))| {
                let readable = attribute.seen == Seen::ByAnyone || self.observes || own;
                let needs = if readable { "" } else { NEEDS_TO_OBSERVE };
                format!("  {}: {}{needs}", attribute.name, attribute.summary)
            })
            .collect()
    }

    /// A call that reads: the ways to find things.
    pub(crate) fn call(&self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        let unknown = || {
            ScriptError::new(
                ErrorKind::Runtime,
                format!("there is no function {}", call.function),
            )
        };
        let wrong = || {
            ScriptError::new(
                ErrorKind::Type,
                format!("{} was given arguments it does not take", call.function),
            )
        };
        let data = self.world.data();
        let all: Vec<Thing> = match call.receiver {
            Some(PLAYERS_ID) => self.players().into_iter().map(Thing::Player).collect(),
            Some(SHIPS_ID) => grids_of(data, None, false)
                .into_iter()
                .map(Thing::Ship)
                .collect(),
            Some(PLANETS_ID) => grids_of(data, None, true)
                .into_iter()
                .map(Thing::Planet)
                .collect(),
            Some(LEVELS_ID) => data
                .levels()
                .map(|(level, _, _)| Thing::Level(level))
                .collect(),
            _ => return Err(unknown()),
        };
        let noun = match call.receiver {
            Some(PLAYERS_ID) => "player",
            Some(SHIPS_ID) => "ship",
            Some(PLANETS_ID) => "planet",
            _ => "level",
        };
        // by what each is called, if its kind has such a name: whole, or a level's or a generator's part after the colon
        let named = |wanted: &str, name_of: &dyn Fn(Thing) -> Option<String>| {
            let matching: Vec<Thing> = all
                .iter()
                .copied()
                .filter(|&thing| {
                    name_of(thing).is_some_and(|name| {
                        name.eq_ignore_ascii_case(wanted)
                            || name
                                .split_once(':')
                                .is_some_and(|(_, short)| short.eq_ignore_ascii_case(wanted))
                    })
                })
                .collect();
            match matching.as_slice() {
                [one] => Ok(handle(*one, self.world)),
                [] => Err(missing(format!("no {noun} is called '{wanted}'"))),
                several => Err(ScriptError::new(
                    ErrorKind::Value,
                    format!("{} {noun}s are called '{wanted}'", several.len()),
                )),
            }
        };
        match (
            call.receiver,
            call.function.as_str(),
            call.arguments.as_slice(),
        ) {
            (_, "get_all", []) => Ok(ScriptValue::List(
                all.iter().map(|&thing| handle(thing, self.world)).collect(),
            )),
            (Some(PLAYERS_ID), "get_by_nickname", [ScriptValue::Text(wanted)]) => {
                named(wanted, &|thing| {
                    let Thing::Player(key) = thing else {
                        return None;
                    };
                    let client = self.reading().client_of(key)?;
                    Some(self.world.nickname(client)?.as_str().to_owned())
                })
            }
            (Some(PLAYERS_ID), "get_by_key", [ScriptValue::Text(wanted)]) => {
                let key: PlayerKey = wanted.parse().map_err(|_| {
                    ScriptError::new(
                        ErrorKind::Value,
                        format!("'{wanted}' is not a key: a key is 64 hexadecimal digits"),
                    )
                })?;
                all.contains(&Thing::Player(key))
                    .then(|| handle(Thing::Player(key), self.world))
                    .ok_or_else(|| missing("no player with that key is here"))
            }
            (Some(SHIPS_ID | PLANETS_ID), "get_by_number", [ScriptValue::Integer(number)]) => all
                .iter()
                .copied()
                .find(|thing| match thing {
                    Thing::Ship(grid) | Thing::Planet(grid) => grid_number(*grid) == *number,
                    Thing::Server
                    | Thing::Player(_)
                    | Thing::Console
                    | Thing::OwnerlessBlock
                    | Thing::Level(_) => false,
                })
                .map(|thing| handle(thing, self.world))
                .ok_or_else(|| missing(format!("there is no {noun} {number}"))),
            (Some(PLANETS_ID), "get_by_name", [ScriptValue::Text(wanted)]) => {
                named(wanted, &|thing| {
                    let Thing::Planet(grid) = thing else {
                        return None;
                    };
                    planet_name(data, grid)
                })
            }
            (Some(LEVELS_ID), "get_by_name", [ScriptValue::Text(wanted)]) => {
                named(wanted, &|thing| {
                    let Thing::Level(level) = thing else {
                        return None;
                    };
                    Some(data.level_id(level)?.to_string())
                })
            }
            (
                _,
                "get_all" | "get_by_nickname" | "get_by_key" | "get_by_number" | "get_by_name",
                _,
            ) => Err(wrong()),
            _ => Err(unknown()),
        }
    }
}

/// A value a script gave, as the language of lines holds one. `None` for a handle, which that language has no form for.
pub(crate) fn command_value(value: &ScriptValue) -> Option<CommandValue> {
    Some(match value {
        ScriptValue::None => CommandValue::None,
        ScriptValue::Boolean(value) => CommandValue::Bool(*value),
        ScriptValue::Integer(value) => CommandValue::Integer(*value),
        ScriptValue::Float(value) => CommandValue::Float(*value),
        ScriptValue::Text(value) => CommandValue::Text(value.clone()),
        ScriptValue::List(items) | ScriptValue::Tuple(items) => CommandValue::List(
            items
                .iter()
                .map(command_value)
                .collect::<Option<Vec<_>>>()?,
        ),
        ScriptValue::Object(_) | ScriptValue::Data(_) | ScriptValue::Offered(_) => return None,
    })
}

/// What a command gave, as a script holds it.
pub(crate) fn script_value(value: &CommandValue) -> ScriptValue {
    match value {
        CommandValue::None => ScriptValue::None,
        CommandValue::Bool(value) => ScriptValue::Boolean(*value),
        CommandValue::Integer(value) => ScriptValue::Integer(*value),
        CommandValue::Float(value) => ScriptValue::Float(*value),
        CommandValue::Text(value) => ScriptValue::Text(value.clone()),
        CommandValue::List(items) => ScriptValue::List(items.iter().map(script_value).collect()),
    }
}

/// What code gave: its value as the language of lines holds one, and for a line of code the text to show (`repr`), unless
/// it gave nothing.
pub(crate) type Gave = (CommandValue, Option<String>);

/// What a returned value is worth: plain data stays what it is, and anything else is its text.
fn worth(returned: &Returned) -> CommandValue {
    returned
        .value
        .as_ref()
        .and_then(command_value)
        .unwrap_or_else(|| CommandValue::Text(returned.repr.clone()))
}

/// A session and the interpreter, lent out for one run: running a command that the code calls needs the rest of the host.
#[derive(Debug)]
pub(crate) struct Loan {
    owner: Owner,
    engine: ScriptEngine,
    session: ScriptSession,
    random_seed: Vec<u8>,
    /// What the owner is to be told about what is saved of their script.
    notices: Vec<String>,
}

impl Loan {
    /// Runs `code` against `world`, which hears what it prints. `in_a_hole` says whether the value is to fill a hole of a
    /// line or to be shown at the end of a line of code. The error is why the code failed.
    pub(crate) fn run(
        &mut self,
        code: &str,
        in_a_hole: bool,
        world: &mut dyn ScriptWorld,
    ) -> Result<Gave, String> {
        let settings = RunSettings {
            random_seed: self.random_seed.clone(),
            value_through: in_a_hole.then(|| HOLE_VALUE_FUNCTION.to_owned()),
            inputs: Vec::new(),
        };
        let limits = self.session.limits().clone();
        let left_out_before = self.session.kept().left_out();
        let outcome = self.engine.run(&mut self.session, code, &settings, world);
        self.notices
            .extend(script_saves::not_restored_lines(&outcome.not_restored));
        self.notices.extend(script_saves::not_saved_lines(
            self.owner,
            &outcome.newly_too_large,
            left_out_before == 0 && self.session.kept().left_out() > 0,
        ));
        match outcome.result {
            Ok(returned) => {
                let shown = (!returned.is_none).then(|| returned.repr.clone());
                Ok((worth(&returned), shown))
            }
            Err(failure) => {
                let said = match failure.kind {
                    FailureKind::OutOfSteps => format!(
                        "the code ran out of steps ({} are allowed in one run) and was stopped",
                        limits.steps_per_run
                    ),
                    FailureKind::OutOfMemory => format!(
                        "the code used more memory than a session may hold ({} bytes), or printed more than {} bytes, and was stopped",
                        limits.memory_bytes, limits.printed_bytes
                    ),
                    FailureKind::TooManyGameRequests => format!(
                        "the code asked the server more than {} times in one run and was stopped",
                        limits.game_requests_per_run
                    ),
                    FailureKind::TooMuchCopied => format!(
                        "the code copied more than {} bytes between itself and the server in one run and was stopped",
                        limits.copied_bytes_per_run
                    ),
                    FailureKind::Syntax | FailureKind::Raised | FailureKind::InterpreterLost => {
                        failure.message
                    }
                };
                // (code of several lines says which one, as the script box numbers them)
                Err(
                    match failure.line.filter(|_| code.trim_end().contains('\n')) {
                        Some(line) => format!("line {line}: {said}"),
                        None => said,
                    },
                )
            }
        }
    }
}

impl Loan {
    /// What the session held when the run began, for the definitions a shared function is made from.
    pub(crate) fn kept_before(&self) -> Arc<KeptSession> {
        self.session.kept_shared()
    }

    /// The lines the owner is to be told, each once.
    pub(crate) fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }
}

/// The sessions, and the interpreter that runs them.
pub(crate) struct Scripts {
    /// `None` while it is lent out.
    engine: Option<ScriptEngine>,
    sessions: BTreeMap<Owner, ScriptSession>,
    /// What is saved of the sessions that are not in memory.
    saved: SavedScripts,
    /// The variables scripts share.
    pub(crate) shared: SharedVariables,
    /// The functions scripts share.
    pub(crate) functions: SharedFunctions,
    /// Whose connection is whose, because by the time a client has left the world no longer says.
    keys: BTreeMap<ClientId, PlayerKey>,
    secret: Option<[u8; 32]>,
    prelude: Arc<str>,
}

impl Default for Scripts {
    fn default() -> Self {
        Self {
            engine: Some(ScriptEngine::new()),
            sessions: BTreeMap::new(),
            saved: SavedScripts::default(),
            shared: SharedVariables::default(),
            functions: SharedFunctions::default(),
            keys: BTreeMap::new(),
            secret: None,
            prelude: prelude(&[]),
        }
    }
}

impl std::fmt::Debug for Scripts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Scripts")
            .field("sessions", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

impl Scripts {
    /// Fixes the secret the random numbers of scripts come from. Without it one is made when it is first needed.
    pub(crate) fn set_secret(&mut self, secret: [u8; 32]) {
        self.secret = Some(secret);
    }

    /// What sessions made from now on start with ([`prelude`]).
    pub(crate) fn set_prelude(&mut self, prelude: Arc<str>) {
        self.prelude = prelude;
    }

    /// Takes in what a world holds of scripts: each session begins with its record when it is first run.
    pub(crate) fn load(&mut self, sections: &[Section]) {
        self.saved = SavedScripts::read(sections);
        self.shared = SharedVariables::load(sections);
        self.functions = SharedFunctions::load(sections);
    }

    /// The section a save of the world holds of scripts, if it is to be written.
    pub(crate) fn section(&self) -> Option<Section> {
        // (a session lent out for a run is saved as it was before the run)
        self.saved.section(
            self.sessions
                .iter()
                .map(|(owner, session)| (*owner, session.kept())),
        )
    }

    /// A client has joined as this player.
    pub(crate) fn joined(&mut self, client: ClientId, key: PlayerKey) {
        self.keys.insert(client, key);
    }

    /// A client has left: its player's session ends, and what is saved of it waits for their return.
    pub(crate) fn left(&mut self, client: ClientId) {
        if let Some(key) = self.keys.remove(&client) {
            let owner = Owner::Player(key);
            if let Some(session) = self.sessions.remove(&owner) {
                self.saved.put(owner, session.kept());
            }
        }
    }

    /// Where a script's random numbers start: a secret the server keeps, who is running it and the world's clock. Never the
    /// world's seed, which every client is sent, so no player could work out what a script will draw.
    fn seed(&mut self, owner: &Owner, tick: u64) -> Vec<u8> {
        let secret = *self.secret.get_or_insert_with(|| {
            let mut secret = [0; 32];
            OsRng.fill_bytes(&mut secret);
            secret
        });
        let mut seed = secret.to_vec();
        match owner {
            Owner::Console => seed.push(0),
            Owner::Player(key) => {
                seed.push(1);
                seed.extend_from_slice(key.bytes());
            }
        }
        seed.extend_from_slice(&tick.to_le_bytes());
        seed
    }

    /// A session as every one starts: the prelude, and what the game offers, answers and keeps of it. Nothing of anyone's is
    /// in it.
    pub(crate) fn new_session(&self, limits: ScriptLimits) -> ScriptSession {
        let data_functions: Vec<&str> = script_sharing::FUNCTIONS
            .iter()
            .chain(&script_functions::FUNCTIONS)
            .chain(&script_screens::FUNCTIONS)
            .copied()
            .collect();
        let kept_kinds: Vec<&str> = script_sharing::KEPT_KINDS
            .iter()
            .chain(&script_functions::KEPT_KINDS)
            .copied()
            .collect();
        ScriptSession::with_prelude(limits, Arc::clone(&self.prelude))
            .offering(&[
                script_sharing::OFFERED,
                script_functions::OFFERED,
                script_screens::OFFERED,
            ])
            .giving_data_to(&data_functions)
            .answering_while_restoring(&[script_sharing::OWNER])
            .keeping_objects(&kept_kinds, script_sharing::KEPT_AS)
            .keeping_references_to(&REFERENCE_CLASSES)
    }

    /// Where the random numbers of a function start: the caller's seed, and which function and which call of the line.
    pub(crate) fn seed_for_function(
        &mut self,
        owner: &Owner,
        tick: u64,
        name: &str,
        calls: u32,
    ) -> Vec<u8> {
        let mut seed = self.seed(owner, tick);
        seed.push(2);
        seed.extend_from_slice(name.as_bytes());
        seed.extend_from_slice(&calls.to_le_bytes());
        seed
    }

    /// Whose connection a client is, which is still known while they leave.
    pub(crate) fn key_of(&self, client: ClientId) -> Option<PlayerKey> {
        self.keys.get(&client).copied()
    }

    /// Lends `owner`'s session and the interpreter for a run at world time `tick`; [`Scripts::take_back`] returns them. The
    /// error: they are out already, which is code running code.
    pub(crate) fn lend(&mut self, owner: Owner, tick: u64) -> Result<Loan, String> {
        let engine = self
            .engine
            .take()
            .ok_or_else(|| "code cannot run while code is running".to_owned())?;
        let random_seed = self.seed(&owner, tick);
        let mut notices = Vec::new();
        let session = self.sessions.remove(&owner).unwrap_or_else(|| {
            let session = self.new_session(ScriptLimits::default());
            match self.saved.record(owner) {
                Ok(Some(record)) => session.with_kept(record),
                Ok(None) => session,
                Err(script_saves::Unreadable) => {
                    notices.push(script_saves::CANNOT_BE_READ.to_owned());
                    session
                }
            }
        });
        Ok(Loan {
            owner,
            engine,
            session,
            random_seed,
            notices,
        })
    }

    /// Takes back what was lent. The session of a player who has meanwhile gone ends.
    pub(crate) fn take_back(&mut self, loan: Loan) {
        self.engine = Some(loan.engine);
        let here = match loan.owner {
            Owner::Console => true,
            Owner::Player(key) => self.keys.values().any(|connected| *connected == key),
        };
        if here {
            self.sessions.insert(loan.owner, loan.session);
        } else {
            self.saved.put(loan.owner, loan.session.kept());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle_of(key: PlayerKey, carrying: &str) -> ScriptObject {
        ScriptObject {
            class: ScriptClass::new("Player", PLAYER_CLASS),
            id: player_id(&key),
            fixed: vec![("key".to_owned(), ScriptValue::text(carrying))],
        }
    }

    #[test]
    fn a_players_handle_is_the_key_it_carries_when_the_key_and_the_id_belong_together() {
        let key = PlayerKey::new([7; 32]);
        assert_eq!(
            player_argument(&handle_of(key, &key.to_string())).unwrap(),
            key
        );
        // (a key written in capitals is the same key)
        assert_eq!(
            player_argument(&handle_of(key, &key.to_string().to_uppercase())).unwrap(),
            key
        );
    }

    #[test]
    fn a_handle_whose_key_and_id_do_not_belong_together_is_no_ones_for_a_command() {
        let (real, other) = (PlayerKey::new([7; 32]), PlayerKey::new([8; 32]));
        // what a damaged or invented record could hold: one player's id with another's key
        assert!(player_argument(&handle_of(real, &other.to_string())).is_err());
        assert!(player_argument(&handle_of(real, "not a key")).is_err());
        let mut without = handle_of(real, &real.to_string());
        without.fixed.clear();
        assert!(player_argument(&without).is_err());
        let mut not_text = handle_of(real, &real.to_string());
        not_text.fixed = vec![("key".to_owned(), ScriptValue::None)];
        assert!(player_argument(&not_text).is_err());
    }
}
