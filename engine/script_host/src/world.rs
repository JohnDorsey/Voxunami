//! What the game gives a script: the trait the game implements.

use crate::value::{ObjectId, ScriptValue};

/// The Python exception a refusal becomes in the script. A script can catch each of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A reading or a call the script's actor may not make (`PermissionError`).
    Permission,
    /// A thing that is not there: a player who left, a nickname nobody has (`LookupError`).
    Missing,
    /// A value that is the right type and unacceptable (`ValueError`).
    Value,
    /// A value of the wrong type (`TypeError`).
    Type,
    /// Anything else (`RuntimeError`).
    Runtime,
}

/// A refusal from the game, with the words the script's owner will read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    pub kind: ErrorKind,
    pub message: String,
}

impl ScriptError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

/// One call the script makes: `receiver.function(arguments, keyword=...)`, or a plain `function(...)` when `receiver` is
/// `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptCall {
    pub receiver: Option<ObjectId>,
    pub function: String,
    pub arguments: Vec<ScriptValue>,
    pub keywords: Vec<(String, ScriptValue)>,
}

/// The game, as a script sees it. A script run asks these questions of the game on the thread that called
/// [`ScriptEngine::run`](crate::ScriptEngine::run), one at a time, while the script waits.
///
/// Every answer is for **the script's actor**: the implementor holds who is running the script and refuses with
/// [`ErrorKind::Permission`] what that actor may not see. An answer that cannot be given is an `Err`, which the script sees
/// as an exception it may catch; it never stops the game.
pub trait ScriptWorld {
    /// A name the script uses that is neither its own nor built in (`server`, `CONSOLE_PLAYER`). `Ok(None)` makes it a `NameError`.
    fn global(&mut self, name: &str) -> Result<Option<ScriptValue>, ScriptError>;

    /// An attribute of a handle the script reads. `Ok(None)` makes it an `AttributeError`.
    fn attribute(
        &mut self,
        object: ObjectId,
        name: &str,
    ) -> Result<Option<ScriptValue>, ScriptError>;

    /// A call, which is how a script asks for a list or a thing by name, or asks for a command to be run.
    fn call(&mut self, call: ScriptCall) -> Result<ScriptValue, ScriptError>;

    /// What the script printed since the last time this was told: handed over before each [`call`](ScriptWorld::call), so
    /// that what the game says in answer to the call comes after what the script said before making it, and once more when
    /// the run ends. The pieces, in order, make up [`RunOutcome::printed`](crate::RunOutcome::printed); a piece need not end
    /// at the end of a line.
    fn printed(&mut self, text: &str);
}
