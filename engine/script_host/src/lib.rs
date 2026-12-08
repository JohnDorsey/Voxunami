//! Runs a line of Python for the game, in the Monty interpreter (`docs/specs/scripting-spec.md` section 9,
//! `docs/specs/scripting-data-review.md`).
//!
//! The crate knows no game. A game implements [`ScriptWorld`] (which answers a script's questions about the game, for the
//! script's actor), and runs lines in a [`ScriptSession`] through a [`ScriptEngine`].
//!
//! * **Everything is pinned.** The clock, sleeps and the random stream do not read the machine; eight modules are refused
//!   ([`DENIED_MODULES`]); game objects are read-only handles; a run has a step, memory and game-request budget
//!   ([`ScriptLimits`]), and stops at the same instruction on every machine.
//! * **A session can be saved and brought back** as its plain values and the statements that made the rest
//!   ([`KeptSession`]).
//! * **The interpreter runs on its own thread** with a 16 MiB stack ([`INTERPRETER_STACK_BYTES`]), because a few lines of
//!   script can recurse deeper in the interpreter than the default 2 MiB allows, and overflowing aborts the process.
//!   The world never leaves the calling thread: the interpreter's thread asks, and the caller answers.

mod engine;
mod highlighting;
mod kept;
mod value;
mod world;

pub use engine::{
    DENIED_MODULES, FailureKind, INTERPRETER_STACK_BYTES, MAXIMUM_RECURSION_DEPTH, Returned,
    RunOutcome, RunSettings, ScriptEngine, ScriptFailure, ScriptLimits, ScriptSession,
    needs_more_lines,
};
pub use highlighting::{HIGHLIGHTED_BUILTINS, Highlight, HighlightKind, highlight};
pub use kept::{
    Kept, KeptGlobal, KeptReference, KeptSession, KeptValue, MAXIMUM_KEPT_NAMES, NotRestored,
    Unkept, Unrestored,
};
pub use value::{
    MAXIMUM_DATA_DEPTH, MAXIMUM_VALUE_DEPTH, MAXIMUM_VALUE_ITEMS, MAXIMUM_VALUE_TEXT_BYTES,
    ObjectId, ScriptClass, ScriptObject, ScriptValue,
};
pub use world::{ErrorKind, ScriptCall, ScriptError, ScriptWorld};
