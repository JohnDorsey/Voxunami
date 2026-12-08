//! The functions the server keeps for scripts to share (`docs/specs/scripting-functions-review.md`): the source of each,
//! whose it is, and who else may call it, change it or share it. It is the store of the shared variables
//! ([`crate::shared_store`]) with a function's source for what it holds.

use binary_codec::{ByteReader, ByteWriter, DecodeError};

use crate::shared_store::{Kind, Payload, SharedStore, Verb};

#[cfg(test)]
use crate::{rules::Subject, scripts::Owner, shared_store::Refused};

/// How many shared functions one owner may have, what their sources hold together, and one of them (F12).
pub(crate) const FUNCTIONS_PER_OWNER: usize = 100;
pub(crate) const OWNER_FUNCTION_ROOM: usize = 256 * 1024;
pub(crate) const FUNCTION_ROOM: usize = 16 * 1024;

/// What a shared function is: the definition of it, as its owner's session saved it (`def home(): ...`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FunctionSource(pub String);

impl Payload for FunctionSource {
    const KIND: Kind = Kind {
        noun: "function",
        section: "engine:shared_functions",
        verbs: &Verb::OF_A_FUNCTION,
        per_owner: FUNCTIONS_PER_OWNER,
        owner_room: OWNER_FUNCTION_ROOM,
        item_room: FUNCTION_ROOM,
    };

    fn room(&self) -> usize {
        self.0.len()
    }

    fn write(&self, writer: &mut ByteWriter) {
        writer.write_string(&self.0);
    }

    fn read(reader: &mut ByteReader<'_>) -> Result<Self, DecodeError> {
        Ok(Self(reader.read_string()?.to_owned()))
    }
}

/// Every shared function of a server.
pub(crate) type SharedFunctions = SharedStore<FunctionSource>;

#[cfg(test)]
mod tests;
