//! The shared variables in a world file: the section `engine:shared_variables`
//! (`docs/reference/world-file-format.md`). A section this build cannot read is left in the file as it is, and nothing is
//! shared while the server runs.

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use protocol::PlayerKey;
use script_host::KeptValue;
use world_storage::Section;

use super::{Entry, SharedVariables, TakenAway, Variable, Verb, is_a_name};
use crate::rules::Subject;
use crate::scripts::Owner;

const SECTION_VERSION: u32 = 1;

fn section_identifier() -> NamespacedId {
    "engine:shared_variables"
        .parse()
        .expect("the identifier is well formed")
}

impl SharedVariables {
    /// What a world's sections hold.
    pub(crate) fn load(sections: &[Section]) -> Self {
        let identifier = section_identifier();
        let Some(section) = sections
            .iter()
            .find(|section| section.identifier == identifier)
        else {
            return Self::default();
        };
        let read = (section.version == SECTION_VERSION)
            .then(|| read(&section.payload).ok())
            .flatten();
        match read {
            Some(store) => Self {
                in_the_world: true,
                ..store
            },
            None => Self {
                unreadable: true,
                ..Self::default()
            },
        }
    }

    /// The section a save of the world holds. `None` when the world's own is to stay as it is, or there never was
    /// anything to say.
    pub(crate) fn section(&self) -> Option<Section> {
        if self.unreadable || (self.last_serial == 0 && !self.in_the_world) {
            return None;
        }
        Some(Section {
            identifier: section_identifier(),
            version: SECTION_VERSION,
            payload: write(self),
        })
    }
}

fn write_owner(writer: &mut ByteWriter, owner: Owner) {
    match owner {
        Owner::Console => writer.write_u8(0),
        Owner::Player(key) => {
            writer.write_u8(1);
            writer.write_raw(key.bytes());
        }
    }
}

fn read_key(reader: &mut ByteReader<'_>) -> Result<PlayerKey, DecodeError> {
    let mut key = [0; 32];
    key.copy_from_slice(reader.read_raw(32)?);
    Ok(PlayerKey::new(key))
}

fn write(store: &SharedVariables) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.write_varint(store.last_serial);
    writer.write_varint(store.variables.len() as u64);
    for (name, variable) in &store.variables {
        writer.write_string(name);
        writer.write_varint(variable.serial);
        write_owner(&mut writer, variable.owner);
        variable.value.write(&mut writer);
        writer.write_varint(variable.entries.len() as u64);
        for ((subject, verb), entry) in &variable.entries {
            match subject {
                Subject::Everyone => writer.write_u8(0),
                Subject::Group(group) => {
                    writer.write_u8(1);
                    writer.write_string(group);
                }
                Subject::Player(key) => {
                    writer.write_u8(2);
                    writer.write_raw(key.bytes());
                }
            }
            writer.write_u8(match verb {
                Verb::Read => 0,
                Verb::Write => 1,
                Verb::Share => 2,
            });
            match entry {
                Entry::Granted { until: None } => writer.write_u8(0),
                Entry::Granted { until: Some(until) } => {
                    writer.write_u8(1);
                    writer.write_varint(*until);
                }
                Entry::TakenAway(note) => {
                    writer.write_u8(2);
                    writer.write_string(&note.by);
                    writer.write_varint(note.at);
                }
            }
        }
    }
    writer.into_bytes()
}

fn read(payload: &[u8]) -> Result<SharedVariables, DecodeError> {
    let mut reader = ByteReader::new(payload);
    let mut store = SharedVariables {
        last_serial: reader.read_varint()?,
        ..SharedVariables::default()
    };
    let count = reader.read_count(4)?;
    for _ in 0..count {
        let name = reader.read_string()?.to_owned();
        if !is_a_name(&name) {
            return Err(DecodeError::Invalid("a shared variable of no proper name"));
        }
        let serial = reader.read_varint()?;
        if serial > store.last_serial {
            return Err(DecodeError::Invalid(
                "a shared variable newer than the newest",
            ));
        }
        let owner = match reader.read_u8()? {
            0 => Owner::Console,
            1 => Owner::Player(read_key(&mut reader)?),
            _ => {
                return Err(DecodeError::Invalid(
                    "an unknown owner of a shared variable",
                ));
            }
        };
        let value = KeptValue::read(&mut reader)?;
        let mut variable = Variable {
            serial,
            owner,
            value,
            entries: Default::default(),
        };
        let entries = reader.read_count(3)?;
        for _ in 0..entries {
            let subject = match reader.read_u8()? {
                0 => Subject::Everyone,
                1 => Subject::Group(reader.read_string()?.to_owned()),
                2 => Subject::Player(read_key(&mut reader)?),
                _ => return Err(DecodeError::Invalid("an unknown subject of a grant")),
            };
            let verb = match reader.read_u8()? {
                0 => Verb::Read,
                1 => Verb::Write,
                2 => Verb::Share,
                _ => return Err(DecodeError::Invalid("an unknown verb of a grant")),
            };
            let entry = match reader.read_u8()? {
                0 => Entry::Granted { until: None },
                1 => Entry::Granted {
                    until: Some(reader.read_varint()?),
                },
                2 => Entry::TakenAway(TakenAway {
                    by: reader.read_string()?.to_owned(),
                    at: reader.read_varint()?,
                }),
                _ => return Err(DecodeError::Invalid("an unknown grant")),
            };
            if variable.entries.insert((subject, verb), entry).is_some() {
                return Err(DecodeError::Invalid("one grant written twice"));
            }
        }
        if store.variables.insert(name, variable).is_some() {
            return Err(DecodeError::Invalid("two shared variables of one name"));
        }
    }
    reader.finish()?;
    Ok(store)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back_and_a_cut_or_longer_one_is_refused() {
        let mut store = SharedVariables::default();
        let owner = crate::shared_variables::Asker {
            owner: Owner::Player(PlayerKey::new([7; 32])),
            groups: Default::default(),
            unrestricted: false,
        };
        let value = KeptValue::Dictionary(vec![(
            KeptValue::Text("a".to_owned()),
            KeptValue::Set(vec![KeptValue::Integer(-4)]),
        )]);
        let serial = store.create(&owner, "kept", value).unwrap();
        store
            .grant(&owner, "kept", Subject::Everyone, Verb::Read, Some(90), 0)
            .unwrap();
        let group = Subject::Group("red".to_owned());
        store
            .grant(&owner, "kept", group.clone(), Verb::Share, None, 0)
            .unwrap();
        store
            .revoke(&owner, "kept", &group, &[Verb::Share], "someone", 3)
            .unwrap();
        // a serial that was given and is free again is still not given anew
        let gone = store.create(&owner, "gone", KeptValue::None).unwrap();
        store.delete(&owner, "gone", gone).unwrap();
        let bytes = write(&store);
        assert_eq!(read(&bytes).unwrap(), store);
        let next = read(&bytes)
            .unwrap()
            .create(&owner, "next", KeptValue::None)
            .unwrap();
        assert!(next > gone, "{next} {gone}");
        assert!(serial < gone);
        for length in 0..bytes.len() {
            assert!(read(&bytes[..length]).is_err(), "{length}");
        }
        assert!(read(&[bytes.clone(), vec![0]].concat()).is_err());
    }
}
