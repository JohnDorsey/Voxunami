//! The server's side of the shared functions a script uses (`shared.py`): the calls `_function_...`, answered from the store
//! as the one the script runs as. What needs a run of code (making, changing and calling a function) is the host's, in
//! `host.rs`; what only reads or removes is here. Their arguments arrive as plain data (`ScriptSession::giving_data_to`).

use script_host::{ErrorKind, KeptValue, ScriptCall, ScriptError, ScriptValue};

use crate::scripts::Owner;
use crate::shared_functions::SharedFunctions;
use crate::shared_store::{Asker, Refused, Verb};

/// The global of the prelude that `server.shared_functions` is.
pub(crate) const OFFERED: &str = "_shared_functions";

pub(crate) const ALL: &str = "_function_all";
pub(crate) const FIND: &str = "_function_find";
pub(crate) const CREATE: &str = "_function_create";
pub(crate) const CALL: &str = "_function_call";
pub(crate) const SOURCE: &str = "_function_source";
pub(crate) const MARKED: &str = "_function_marked";
pub(crate) const UPDATE: &str = "_function_update";
pub(crate) const DELETE: &str = "_function_delete";

/// The kinds of the prelude's objects a session's record keeps (besides the variables'): the statement that makes one again
/// is written by [`crate::script_sharing::KEPT_AS`].
pub(crate) const KEPT_KINDS: [&str; 2] = ["SharedFunction", "_SharedFunctions"];

/// Every function the server answers for shared functions.
pub(crate) const FUNCTIONS: [&str; 8] = [ALL, FIND, CREATE, CALL, SOURCE, MARKED, UPDATE, DELETE];

/// How many functions a line of code may call, and how deep they may call each other (F11).
pub(crate) const MAXIMUM_CALLS_PER_LINE: u32 = 100;
pub(crate) const MAXIMUM_DEPTH: u32 = 4;

fn refused(refused: Refused) -> ScriptError {
    ScriptError::new(refused.kind(), refused.to_string())
}

/// A function as the prelude makes its object: its name, its serial, and its owner as the player they are.
pub(crate) fn found(
    name: &str,
    serial: u64,
    owner: Owner,
    handle_of_owner: &dyn Fn(Owner) -> ScriptValue,
) -> ScriptValue {
    ScriptValue::Tuple(vec![
        ScriptValue::text(name),
        ScriptValue::Data(KeptValue::Integer(serial as i64)),
        handle_of_owner(owner),
    ])
}

/// The text a name arrives as.
pub(crate) fn name_of(value: &KeptValue) -> Result<String, ScriptError> {
    match value {
        KeptValue::Text(name) => Ok(name.clone()),
        _ => Err(ScriptError::new(
            ErrorKind::Type,
            "a shared function is named by a text",
        )),
    }
}

/// The serial a function was given, as the prelude holds it.
pub(crate) fn serial_of(value: &KeptValue, call: &ScriptCall) -> Result<u64, ScriptError> {
    match value {
        KeptValue::Integer(serial) => u64::try_from(*serial).map_err(|_| wrong(call)),
        _ => Err(wrong(call)),
    }
}

pub(crate) fn wrong(call: &ScriptCall) -> ScriptError {
    ScriptError::new(
        ErrorKind::Type,
        format!("{} was given arguments it does not take", call.function),
    )
}

/// The arguments of a call, as the data they must be.
pub(crate) fn data_of(call: &ScriptCall) -> Result<Vec<&KeptValue>, ScriptError> {
    call.arguments
        .iter()
        .map(|argument| match argument {
            ScriptValue::Data(value) => Ok(value),
            _ => Err(wrong(call)),
        })
        .collect()
}

/// Answers a call that only reads the store or takes a function out of it, for `asker`, at the time `now` of the world.
/// `None` for one that needs a run of code.
pub(crate) fn answer(
    store: &mut SharedFunctions,
    asker: &Asker,
    call: &ScriptCall,
    now: u64,
    handle_of_owner: &dyn Fn(Owner) -> ScriptValue,
    is_marked: &dyn Fn(&str, Owner, &str) -> bool,
) -> Option<Result<ScriptValue, ScriptError>> {
    if ![ALL, FIND, SOURCE, MARKED, DELETE].contains(&call.function.as_str()) {
        return None;
    }
    Some((|| {
        store.usable().map_err(refused)?;
        let data = data_of(call)?;
        match (call.function.as_str(), data.as_slice()) {
            (ALL, []) => Ok(ScriptValue::List(
                store
                    .listed(asker, now)
                    .map(|(name, serial, owner)| found(name, serial, owner, handle_of_owner))
                    .collect(),
            )),
            (FIND, [wanted]) => {
                let wanted = name_of(wanted)?;
                let (serial, owner) = store.find(&wanted).map_err(refused)?;
                Ok(found(&wanted, serial, owner, handle_of_owner))
            }
            (SOURCE, [wanted, number]) => {
                let (wanted, serial) = (name_of(wanted)?, serial_of(number, call)?);
                let function = store.the_one(&wanted, serial).map_err(refused)?;
                // (holding any verb of it, or owning it, lets one read what it does)
                if !function.is_known_to(asker, now) {
                    return Err(refused(Refused::MayNot {
                        name: wanted,
                        doing: "read",
                        owner: function.owner,
                        taken: None,
                    }));
                }
                Ok(ScriptValue::text(&function.payload.0))
            }
            (MARKED, [wanted, number]) => {
                let (wanted, serial) = (name_of(wanted)?, serial_of(number, call)?);
                let function = store.the_one(&wanted, serial).map_err(refused)?;
                // (what `/shared_function rules` says, to whom it says it)
                if !function.is_known_to(asker, now) {
                    return Err(refused(Refused::MayNot {
                        name: wanted,
                        doing: "look at",
                        owner: function.owner,
                        taken: None,
                    }));
                }
                let marked = is_marked(&wanted, function.owner, &function.payload.0);
                Ok(ScriptValue::Data(KeptValue::Boolean(marked)))
            }
            (DELETE, [wanted, number]) => {
                let (wanted, serial) = (name_of(wanted)?, serial_of(number, call)?);
                store
                    .delete(asker, &wanted, serial)
                    .map(|()| ScriptValue::None)
                    .map_err(refused)
            }
            _ => Err(wrong(call)),
        }
    })())
}

/// Whether `asker` may call the function, which takes `call_as_owner` of a marked one and `call` of any other: whose power
/// a call uses never changes without a grant saying so (F4). The error is why not.
pub(crate) fn may_call(
    store: &SharedFunctions,
    asker: &Asker,
    name: &str,
    serial: u64,
    marked: bool,
    now: u64,
) -> Result<(), ScriptError> {
    let (needed, other) = if marked {
        (Verb::CallAsOwner, Verb::Call)
    } else {
        (Verb::Call, Verb::CallAsOwner)
    };
    if store.may(asker, name, serial, needed, now) {
        return Ok(());
    }
    if store.may(asker, name, serial, other, now) {
        let state = if marked { "marked" } else { "not marked" };
        return Err(ScriptError::new(
            ErrorKind::Permission,
            format!(
                "you may not call {name}: it is {state}, so calling it takes {}, and you hold {}",
                needed.name(),
                other.name()
            ),
        ));
    }
    store
        .the_one(name, serial)
        .and_then(|function| function.require(name, asker, needed, now))
        .map_err(|why| {
            refused(match why {
                // (one who holds neither is told of calling, not of which of the two verbs)
                Refused::MayNot {
                    name, owner, taken, ..
                } => Refused::MayNot {
                    name,
                    doing: "call",
                    owner,
                    taken,
                },
                other => other,
            })
        })
}
