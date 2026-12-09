use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use pack_archive::Hash;
use voxel_space::{BrickBox, LevelIndex};

use crate::error::ProtocolError;
use crate::packs::MAXIMUM_PACKS;
use crate::types::PlayerKey;
use crate::wire::{
    read_brick_box, read_free_regions, read_level, write_brick_box, write_free_regions, write_level,
};
use crate::{MAXIMUM_CHAT_LENGTH, MAXIMUM_COMMAND_LENGTH, MAXIMUM_SCRIPT_LENGTH};

const KIND_HELLO: u8 = 1;
const KIND_SET_INTEREST: u8 = 2;
const KIND_GAME_MESSAGE: u8 = 3;
const KIND_GOODBYE: u8 = 4;
const KIND_COMMAND: u8 = 5;
const KIND_PROVE: u8 = 6;
const KIND_REQUEST_PACKS: u8 = 7;
const KIND_CHAT: u8 = 8;

/// The most bytes of a name a player may ask for. (The server makes a valid nickname of it; this only bounds what it reads.)
const MAXIMUM_ASKED_NICKNAME_BYTES: usize = 256;

/// Sent from a client to the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientMessage {
    /// The first message on a connection.
    Hello {
        protocol_version: u32,
        /// Which game the client is running, such as `voxunami_cave:game`. A server refuses clients
        /// of another game.
        game: NamespacedId,
        /// Who the player is. The server answers with a [`ServerMessage::Challenge`](crate::ServerMessage::Challenge)
        /// and does not go on until the player has proved they hold the private key.
        player_key: PlayerKey,
        /// What the player would like to be called. The server makes a valid, unused nickname of it and says which in the
        /// welcome; nothing is ever decided by it.
        nickname: String,
    },
    /// The answer to a challenge: the signature, by the key in the `Hello`, of the login the challenge
    /// names (see the `identity` crate for what is signed).
    Prove { signature: [u8; 64] },
    /// What the client wants to watch of one level, until the next `SetInterest`: `region`, round its body, and the `free` regions of viewpoints that have no body (a map
    /// kept ready at another place, `docs/specs/viewpoints-spec.md`, 6.3), at most [`crate::MAXIMUM_FREE_REGIONS`] of them. The server sends what is in all of them, the edited bricks
    /// of the level's own terrain and which generator made each part, and keeps the client up to date on it. What is in `region` is all it is sent besides: the
    /// entities, the ships (nearly) and the messages of the game that reach a place go to the client's body only. A free region **changes nothing in the world** (the
    /// server does not give a part of it the generator it has none of, as it does for `region`: the server says which generator it would have), and the server may
    /// refuse a list that watches more than it allows.
    SetInterest {
        level: LevelIndex,
        region: BrickBox,
        free: Vec<BrickBox>,
    },
    /// A message for the game or one of its plugins.
    GameMessage {
        kind: NamespacedId,
        payload: Vec<u8>,
    },
    /// The client is leaving. Closing the connection means the same.
    Goodbye,
    /// A line of text the player typed as a command, such as `/level go nether`. At most
    /// [`MAXIMUM_COMMAND_LENGTH`] bytes (code, which starts with `>`, [`MAXIMUM_SCRIPT_LENGTH`]). The game's server logic decides what it means and answers
    /// with a `CommandReply`.
    Command { text: String },
    /// A line of chat for every player: at most [`MAXIMUM_CHAT_LENGTH`] bytes.
    Chat { text: String },
    /// The packs of the server's list that this client does not have, by root hash: at least one and at most [`MAXIMUM_PACKS`], each once. The server answers with
    /// the pack's archive in `PackChunk`s. (Protocol version 13.)
    RequestPacks { roots: Vec<Hash> },
}

impl ClientMessage {
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        match self {
            Self::Hello {
                protocol_version,
                game,
                player_key,
                nickname,
            } => {
                writer.write_u8(KIND_HELLO);
                writer.write_u32(*protocol_version);
                writer.write_identifier(game);
                writer.write_raw(player_key.bytes());
                writer.write_string(nickname);
            }
            Self::Prove { signature } => {
                writer.write_u8(KIND_PROVE);
                writer.write_raw(signature);
            }
            Self::SetInterest {
                level,
                region,
                free,
            } => {
                writer.write_u8(KIND_SET_INTEREST);
                write_level(&mut writer, *level);
                write_brick_box(&mut writer, *region);
                write_free_regions(&mut writer, free);
            }
            Self::GameMessage { kind, payload } => {
                writer.write_u8(KIND_GAME_MESSAGE);
                writer.write_identifier(kind);
                writer.write_bytes(payload);
            }
            Self::Goodbye => writer.write_u8(KIND_GOODBYE),
            Self::Command { text } => {
                writer.write_u8(KIND_COMMAND);
                writer.write_string(text);
            }
            Self::Chat { text } => {
                writer.write_u8(KIND_CHAT);
                writer.write_string(text);
            }
            Self::RequestPacks { roots } => {
                writer.write_u8(KIND_REQUEST_PACKS);
                writer.write_varint(roots.len() as u64);
                for root in roots {
                    writer.write_raw(root.as_bytes());
                }
            }
        }
        writer.into_bytes()
    }

    pub fn decode(frame: &[u8]) -> Result<Self, ProtocolError> {
        let mut reader = ByteReader::new(frame);
        let message = match reader.read_u8().map_err(|_| ProtocolError::EmptyFrame)? {
            KIND_HELLO => Self::Hello {
                protocol_version: reader.read_u32()?,
                game: reader.read_identifier()?,
                player_key: PlayerKey::new(
                    reader.read_raw(32)?.try_into().expect("32 bytes were read"),
                ),
                nickname: {
                    let nickname = reader.read_string()?;
                    if nickname.len() > MAXIMUM_ASKED_NICKNAME_BYTES {
                        return Err(DecodeError::Invalid("a nickname asked for is too long").into());
                    }
                    nickname.to_owned()
                },
            },
            KIND_PROVE => Self::Prove {
                signature: reader.read_raw(64)?.try_into().expect("64 bytes were read"),
            },
            KIND_SET_INTEREST => Self::SetInterest {
                level: read_level(&mut reader)?,
                region: read_brick_box(&mut reader)?,
                free: read_free_regions(&mut reader)?,
            },
            KIND_GAME_MESSAGE => Self::GameMessage {
                kind: reader.read_identifier()?,
                payload: reader.read_bytes()?.to_vec(),
            },
            KIND_GOODBYE => Self::Goodbye,
            KIND_COMMAND => {
                let text = reader.read_string()?;
                let longest = if text.trim_start().starts_with('>') {
                    MAXIMUM_SCRIPT_LENGTH
                } else {
                    MAXIMUM_COMMAND_LENGTH
                };
                if text.len() > longest {
                    return Err(DecodeError::Invalid("a command is too long").into());
                }
                Self::Command {
                    text: text.to_owned(),
                }
            }
            KIND_CHAT => {
                let text = reader.read_string()?;
                if text.len() > MAXIMUM_CHAT_LENGTH {
                    return Err(DecodeError::Invalid("a line of chat is too long").into());
                }
                Self::Chat {
                    text: text.to_owned(),
                }
            }
            KIND_REQUEST_PACKS => {
                let count = reader.read_count(32)?;
                if count == 0 || count > MAXIMUM_PACKS {
                    return Err(DecodeError::Invalid(
                        "a request names no pack or more packs than a server may have",
                    )
                    .into());
                }
                let mut roots: Vec<Hash> = Vec::with_capacity(count);
                for _ in 0..count {
                    let root = Hash::from_bytes(
                        reader.read_raw(32)?.try_into().expect("32 bytes were read"),
                    );
                    if roots.contains(&root) {
                        return Err(DecodeError::Invalid("a pack is requested twice").into());
                    }
                    roots.push(root);
                }
                Self::RequestPacks { roots }
            }
            unknown => return Err(ProtocolError::UnknownMessageKind(unknown)),
        };
        reader.finish()?;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use voxel_space::BrickCoordinate;

    use super::*;

    fn id(text: &str) -> NamespacedId {
        text.parse().unwrap()
    }

    fn samples() -> Vec<ClientMessage> {
        vec![
            ClientMessage::Hello {
                protocol_version: 7,
                game: id("voxunami_cave:game"),
                player_key: PlayerKey::new([9; 32]),
                nickname: "Alex".to_owned(),
            },
            ClientMessage::Hello {
                protocol_version: 7,
                game: id("voxunami_cave:game"),
                player_key: PlayerKey::new([9; 32]),
                nickname: "a name with spaces, {braces} and é".to_owned(),
            },
            ClientMessage::Chat {
                text: "hello everyone".to_owned(),
            },
            ClientMessage::Prove {
                signature: [200; 64],
            },
            ClientMessage::SetInterest {
                level: LevelIndex::new(2),
                region: BrickBox::around(BrickCoordinate::new(-3, 0, 12), 4),
                free: Vec::new(),
            },
            ClientMessage::SetInterest {
                level: LevelIndex::new(2),
                region: BrickBox::around(BrickCoordinate::new(-3, 0, 12), 4),
                free: vec![
                    BrickBox::around(BrickCoordinate::new(5_000, -20, 0), 16),
                    BrickBox::around(BrickCoordinate::new(-90_000, 4, 4), 1),
                ],
            },
            ClientMessage::GameMessage {
                kind: id("voxunami_cave:place_block"),
                payload: vec![1, 2, 3, 255],
            },
            ClientMessage::GameMessage {
                kind: id("x:y"),
                payload: Vec::new(),
            },
            ClientMessage::Goodbye,
            ClientMessage::Command {
                text: "/level go nether".to_owned(),
            },
            ClientMessage::Command {
                text: String::new(),
            },
            ClientMessage::RequestPacks {
                roots: vec![Hash::of(b"one")],
            },
            ClientMessage::RequestPacks {
                roots: vec![
                    Hash::of(b"one"),
                    Hash::from_bytes([0; 32]),
                    Hash::from_bytes([255; 32]),
                ],
            },
        ]
    }

    #[test]
    fn a_request_for_packs_has_its_layout_pinned_and_refuses_none_twice_and_too_many() {
        let mut request = vec![7, 2];
        request.extend([1; 32]);
        request.extend([2; 32]);
        assert_eq!(
            ClientMessage::RequestPacks {
                roots: vec![Hash::from_bytes([1; 32]), Hash::from_bytes([2; 32])]
            }
            .encode(),
            request
        );
        let refused = |roots: Vec<Hash>| {
            matches!(
                ClientMessage::decode(&ClientMessage::RequestPacks { roots }.encode()),
                Err(ProtocolError::Malformed(DecodeError::Invalid(_)))
            )
        };
        assert!(refused(Vec::new()));
        assert!(refused(vec![Hash::of(b"x"), Hash::of(b"x")]));
        let many = |count: usize| -> Vec<Hash> {
            (0..count)
                .map(|number| Hash::of(&number.to_le_bytes()))
                .collect()
        };
        assert!(refused(many(MAXIMUM_PACKS + 1)));
        assert!(!refused(many(MAXIMUM_PACKS)));
    }

    #[test]
    fn every_message_survives_encoding() {
        for message in samples() {
            assert_eq!(ClientMessage::decode(&message.encode()), Ok(message));
        }
    }

    #[test]
    fn the_wire_layout_is_pinned() {
        // Changing this layout needs a new protocol version.
        assert_eq!(ClientMessage::Goodbye.encode(), [4]);
        let mut hello = vec![1, 1, 0, 0, 0, 3, b'a', b':', b'b'];
        hello.extend([7; 32]);
        hello.extend([2, b'A', b'l']);
        assert_eq!(
            ClientMessage::Hello {
                protocol_version: 1,
                game: id("a:b"),
                player_key: PlayerKey::new([7; 32]),
                nickname: "Al".to_owned(),
            }
            .encode(),
            hello
        );
        let mut prove = vec![6];
        prove.extend([5; 64]);
        assert_eq!(ClientMessage::Prove { signature: [5; 64] }.encode(), prove);
        assert_eq!(
            ClientMessage::SetInterest {
                level: LevelIndex::new(3),
                region: BrickBox::new(
                    BrickCoordinate::new(-1, 0, 2),
                    BrickCoordinate::new(3, 4, 5)
                )
                .unwrap(),
                free: Vec::new(),
            }
            .encode(),
            [2, 3, 1, 1, 0, 1, 4, 1, 6, 1, 8, 1, 10, 0]
        );
        // The free regions come after the region, as a count and then boxes.
        assert_eq!(
            ClientMessage::SetInterest {
                level: LevelIndex::new(3),
                region: BrickBox::around(BrickCoordinate::ORIGIN, 0),
                free: vec![BrickBox::around(BrickCoordinate::ORIGIN, 0)],
            }
            .encode(),
            [2, 3, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            ClientMessage::Command {
                text: "/x".to_owned()
            }
            .encode(),
            [5, 2, b'/', b'x']
        );
        assert_eq!(
            ClientMessage::GameMessage {
                kind: id("a:b"),
                payload: vec![9]
            }
            .encode(),
            [3, 3, b'a', b':', b'b', 1, 9]
        );
        assert_eq!(
            ClientMessage::Chat {
                text: "hi".to_owned()
            }
            .encode(),
            [8, 2, b'h', b'i']
        );
    }

    #[test]
    fn a_line_of_chat_may_be_as_long_as_the_limit_and_no_longer() {
        let longest = ClientMessage::Chat {
            text: "a".repeat(MAXIMUM_CHAT_LENGTH),
        };
        assert_eq!(ClientMessage::decode(&longest.encode()), Ok(longest));
        let too_long = ClientMessage::Chat {
            text: "a".repeat(MAXIMUM_CHAT_LENGTH + 1),
        };
        assert!(ClientMessage::decode(&too_long.encode()).is_err());
    }

    #[test]
    fn a_nickname_asked_for_is_read_up_to_a_bound_and_no_further() {
        let hello = |nickname: String| ClientMessage::Hello {
            protocol_version: 1,
            game: id("a:b"),
            player_key: PlayerKey::new([7; 32]),
            nickname,
        };
        let longest = hello("é".repeat(MAXIMUM_ASKED_NICKNAME_BYTES / 2));
        assert_eq!(ClientMessage::decode(&longest.encode()), Ok(longest));
        assert!(
            ClientMessage::decode(&hello("a".repeat(MAXIMUM_ASKED_NICKNAME_BYTES + 1)).encode())
                .is_err()
        );
    }

    #[test]
    fn damaged_frames_are_errors_not_panics() {
        assert_eq!(ClientMessage::decode(&[]), Err(ProtocolError::EmptyFrame));
        assert_eq!(
            ClientMessage::decode(&[99]),
            Err(ProtocolError::UnknownMessageKind(99))
        );
        let mut trailing = ClientMessage::Goodbye.encode();
        trailing.push(0);
        assert_eq!(
            ClientMessage::decode(&trailing),
            Err(ProtocolError::Malformed(DecodeError::TrailingBytes(1)))
        );
        // A box whose corners are the wrong way round.
        assert!(ClientMessage::decode(&[2, 0, 6, 0, 0, 0, 0, 0, 0]).is_err());
        // A free region whose corners are the wrong way round (its first corner is above its second in x), and more regions than a message may hold.
        assert_eq!(
            ClientMessage::decode(&[2, 0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 0, 0, 0, 0, 0]),
            Err(ProtocolError::Malformed(DecodeError::Invalid(
                "a brick box has its minimum corner above its maximum"
            )))
        );
        let around = |at: i128| BrickBox::around(BrickCoordinate::new(at, 0, 0), 1);
        let holding = |count: usize| ClientMessage::SetInterest {
            level: LevelIndex::MAIN,
            region: around(0),
            free: (0..count as i128).map(around).collect(),
        };
        let most = holding(crate::MAXIMUM_FREE_REGIONS);
        assert_eq!(ClientMessage::decode(&most.encode()), Ok(most));
        assert_eq!(
            ClientMessage::decode(&holding(crate::MAXIMUM_FREE_REGIONS + 1).encode()),
            Err(ProtocolError::Malformed(DecodeError::Invalid(
                "too many free regions"
            )))
        );
        // A level number too large for a level, and a command that is too long or not text.
        assert!(
            ClientMessage::decode(&[2, 0xFF, 0xFF, 0xFF, 0xFF, 0x1F, 0, 0, 0, 0, 0, 0]).is_err()
        );
        let longest = ClientMessage::Command {
            text: "a".repeat(MAXIMUM_COMMAND_LENGTH),
        };
        assert_eq!(ClientMessage::decode(&longest.encode()), Ok(longest));
        let too_long = ClientMessage::Command {
            text: "a".repeat(MAXIMUM_COMMAND_LENGTH + 1),
        };
        assert_eq!(
            ClientMessage::decode(&too_long.encode()),
            Err(ProtocolError::Malformed(DecodeError::Invalid(
                "a command is too long"
            )))
        );
        assert!(ClientMessage::decode(&[5, 1, 0xFF]).is_err());
        // Code may be longer than a command: a whole script is one message.
        for start in [">", "  >\n"] {
            let script = ClientMessage::Command {
                text: format!(
                    "{start}{}",
                    "a".repeat(crate::MAXIMUM_SCRIPT_LENGTH - start.len())
                ),
            };
            assert_eq!(ClientMessage::decode(&script.encode()), Ok(script));
            let longer = ClientMessage::Command {
                text: format!("{start}{}", "a".repeat(crate::MAXIMUM_SCRIPT_LENGTH)),
            };
            assert!(ClientMessage::decode(&longer.encode()).is_err());
        }
        for message in samples() {
            let frame = message.encode();
            for length in 0..frame.len() {
                assert!(
                    ClientMessage::decode(&frame[..length]).is_err(),
                    "{message:?} truncated to {length}"
                );
            }
        }
    }

    proptest! {
        #[test]
        fn decoding_arbitrary_bytes_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..80)) {
            let _ = ClientMessage::decode(&bytes);
        }

        #[test]
        fn game_messages_round_trip(payload in proptest::collection::vec(any::<u8>(), 0..200)) {
            let message = ClientMessage::GameMessage { kind: id("game:kind"), payload };
            prop_assert_eq!(ClientMessage::decode(&message.encode()), Ok(message));
        }
    }
}
