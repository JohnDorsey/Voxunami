//! Code on the server: who owns a session, what a script sees of the server, and how it runs (scripting-spec.md section 9 and
//! `scripting-data-review.md`).
//!
//! This is the engine's part of what a script sees: the players who are connected, the clock, and the script's own player.
//! What a game's plugins show (positions, ships) comes later, declared by the plugins.

use std::collections::BTreeMap;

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

/// What the server is, to a script: the connected players and the clock, as one player (or the console) may see them.
struct ServerView<'world> {
    world: &'world ServerWorld,
    me: Option<PlayerKey>,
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
}

impl ScriptWorld for ServerView<'_> {
    fn global(&mut self, name: &str) -> Result<Option<ScriptValue>, ScriptError> {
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

    fn attribute(
        &mut self,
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

    fn call(&mut self, call: ScriptCall) -> Result<ScriptValue, ScriptError> {
        if call.receiver != Some(PLAYERS_ID) {
            return Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("there is no function {}", call.function),
            ));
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
            _ => Err(ScriptError::new(
                ErrorKind::Runtime,
                format!("there is no function {}", call.function),
            )),
        }
    }
}

/// What came of running code: what to tell, and what the code gave.
pub(crate) struct Ran {
    /// What the code printed, a line each.
    pub printed: Vec<String>,
    /// The value as the language of lines holds one, and as Python shows it (`repr`), or why the code failed.
    pub result: Result<(CommandValue, Option<String>), String>,
}

/// The sessions, and the interpreter that runs them.
#[derive(Default)]
pub(crate) struct Scripts {
    engine: ScriptEngine,
    sessions: BTreeMap<Owner, ScriptSession>,
    /// Whose connection is whose, because by the time a client has left the world no longer says.
    keys: BTreeMap<ClientId, PlayerKey>,
    secret: Option<[u8; 32]>,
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

    /// Runs `code` as `owner`, in their session.
    pub(crate) fn run(&mut self, owner: Owner, code: &str, world: &ServerWorld) -> Ran {
        let tick = world.world_tick();
        let settings = RunSettings {
            random_seed: self.seed(&owner, tick),
        };
        let session = self
            .sessions
            .entry(owner)
            .or_insert_with(|| ScriptSession::new(ScriptLimits::default()));
        let limits = session.limits().clone();
        let me = match owner {
            Owner::Console => None,
            Owner::Player(key) => Some(key),
        };
        let mut view = ServerView { world, me };
        let outcome = self.engine.run(session, code, &settings, &mut view);
        let printed = outcome.printed.lines().map(str::to_owned).collect();
        let result = match outcome.result {
            Ok(returned) => {
                let shown = (!returned.is_none).then(|| returned.repr.clone());
                Ok((command_value(&returned), shown))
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
        };
        Ran { printed, result }
    }
}

/// The value as a hole is worth it: plain data stays what it is, and anything else is its text.
fn command_value(returned: &Returned) -> CommandValue {
    fn convert(value: &ScriptValue) -> Option<CommandValue> {
        Some(match value {
            ScriptValue::None => CommandValue::None,
            ScriptValue::Boolean(value) => CommandValue::Bool(*value),
            ScriptValue::Integer(value) => CommandValue::Integer(*value),
            ScriptValue::Float(value) => CommandValue::Float(*value),
            ScriptValue::Text(value) => CommandValue::Text(value.clone()),
            ScriptValue::List(items) | ScriptValue::Tuple(items) => {
                CommandValue::List(items.iter().map(convert).collect::<Option<Vec<_>>>()?)
            }
            ScriptValue::Object(_) => return None,
        })
    }
    returned
        .value
        .as_ref()
        .and_then(convert)
        .unwrap_or_else(|| CommandValue::Text(returned.repr.clone()))
}
