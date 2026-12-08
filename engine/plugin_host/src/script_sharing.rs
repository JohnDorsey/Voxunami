//! The server's side of the shared variables a script uses (`shared.py`): the calls `_shared_...`, answered from the
//! store as the one the script runs as. Their arguments arrive as plain data (`ScriptSession::giving_data_to`).

use std::collections::BTreeSet;

use script_host::{ErrorKind, KeptValue, ScriptCall, ScriptError, ScriptValue};

use crate::function_powers::Loan;
use crate::scripts::Owner;
use crate::shared_variables::{Asker, Refused, SharedVariables, Verb};

/// The global of the prelude that `server.shared_variables` is.
pub(crate) const OFFERED: &str = "_shared_variables";

pub(crate) const ALL: &str = "_shared_all";
pub(crate) const FIND: &str = "_shared_find";
pub(crate) const CREATE: &str = "_shared_create";
pub(crate) const GET: &str = "_shared_get";
pub(crate) const SET: &str = "_shared_set";
pub(crate) const DELETE: &str = "_shared_delete";
/// `variable.may(player, verb)`, which the host answers: it needs to know of players and their groups.
pub(crate) const MAY: &str = "_shared_may";

/// The function of the prelude's that gives the player who owns a variable, from the key the record keeps: `None` for the
/// console. It is answered while a record is put back too, since the game needs nothing but the key to answer it.
pub(crate) const OWNER: &str = "_shared_owner";

/// The kinds of the prelude's objects a session's record keeps (the functions' are in `script_functions`), and the function
/// of the prelude that writes the statement that makes one again.
pub(crate) const KEPT_KINDS: [&str; 2] = ["SharedVariable", "_SharedVariables"];
pub(crate) const KEPT_AS: &str = "_shared_kept";

/// Every function the server answers for shared variables.
pub(crate) const FUNCTIONS: [&str; 7] = [ALL, FIND, CREATE, GET, SET, DELETE, MAY];

fn refused(refused: Refused) -> ScriptError {
    ScriptError::new(refused.kind(), refused.to_string())
}

/// A variable as the prelude makes its object: its name, its serial, and its owner as the player they are
/// (`handle_of_owner`).
fn found(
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

/// What the shared function that is running was lent, and who its owner is as the store sees them: a loan is worth what
/// they could hand on at the time (`scripting-functions-review.md` F6).
pub(crate) struct Lent<'a> {
    pub lender: Asker,
    pub loans: &'a BTreeSet<Loan>,
}

/// The refusal of what a button's function was not lent.
fn only_what_was_lent() -> ScriptError {
    ScriptError::new(
        ErrorKind::Permission,
        "a function run by a button reaches only the shared variables it was lent",
    )
}

/// Who a read or a write of a variable is done as: the one who runs the script, or, where they may not and the function
/// they are in was lent it, the function's owner. A refusal is thus always said of the one who runs the script. With
/// `only_lent` (a function run by a button) it is the owner by a loan, or nobody.
fn doing_as<'a>(
    store: &SharedVariables,
    asker: &'a Asker,
    lent: Option<&'a Lent<'_>>,
    (name, serial, verb): (&str, u64, Verb),
    only_lent: bool,
    now: u64,
) -> Result<&'a Asker, ScriptError> {
    if !only_lent && store.may(asker, name, serial, verb, now) {
        return Ok(asker);
    }
    let of_this = |loan: &Loan| loan.variable == name && loan.serial == serial && loan.verb == verb;
    match lent {
        Some(lent)
            if lent.loans.iter().any(of_this)
                && store.may_pass_on(&lent.lender, name, serial, verb, now) =>
        {
            Ok(&lent.lender)
        }
        _ if only_lent => Err(only_what_was_lent()),
        _ => Ok(asker),
    }
}

/// Answers one call of a function of [`FUNCTIONS`] but [`MAY`] for `asker`, at the time `now` of the world. `may_create` says
/// whether they may make a variable, or why not; it is asked only of one who tries. `handle_of_owner` makes the player
/// that an owner is, as the script holds them.
pub(crate) fn answer(
    store: &mut SharedVariables,
    (asker, lent, only_lent): (&Asker, Option<&Lent<'_>>, bool),
    call: &ScriptCall,
    now: u64,
    may_create: impl FnOnce() -> Result<(), ScriptError>,
    handle_of_owner: &dyn Fn(Owner) -> ScriptValue,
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
    if only_lent && !matches!(call.function.as_str(), FIND | GET | SET) {
        return Err(only_what_was_lent());
    }
    match (call.function.as_str(), data.as_slice()) {
        (ALL, []) => Ok(ScriptValue::List(
            store
                .listed(asker, now)
                .map(|(name, serial, owner)| found(name, serial, owner, handle_of_owner))
                .collect(),
        )),
        (FIND, [wanted]) => {
            let wanted = name(wanted)?;
            let (serial, owner) = store.find(&wanted).map_err(refused)?;
            Ok(found(&wanted, serial, owner, handle_of_owner))
        }
        (CREATE, [wanted, value]) => {
            let wanted = name(wanted)?;
            may_create()?;
            let serial = store
                .create(asker, &wanted, (*value).clone())
                .map_err(refused)?;
            Ok(found(&wanted, serial, asker.owner, handle_of_owner))
        }
        (GET, [wanted, number]) => {
            let (wanted, serial) = (name(wanted)?, serial(number)?);
            let variable = (wanted.as_str(), serial, Verb::Read);
            let as_whom = doing_as(store, asker, lent, variable, only_lent, now)?;
            store
                .read(as_whom, &wanted, serial, now)
                .map(|value| ScriptValue::Data(value.clone()))
                .map_err(refused)
        }
        (SET, [wanted, number, value]) => {
            let (wanted, serial) = (name(wanted)?, serial(number)?);
            let variable = (wanted.as_str(), serial, Verb::Write);
            let as_whom = doing_as(store, asker, lent, variable, only_lent, now)?;
            store
                .write(as_whom, &wanted, serial, (*value).clone(), now)
                .map(|()| ScriptValue::None)
                .map_err(refused)
        }
        (DELETE, [wanted, number]) => store
            .delete(asker, &name(wanted)?, serial(number)?)
            .map(|()| ScriptValue::None)
            .map_err(refused),
        _ => Err(wrong()),
    }
}

#[cfg(test)]
mod tests;
