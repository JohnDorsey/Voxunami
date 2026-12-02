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
    ErrorKind, FailureKind, ObjectId, Returned, RunSettings, ScriptCall, ScriptClass, ScriptEngine,
    ScriptError, ScriptLimits, ScriptObject, ScriptSession, ScriptValue, ScriptWorld,
};
use server::ServerWorld;

use crate::command::{CommandClass, CommandId, CommandNode, DefaultAccess};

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
        typed_as: Some("code"),
    }
}

/// The permissions that are not commands, which the list of what can be granted holds besides the commands.
pub(crate) fn permission_nodes() -> Vec<CommandNode> {
    vec![run_permission()]
}

/// The function a script's `commands` calls to have a command run (`commands.py`).
pub(crate) const RUN_COMMAND_FUNCTION: &str = "_run_command";

/// The most commands one line of code may call. The step budget does not see what a command costs the server, so this is
/// what bounds it.
pub(crate) const MAXIMUM_COMMANDS_PER_RUN: u32 = 100;

/// The function of the prelude that says what an object of the session is worth in a hole.
const HOLE_VALUE_FUNCTION: &str = "_hole_value";

/// What every session starts with: `commands.py`, and a line for every command and subcommand there is.
pub(crate) fn prelude(nodes: &[CommandNode]) -> Arc<str> {
    let mut source = include_str!("commands.py").replace("\r\n", "\n");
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

const SERVER_CLASS: u128 = 1;
const PLAYERS_CLASS: u128 = 2;
const PLAYER_CLASS: u128 = 3;
const SERVER_ID: ObjectId = ObjectId(1);
const PLAYERS_ID: ObjectId = ObjectId(2);

/// A player's handle is made from their key (the top bit keeps it clear of the small ids above), so it names the same player
/// whenever it is read, whatever the connection.
fn player_id(key: &PlayerKey) -> ObjectId {
    let mut high = [0; 16];
    high.copy_from_slice(&key.bytes()[..16]);
    ObjectId(u128::from_be_bytes(high) | (1 << 127))
}

fn player_object(key: &PlayerKey) -> ScriptValue {
    ScriptValue::Object(ScriptObject {
        class: ScriptClass::new("Player", PLAYER_CLASS),
        id: player_id(key),
        // what is carried is what makes two players two: nothing that can change
        fixed: vec![("key".to_owned(), ScriptValue::Text(key.to_string()))],
    })
}

/// What the server is, to a script that reads it: the connected players and the clock, as one player (or the console) may
/// see them.
pub(crate) struct ServerView<'world> {
    pub world: &'world ServerWorld,
    pub me: Option<PlayerKey>,
}

impl ServerView<'_> {
    /// Who is connected, by key and nickname, in the order they joined (client numbers come from a counter, so every machine
    /// gives the same order).
    fn players(&self) -> Vec<(PlayerKey, String)> {
        self.world
            .clients()
            .filter_map(|client| {
                Some((
                    self.world.player_key(client)?,
                    self.world.nickname(client)?.as_str().to_owned(),
                ))
            })
            .collect()
    }

    fn player_for_id(&self, id: ObjectId) -> Option<(PlayerKey, String)> {
        self.players()
            .into_iter()
            .find(|(key, _)| player_id(key) == id)
    }

    /// As [`ScriptWorld::global`].
    pub(crate) fn global(&self, name: &str) -> Result<Option<ScriptValue>, ScriptError> {
        Ok(match name {
            "server" => Some(ScriptValue::Object(ScriptObject {
                class: ScriptClass::new("Server", SERVER_CLASS),
                id: SERVER_ID,
                fixed: Vec::new(),
            })),
            "me" => match &self.me {
                Some(key) => Some(player_object(key)),
                None => {
                    return Err(ScriptError::new(
                        ErrorKind::Runtime,
                        "the console is not a player, so it has no `me`",
                    ));
                }
            },
            _ => None,
        })
    }

    /// As [`ScriptWorld::attribute`].
    pub(crate) fn attribute(
        &self,
        object: ObjectId,
        name: &str,
    ) -> Result<Option<ScriptValue>, ScriptError> {
        if object == SERVER_ID {
            return Ok(match name {
                "players" => Some(ScriptValue::Object(ScriptObject {
                    class: ScriptClass::new("Players", PLAYERS_CLASS),
                    id: PLAYERS_ID,
                    fixed: Vec::new(),
                })),
                "ticks" => Some(ScriptValue::Integer(
                    i64::try_from(self.world.world_tick()).unwrap_or(i64::MAX),
                )),
                _ => None,
            });
        }
        if object == PLAYERS_ID {
            return Ok(None);
        }
        // anything else is a player; one who left is not here to be read
        let Some((_, nickname)) = self.player_for_id(object) else {
            return Err(ScriptError::new(
                ErrorKind::Missing,
                "that player is not here",
            ));
        };
        Ok(match name {
            "nickname" => Some(ScriptValue::Text(nickname)),
            _ => None,
        })
    }

    /// A call that reads: the ways to find players.
    pub(crate) fn call(&self, call: &ScriptCall) -> Result<ScriptValue, ScriptError> {
        let unknown = || {
            ScriptError::new(
                ErrorKind::Runtime,
                format!("there is no function {}", call.function),
            )
        };
        if call.receiver != Some(PLAYERS_ID) {
            return Err(unknown());
        }
        let players = self.players();
        match (call.function.as_str(), call.arguments.as_slice()) {
            ("all", []) => Ok(ScriptValue::List(
                players.iter().map(|(key, _)| player_object(key)).collect(),
            )),
            ("by_nickname", [ScriptValue::Text(wanted)]) => players
                .iter()
                .find(|(_, nickname)| nickname.eq_ignore_ascii_case(wanted))
                .map(|(key, _)| player_object(key))
                .ok_or_else(|| {
                    ScriptError::new(
                        ErrorKind::Missing,
                        format!("no player is called '{wanted}'"),
                    )
                }),
            ("by_key", [ScriptValue::Text(wanted)]) => {
                let key: PlayerKey = wanted.parse().map_err(|_| {
                    ScriptError::new(
                        ErrorKind::Value,
                        format!("'{wanted}' is not a key: a key is 64 hexadecimal digits"),
                    )
                })?;
                players
                    .iter()
                    .find(|(candidate, _)| *candidate == key)
                    .map(|(key, _)| player_object(key))
                    .ok_or_else(|| {
                        ScriptError::new(ErrorKind::Missing, "no player with that key is here")
                    })
            }
            ("all" | "by_nickname" | "by_key", _) => Err(ScriptError::new(
                ErrorKind::Type,
                format!("{} was given arguments it does not take", call.function),
            )),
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
        ScriptValue::Object(_) => return None,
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
        };
        let limits = self.session.limits().clone();
        let outcome = self.engine.run(&mut self.session, code, &settings, world);
        match outcome.result {
            Ok(returned) => {
                let shown = (!returned.is_none).then(|| returned.repr.clone());
                Ok((worth(&returned), shown))
            }
            Err(failure) => Err(match failure.kind {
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
                FailureKind::Syntax | FailureKind::Raised | FailureKind::InterpreterLost => {
                    failure.message
                }
            }),
        }
    }
}

/// The sessions, and the interpreter that runs them.
pub(crate) struct Scripts {
    /// `None` while it is lent out.
    engine: Option<ScriptEngine>,
    sessions: BTreeMap<Owner, ScriptSession>,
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

    /// A client has joined as this player.
    pub(crate) fn joined(&mut self, client: ClientId, key: PlayerKey) {
        self.keys.insert(client, key);
    }

    /// A client has left: its player's session ends, and what they defined is gone.
    pub(crate) fn left(&mut self, client: ClientId) {
        if let Some(key) = self.keys.remove(&client) {
            self.sessions.remove(&Owner::Player(key));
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

    /// Lends `owner`'s session and the interpreter for a run at world time `tick`; [`Scripts::take_back`] returns them. The
    /// error: they are out already, which is code running code.
    pub(crate) fn lend(&mut self, owner: Owner, tick: u64) -> Result<Loan, String> {
        let engine = self
            .engine
            .take()
            .ok_or_else(|| "code cannot run while code is running".to_owned())?;
        let random_seed = self.seed(&owner, tick);
        let session = self.sessions.remove(&owner).unwrap_or_else(|| {
            ScriptSession::with_prelude(ScriptLimits::default(), Arc::clone(&self.prelude))
        });
        Ok(Loan {
            owner,
            engine,
            session,
            random_seed,
        })
    }

    /// Takes back what was lent. The session of a player who has meanwhile gone is dropped.
    pub(crate) fn take_back(&mut self, loan: Loan) {
        self.engine = Some(loan.engine);
        let here = match loan.owner {
            Owner::Console => true,
            Owner::Player(key) => self.keys.values().any(|connected| *connected == key),
        };
        if here {
            self.sessions.insert(loan.owner, loan.session);
        }
    }
}
