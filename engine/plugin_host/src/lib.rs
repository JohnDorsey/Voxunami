//! Runs a game's server rules as plugins.
//!
//! A game is a list of [`Plugin`]s. Each registers what it adds into a [`Registrar`]: systems that
//! run once a tick in a [`Phase`], handlers of events, handlers of client messages, commands, and
//! the state it saves. [`PluginHost`] checks the lot when it is built (a cycle in the ordering, two
//! handlers for one message, two systems that write one channel with no order between them are
//! errors found before a tick runs) and then is the server's `GameLogic`.
//!
//! Order is part of the replay contract: within a phase, systems run in one sequential order given by
//! the `after` and `before` they declare and, for ties, by plugin identifier then their own; never by
//! hash order, thread timing or the order the plugins were listed. See `docs/specs/plugin-api-spec.md`.

mod command;
mod context;
mod error;
mod event;
mod forms;
mod function_powers;
mod hole;
mod host;
mod order;
mod perm_command;
mod perm_queries;
mod perm_words;
mod permission;
mod prompt;
mod registrar;
mod registry;
mod rules;
mod script_data;
mod script_functions;
mod script_saves;
mod script_screens;
mod script_sharing;
mod scripts;
mod shared_command;
mod shared_functions;
mod shared_store;
mod shared_variables;
mod spec;

pub use command::{
    Argument, ArgumentKind, Arguments, CommandClass, CommandId, CommandNode, CommandSpec,
    DefaultAccess,
};
pub use context::{CheckedGrid, Context, Intent, MindContext};
pub use error::RegistrationError;
pub use event::{
    ChannelsChanged, EntityDespawned, EntitySpawned, Event, PlayerJoined, PlayerLeft,
    PromptAnswered, ShipParked, UiResponded, Verdict,
};
pub use forms::{
    FormError, FormId, MAXIMUM_FORMS_PER_PLAYER, MAXIMUM_OWN_SCREENS, MAXIMUM_SCREENS_OF_ONE_OTHER,
    MAXIMUM_SCREENS_OF_OTHERS, Sender, TICKS_BETWEEN_PRESSES, UiAction, UiClose, UiResponse,
    UiShow,
};
pub use hole::{HoleAnswer, HoleRequest};
pub use host::{CASCADE_LIMIT, PluginHost};
pub use line_language::CommandValue;
pub use permission::{
    Actor, Decision, ListKeeper, Ops, Roots, Rule, RuleKeeper, Rules, SETUP_CODE_WAIT_TICKS,
};
pub use prompt::{
    MAXIMUM_PROMPT_OPTIONS, MAXIMUM_PROMPT_TEXT, Prompt, PromptAnswer, PromptClosed, PromptError,
    PromptId,
};
pub use registrar::{Plugin, Registrar};
pub use script_data::{
    Datum, Reading, ScriptAttribute, Seen, Subject, Thing, grid_number, is_planet, is_ship,
    planet_around, position_in_grid, velocity_in_grid,
};
pub use script_screens::ScreenFiles;
pub use spec::{DeterminismClass, HandlerSpec, Phase, SaveScope, SystemSpec};
