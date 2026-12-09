//! The two messages of a hole the window has to wait for: `{.command {/server}}` cannot be run by either side alone, so the
//! window asks the server to run the inner line, waits for what it gives, and goes on with its own (scripting-spec.md, S11).
//! They are the engine's own messages, carried as game messages, so a recording holds the answers in the order they came.

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use line_language::CommandValue;
use namespaced_id::NamespacedId;
use protocol::{MAXIMUM_COMMAND_LENGTH, Message};

fn kind(name: &str) -> NamespacedId {
    name.parse().expect("constant identifier is valid")
}

/// The window asks the server to run the line of a hole and say what came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoleRequest {
    /// The window's own number for the request, which the answer repeats.
    pub request: u32,
    /// The line, `/` and all: at most [`MAXIMUM_COMMAND_LENGTH`] bytes.
    pub line: String,
}

impl Message for HoleRequest {
    fn kind() -> NamespacedId {
        kind("engine:hole_request")
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_varint(u64::from(self.request));
        writer.write_string(&self.line);
        writer.into_bytes()
    }

    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let request = read_request(&mut reader)?;
        let line = reader.read_string()?;
        if line.len() > MAXIMUM_COMMAND_LENGTH {
            return Err(DecodeError::Invalid("the line of a hole is too long"));
        }
        let line = line.to_owned();
        reader.finish()?;
        Ok(Self { request, line })
    }

    fn samples() -> Vec<Self> {
        vec![
            Self {
                request: 0,
                line: "/level".to_owned(),
            },
            Self {
                request: u32::MAX,
                line: format!("/{}", "a".repeat(MAXIMUM_COMMAND_LENGTH - 1)),
            },
        ]
    }
}

/// What came of a [`HoleRequest`]: what the command gave, or why it failed. What the command replied besides was sent as the
/// replies of any command are.
#[derive(Clone, Debug, PartialEq)]
pub struct HoleAnswer {
    pub request: u32,
    pub outcome: Result<CommandValue, String>,
}

impl Message for HoleAnswer {
    fn kind() -> NamespacedId {
        kind("engine:hole_answer")
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_varint(u64::from(self.request));
        match &self.outcome {
            Ok(value) => {
                writer.write_u8(1);
                value.encode(&mut writer);
            }
            Err(message) => {
                writer.write_u8(0);
                writer.write_string(message);
            }
        }
        writer.into_bytes()
    }

    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let request = read_request(&mut reader)?;
        let outcome = match reader.read_u8()? {
            1 => Ok(CommandValue::decode(&mut reader)?),
            0 => Err(reader.read_string()?.to_owned()),
            _ => return Err(DecodeError::Invalid("an answer neither gave nor failed")),
        };
        reader.finish()?;
        Ok(Self { request, outcome })
    }

    fn samples() -> Vec<Self> {
        vec![
            Self {
                request: 1,
                outcome: Ok(CommandValue::None),
            },
            Self {
                request: 70_000,
                outcome: Ok(CommandValue::List(vec![
                    CommandValue::Text("Alex".to_owned()),
                    CommandValue::Integer(-3),
                    CommandValue::Float(0.5),
                    CommandValue::Bool(true),
                ])),
            },
            Self {
                request: u32::MAX,
                outcome: Err("there is no ship".to_owned()),
            },
        ]
    }
}

fn read_request(reader: &mut ByteReader<'_>) -> Result<u32, DecodeError> {
    u32::try_from(reader.read_varint()?)
        .map_err(|_| DecodeError::Invalid("the number of a request is too large"))
}

#[cfg(test)]
mod tests {
    use protocol::check_message;

    use super::*;

    #[test]
    fn the_messages_of_a_hole_round_trip() {
        check_message::<HoleRequest>().unwrap();
        check_message::<HoleAnswer>().unwrap();
    }

    #[test]
    fn a_line_longer_than_a_command_may_be_is_not_read() {
        let long = HoleRequest {
            request: 1,
            line: "a".repeat(MAXIMUM_COMMAND_LENGTH + 1),
        };
        assert!(HoleRequest::decode(&long.encode()).is_err());
    }
}
