//! The variables the server keeps for scripts to share (`docs/specs/scripting-sharing-review.md`): their values, whose
//! they are, and who else may read, write or share them. The store is the one the shared functions use too
//! ([`crate::shared_store`]); this is what makes it a store of values.

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use script_host::KeptValue;

pub(crate) use crate::shared_store::{Asker, Refused, Verb};
use crate::shared_store::{Kind, Payload, SharedStore};

#[cfg(test)]
use crate::{rules::Subject, scripts::Owner};

/// How many shared variables one owner may have.
pub(crate) const VARIABLES_PER_OWNER: usize = 100;
/// What all of one owner's variables may hold, and one of them, by [`KeptValue::room`].
pub(crate) const OWNER_ROOM: usize = 256 * 1024;
pub(crate) const VARIABLE_ROOM: usize = 64 * 1024;
#[cfg(test)]
pub(crate) use crate::shared_store::ENTRIES_PER_ITEM as ENTRIES_PER_VARIABLE;

impl Payload for KeptValue {
    const KIND: Kind = Kind {
        noun: "variable",
        section: "engine:shared_variables",
        verbs: &Verb::OF_A_VARIABLE,
        per_owner: VARIABLES_PER_OWNER,
        owner_room: OWNER_ROOM,
        item_room: VARIABLE_ROOM,
    };

    fn room(&self) -> usize {
        KeptValue::room(self)
    }

    fn write(&self, writer: &mut ByteWriter) {
        KeptValue::write(self, writer);
    }

    fn read(reader: &mut ByteReader<'_>) -> Result<Self, DecodeError> {
        KeptValue::read(reader)
    }
}

/// Every shared variable of a server.
pub(crate) type SharedVariables = SharedStore<KeptValue>;

impl SharedVariables {
    /// What a variable holds, for one who may read it.
    pub(crate) fn read(
        &self,
        asker: &Asker,
        name: &str,
        serial: u64,
        now: u64,
    ) -> Result<&KeptValue, Refused> {
        self.read_with(asker, name, serial, Verb::Read, now)
    }

    /// Changes what a variable holds, for one who may write it.
    pub(crate) fn write(
        &mut self,
        asker: &Asker,
        name: &str,
        serial: u64,
        value: KeptValue,
        now: u64,
    ) -> Result<(), Refused> {
        self.write_with(asker, name, serial, Verb::Write, value, now)
    }
}

#[cfg(test)]
mod tests;
