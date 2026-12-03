//! The server's side of the shared variables a script uses (`shared.py`): the calls `_shared_...`, answered from the
//! store as the one the script runs as. Their arguments arrive as plain data (`ScriptSession::giving_data_to`).

use script_host::{ErrorKind, KeptValue, ScriptCall, ScriptError, ScriptValue};

use crate::scripts::Owner;
use crate::shared_variables::{Asker, Refused, SharedVariables};

/// The global of the prelude that `server.shared_variables` is.
pub(crate) const OFFERED: &str = "_shared_variables";

pub(crate) const ALL: &str = "_shared_all";
pub(crate) const FIND: &str = "_shared_find";
pub(crate) const CREATE: &str = "_shared_create";
pub(crate) const GET: &str = "_shared_get";
pub(crate) const SET: &str = "_shared_set";
pub(crate) const DELETE: &str = "_shared_delete";

/// The kinds of the prelude's objects a session's record keeps, and the function of the prelude that writes the
/// statement that makes one again.
pub(crate) const KEPT_KINDS: [&str; 2] = ["SharedVariable", "_SharedVariables"];
pub(crate) const KEPT_AS: &str = "_shared_kept";

/// Every function the server answers for shared variables.
pub(crate) const FUNCTIONS: [&str; 6] = [ALL, FIND, CREATE, GET, SET, DELETE];

fn refused(refused: Refused) -> ScriptError {
    ScriptError::new(refused.kind(), refused.to_string())
}

/// A variable as the prelude makes its object: its name, its serial, and its owner's key (`None` for the console's).
fn found(name: &str, serial: u64, owner: Owner) -> ScriptValue {
    ScriptValue::Tuple(vec![
        ScriptValue::text(name),
        ScriptValue::Data(KeptValue::Integer(serial as i64)),
        match owner {
            Owner::Console => ScriptValue::None,
            Owner::Player(key) => ScriptValue::Text(key.to_string()),
        },
    ])
}

/// Answers one call of a function of [`FUNCTIONS`] for `asker`, at the time `now` of the world. `may_create` says
/// whether they may make a variable, or why not; it is asked only of one who tries.
pub(crate) fn answer(
    store: &mut SharedVariables,
    asker: &Asker,
    call: &ScriptCall,
    now: u64,
    may_create: impl FnOnce() -> Result<(), ScriptError>,
) -> Result<ScriptValue, ScriptError> {
    let wrong = || {
        ScriptError::new(
            ErrorKind::Type,
            format!("{} was given arguments it does not take", call.function),
        )
    };
    store.usable().map_err(refused)?;
    let data: Vec<&KeptValue> = call
        .arguments
        .iter()
        .map(|argument| match argument {
            ScriptValue::Data(value) => Ok(value),
            _ => Err(wrong()),
        })
        .collect::<Result<_, _>>()?;
    let name = |value: &KeptValue| match value {
        KeptValue::Text(name) => Ok(name.clone()),
        _ => Err(ScriptError::new(
            ErrorKind::Type,
            "a shared variable is named by a text",
        )),
    };
    let serial = |value: &KeptValue| match value {
        KeptValue::Integer(serial) => u64::try_from(*serial).map_err(|_| wrong()),
        _ => Err(wrong()),
    };
    match (call.function.as_str(), data.as_slice()) {
        (ALL, []) => Ok(ScriptValue::List(
            store
                .listed(asker, now)
                .map(|(name, serial, owner)| found(name, serial, owner))
                .collect(),
        )),
        (FIND, [wanted]) => {
            let wanted = name(wanted)?;
            let (serial, owner) = store.find(&wanted).map_err(refused)?;
            Ok(found(&wanted, serial, owner))
        }
        (CREATE, [wanted, value]) => {
            let wanted = name(wanted)?;
            may_create()?;
            let serial = store
                .create(asker, &wanted, (*value).clone())
                .map_err(refused)?;
            Ok(found(&wanted, serial, asker.owner))
        }
        (GET, [wanted, number]) => store
            .read(asker, &name(wanted)?, serial(number)?, now)
            .map(|value| ScriptValue::Data(value.clone()))
            .map_err(refused),
        (SET, [wanted, number, value]) => store
            .write(
                asker,
                &name(wanted)?,
                serial(number)?,
                (*value).clone(),
                now,
            )
            .map(|()| ScriptValue::None)
            .map_err(refused),
        (DELETE, [wanted, number]) => store
            .delete(asker, &name(wanted)?, serial(number)?)
            .map(|()| ScriptValue::None)
            .map_err(refused),
        _ => Err(wrong()),
    }
}
