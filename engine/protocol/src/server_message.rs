use std::sync::Arc;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use pack_archive::Hash;
use region_octree::BrickCube;
use voxel_grid::Brick;
use voxel_space::{
    BrickBox, BrickCoordinate, EntityPose, GridId, GridPose, LevelIndex, LocalVoxelIndex,
};

use crate::error::ProtocolError;
use crate::packs::{
    MAXIMUM_PACK_CHUNK, PackListing, maximum_pack_bytes, read_listings, write_listings,
};
use crate::types::{ClientId, EntityId, Nickname, PlayerKey, Tick};
use crate::wire::{
    read_brick_box, read_brick_coordinate, read_entity_pose, read_free_regions, read_grid,
    read_grid_pose, read_level, write_brick_box, write_brick_coordinate, write_entity_pose,
    write_free_regions, write_grid, write_grid_pose, write_level,
};
use crate::{MAXIMUM_CHAT_LENGTH, MAXIMUM_COMMAND_LENGTH};

const KIND_WELCOME: u8 = 1;
const KIND_INTEREST_CHANGED: u8 = 2;
const KIND_BRICK_CONTENTS: u8 = 3;
const KIND_VOXEL_EDITS: u8 = 4;
const KIND_GAME_MESSAGE: u8 = 5;
const KIND_TICK_COMPLETED: u8 = 6;
const KIND_DISCONNECTED: u8 = 7;
const KIND_COMMAND_REPLY: u8 = 8;
const KIND_ENTITIES_SPAWNED: u8 = 9;
const KIND_ENTITIES_CHANGED: u8 = 10;
const KIND_ENTITIES_DESPAWNED: u8 = 11;
const KIND_CHALLENGE: u8 = 12;
const KIND_GRIDS_SPAWNED: u8 = 13;
const KIND_GRIDS_CHANGED: u8 = 14;
const KIND_GRIDS_DESPAWNED: u8 = 15;
const KIND_PACKAGE_REPLACED: u8 = 16;
const KIND_PACKS: u8 = 17;
const KIND_PACK_CHUNK: u8 = 18;
const KIND_PLANET_MATERIALS: u8 = 19;
const KIND_MATERIALS_MET: u8 = 20;
const KIND_CHAT: u8 = 21;
const KIND_GRID_RAILS: u8 = 22;
const KIND_SKY_DATE_SET: u8 = 23;
const KIND_TIME_RATE_SET: u8 = 24;

/// The most slots a planet's set of materials may have: a message with more is malformed.
pub const MAXIMUM_MATERIAL_SLOTS: usize = 256;

/// What follows the pose of a ship that is told of: its bricks (all of them follow), a generator and an extent, or the box of a far ship.
const CONTENT_BRICKS: u8 = 0;
const CONTENT_GENERATED: u8 = 1;
const CONTENT_FAR: u8 = 2;

/// A player who spoke: who they are, and what they were called at the time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaker {
    pub key: PlayerKey,
    pub nickname: Nickname,
}

/// The server's answer to `Hello`: everything a client needs to start interpreting the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Welcome {
    pub protocol_version: u32,
    /// Which game the server runs; a recording uses it to find the game that can replay it.
    pub game: NamespacedId,
    /// The id the server gave this connection.
    pub client: ClientId,
    /// What the server made of the name the player asked for: valid, and not any other player's.
    pub nickname: Nickname,
    pub ticks_per_second: u32,
    /// The last tick the server completed before this client joined.
    pub tick: Tick,
    /// The sky date at that tick (`world_storage::WorldTimes::sky_date`): where the planets and the sun are, a tick of the world's clock that is saved with the world and
    /// goes on across a restart, and that may have been set. The client adds one for each tick it is told of, and places the planets on their rails and the sun by it.
    pub sky_date: i64,
    /// The calendar of the world's sky, if it has one (`world_storage::SkyCalendar`): the first and last second from time 0 that its dates are promised for. A client says
    /// dates by it.
    pub sky_calendar: Option<[i64; 2]>,
    /// A world file holding the world's shape without its contents (`WorldData::describe`): seed,
    /// registry tables, channels, and each level's name and generator setup. Loading it is how a
    /// client learns the numbering every brick and edit below uses, and which level each level
    /// number names (they are numbered in the file's order).
    pub world_description: Vec<u8>,
    /// What a client needs to show the world, which the protocol does not read: the game's package data (how every
    /// block looks, which channels the view reads). Sent in every welcome, so a recording carries it.
    pub package: Vec<u8>,
}

/// Which terrain generator produced the bricks of one aligned cube.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneratorAssignment {
    pub cube: BrickCube,
    /// An index into the world description's generator table, or `None` if no generator has been
    /// assigned to the cube.
    pub generator: Option<u32>,
}

/// One voxel set to a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoxelChange {
    pub voxel: LocalVoxelIndex,
    /// The channel's position in the world description's channel table.
    pub channel: u16,
    pub value: u32,
}

/// An entity a client has just been told of: what it is, where, and the components the server
/// replicates (each as the bytes its codec made, by identifier).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityState {
    pub id: EntityId,
    pub kind: NamespacedId,
    pub pose: EntityPose,
    pub components: Vec<(NamespacedId, Vec<u8>)>,
}

/// What changed about an entity a client already knows: its pose if that moved, and the replicated
/// components whose bytes changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityChange {
    pub id: EntityId,
    pub pose: Option<EntityPose>,
    pub components: Vec<(NamespacedId, Vec<u8>)>,
}

/// What makes the bricks of a ship that are not sent (a planet: Phase 39). The client generates them itself, as it does the terrain of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridTerrainState {
    /// An index into the world description's generator table, as in a `GeneratorAssignment`.
    pub generator: u32,
    /// The bricks the generator makes, in the ship's own coordinates; the ship has nothing generated outside it.
    pub extent: BrickBox,
}

/// What a client is sent of a ship, and so what it can draw of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridContent {
    /// Every brick of the ship follows as `BrickContents`: the ship is near, and drawn in bricks.
    Bricks,
    /// A ship with terrain (a planet): the bricks that are not sent are made by the generator, and only the edited ones follow.
    Generated(GridTerrainState),
    /// A ship that is far away: **no brick is ever sent** while it is told of like this, only the cells of its cubes as `CoarseNodes` messages of the game, which
    /// the client draws from afar. `bounds` are the bricks the ship occupies, in its own coordinates, so that the client knows where there can be anything. The ship
    /// is made near by being told of again as one with its bricks (see `GridsDespawned`).
    Far { bounds: BrickBox },
}

/// A ship a client has just been told of: which level it is in and where it is, and what it is sent of it (its bricks follow as `BrickContents` of the ship if the
/// content says so).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridState {
    /// Never the root grid of a level, which a client knows from the world description.
    pub id: GridId,
    pub level: LevelIndex,
    pub pose: GridPose,
    pub content: GridContent,
}

/// The most bytes a rail may have on the wire, as `world_storage::rail::encode_rail` writes it: a longer one is malformed. A rail of 128-bit elements is 78 to 155; that of a
/// natural body of the sky carries its computed series, up to some 50,000 (`docs/specs/time-warp-spec.md`, section 5).
pub const MAXIMUM_RAIL_LENGTH: usize = 256 * 1024;

/// What a client is told of how a ship moves: its rail, or that the server poses it again (`docs/specs/rail-messages-spec.md`, section 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridRail {
    /// A ship the client knows, never the root grid of a level.
    pub id: GridId,
    /// `Some`: the rail as `encode_rail` writes it (at most [`MAXIMUM_RAIL_LENGTH`] bytes), from which the client places the ship itself at the end of every tick, and the server sends
    /// no `GridsChanged` for it. `None`: the server poses the ship again.
    pub rail: Option<Vec<u8>>,
    /// Where the server has the ship at the end of this tick. A client that places the ship checks its own against it; for a ship whose rail has no orbit, its position is the one the
    /// client keeps.
    pub pose: GridPose,
}

/// A ship the client knows that moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridChange {
    pub id: GridId,
    pub pose: GridPose,
}

/// The entries a server appended to one registry: the registry's kind (such as a game's block registry) and the identifiers that now follow its last entry, in order. A
/// registry only grows, so the client gives each the next number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryAdditions {
    pub registry: NamespacedId,
    pub identifiers: Vec<NamespacedId>,
}

/// One material as a client is told of it: of a planet's set, or met somewhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownMaterial {
    /// The material's identifier, which is the name of its block.
    pub material: NamespacedId,
    /// Its visible traits and their values, in order of their names, none twice. (What the names and values mean is the generator's of materials.)
    pub traits: Vec<(NamespacedId, i64)>,
}

/// Sent from the server to a client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerMessage {
    /// The first message on a connection.
    Welcome(Welcome),
    /// The client now watches exactly `region` of `level` and the `free` regions (see [`ClientMessage::SetInterest`](crate::ClientMessage::SetInterest)): it should forget
    /// edited bricks outside all of them (all of them, if it was watching another level). For every part of them it was not already
    /// watching, `assignments` tells it which generator made the terrain (for a part of a free region that has no generator yet, the one it would have), and
    /// `BrickContents` for edited bricks follow.
    InterestChanged {
        level: LevelIndex,
        region: BrickBox,
        free: Vec<BrickBox>,
        assignments: Vec<GeneratorAssignment>,
    },
    /// The whole contents of an edited brick of a grid (the root grid of a level has the level's number), replacing whatever
    /// the client has for it. A brick that has never been edited is not sent: clients generate it. Every brick of a ship is
    /// sent, since nothing generates a ship's.
    BrickContents {
        grid: GridId,
        brick: BrickCoordinate,
        contents: Arc<Brick>,
    },
    /// Changes to a brick the client already has contents for.
    VoxelEdits {
        grid: GridId,
        brick: BrickCoordinate,
        changes: Vec<VoxelChange>,
        /// `Brick::content_digest` of the brick once the changes are applied, in the server's own
        /// numbering, so a client numbering things the same way can notice it has drifted.
        resulting_digest: u64,
    },
    /// A message for the game or one of its plugins.
    GameMessage {
        kind: NamespacedId,
        payload: Vec<u8>,
    },
    /// The tick is finished; everything since the previous `TickCompleted` belongs to it.
    TickCompleted { tick: Tick },
    /// The server is closing this connection, for the stated reason.
    Disconnected { reason: String },
    /// The answer to a `Command` this client sent: at most [`MAXIMUM_COMMAND_LENGTH`] bytes of text.
    CommandReply { text: String },
    /// A line of chat, for every player. (Protocol version 14.)
    Chat {
        /// Who said it, or `None` for the server itself (a notice that is not the answer to a command).
        speaker: Option<Speaker>,
        /// At most [`MAXIMUM_CHAT_LENGTH`] bytes.
        text: String,
    },
    /// Entities that came into the region the client watches (or were made in it), in order of id.
    /// (Protocol version 3.)
    EntitiesSpawned(Vec<EntityState>),
    /// Entities the client knows that moved or whose replicated components changed, in order of id.
    EntitiesChanged(Vec<EntityChange>),
    /// Entities the client knew that left the region it watches or no longer exist, in order of id.
    EntitiesDespawned(Vec<EntityId>),
    /// The answer to `Hello`: bytes the server has not used before, which the client signs to prove it holds the
    /// private key of the key it said it is. `Welcome` follows once it has. (Protocol version 4.)
    Challenge { nonce: [u8; 32] },
    /// Ships that came into the region the client watches (or were made in it), in order of id; each is followed in the same tick by
    /// the `BrickContents` of all its bricks. (Protocol version 6.)
    GridsSpawned(Vec<GridState>),
    /// Ships the client knows that moved, in order of id.
    GridsChanged(Vec<GridChange>),
    /// Ships the client knew that left the region it watches or no longer exist, in order of id. The client forgets their bricks.
    GridsDespawned(Vec<GridId>),
    /// Ships whose rail the client is told, or no longer told, in order of id; sent after the `GridsSpawned` of the same tick. (Protocol version 23.)
    GridRails(Vec<GridRail>),
    /// The sky date at the end of this tick (as `Welcome::sky_date`): sent as the first message of a tick whenever it is not the date of the last tick plus one (a date that
    /// was set, or a time warp). The client sets its date to it at `TickCompleted` in place of adding one. (Protocol version 23.)
    SkyDateSet { sky_date: i64 },
    /// How many ticks of the sky date a tick brings from now on (a time warp; 1 is the pace of play, 0 a stopped sky): the first message of the tick in which it changes, and
    /// to a client that joins while it is not 1, right after the welcome. The client adds it at `TickCompleted` in place of one, unless `SkyDateSet` says the date. (Protocol
    /// version 24.)
    TimeRateSet { rate: u64 },
    /// The package the client holds is replaced by this one, from this tick on, and the registries have the entries appended that are listed (registries in order of
    /// their kinds, none empty, no entry twice). The first message of a tick, so that what follows it in the tick is read with the new tables. A server swaps its own
    /// content at the start of the same tick (`docs/specs/package-replacement-spec.md`). (Protocol version 12.)
    PackageReplaced {
        appended: Vec<RegistryAdditions>,
        /// The package data as `Welcome::package` has it.
        package: Vec<u8>,
    },
    /// The packs this server has that a client keeps as files (the ones whose manifest does not say `"replicate": false`), in load order: **the whole list, which
    /// replaces the client's earlier one**. Sent right after the welcome if there are any, and at the start of the tick in which a replaced package changed the
    /// list. A client that lacks a pack asks for it with `RequestPacks` and is sent `PackChunk`s. (Protocol version 13.)
    ///
    /// `whole` says whether the list is **every pack the server runs**: when it is, the client can load the packs with its own copy of the loader and check that it
    /// makes the package the server sent; when it is not (a pack that says `"replicate": false`, or one the server was given in memory), the packs the client has are
    /// not all there is behind the server's package and there is nothing to check. A server that has no packs and runs only the game's own does not send the message
    /// at all, which a client reads as an empty list that is whole. (`whole` since protocol version 14.)
    Packs {
        listings: Vec<PackListing>,
        whole: bool,
    },
    /// A piece of the canonical archive of the pack whose root hash is `root`, that a client asked for: the bytes from `offset` on, at most
    /// [`MAXIMUM_PACK_CHUNK`] of them, in order. When the pieces add up to the size the list says, the client checks the archive against the pack's index and its
    /// root. (Protocol version 13.)
    PackChunk {
        root: Hash,
        offset: u64,
        bytes: Vec<u8>,
    },
    /// The materials of a planet, told to a client whose body has come near it (how near is the server's to say, not what the client watches), once: the planet by its
    /// name in the world, which is its terrain generator's in the table; the generator of materials it was given and that generator's version, by which a client draws
    /// their looks; and the material of each slot in order (at least one, at most [`MAXIMUM_MATERIAL_SLOTS`]). The client's own copy of the planet's generator is then
    /// to put these blocks in its slots. Their definitions are in the package already. (Protocol version 17.)
    PlanetMaterials {
        planet: NamespacedId,
        generator: NamespacedId,
        version: [u32; 3],
        slots: Vec<ShownMaterial>,
    },
    /// Materials a client is shown away from what would have told it of them (a block of one in a brick, a dropped one, a distant picture), told the first time: the
    /// generator of materials that made them and its version, by which a client draws their looks, and each material with its visible traits (at least one, at most
    /// [`MAXIMUM_MATERIAL_SLOTS`]). **No planet is named**: holding a block of a material must not lead to where it came from. (Protocol version 18.)
    MaterialsMet {
        generator: NamespacedId,
        version: [u32; 3],
        materials: Vec<ShownMaterial>,
    },
}

/// Whether `frame` is a `TickCompleted` message. Recorders use it to know when a tick ends without
/// decoding the whole message.
pub fn is_tick_boundary(frame: &[u8]) -> bool {
    frame.first() == Some(&KIND_TICK_COMPLETED)
}

impl ServerMessage {
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        match self {
            Self::Welcome(welcome) => {
                writer.write_u8(KIND_WELCOME);
                writer.write_u32(welcome.protocol_version);
                writer.write_identifier(&welcome.game);
                writer.write_u32(welcome.client.get());
                writer.write_string(welcome.nickname.as_str());
                writer.write_u32(welcome.ticks_per_second);
                writer.write_u64(welcome.tick.get());
                writer.write_u64(welcome.sky_date.cast_unsigned());
                writer.write_u8(u8::from(welcome.sky_calendar.is_some()));
                for second in welcome.sky_calendar.iter().flatten() {
                    writer.write_u64(second.cast_unsigned());
                }
                writer.write_bytes(&welcome.world_description);
                writer.write_bytes(&welcome.package);
            }
            Self::InterestChanged {
                level,
                region,
                free,
                assignments,
            } => {
                writer.write_u8(KIND_INTEREST_CHANGED);
                write_level(&mut writer, *level);
                write_brick_box(&mut writer, *region);
                write_free_regions(&mut writer, free);
                writer.write_varint(assignments.len() as u64);
                for assignment in assignments {
                    write_brick_coordinate(&mut writer, assignment.cube.origin());
                    writer.write_u8(assignment.cube.level());
                    writer.write_varint(assignment.generator.map_or(0, |id| u64::from(id) + 1));
                }
            }
            Self::BrickContents {
                grid,
                brick,
                contents,
            } => {
                writer.write_u8(KIND_BRICK_CONTENTS);
                write_grid(&mut writer, *grid);
                write_brick_coordinate(&mut writer, *brick);
                let mut encoded = Vec::new();
                contents.encode(&mut encoded);
                writer.write_bytes(&encoded);
            }
            Self::VoxelEdits {
                grid,
                brick,
                changes,
                resulting_digest,
            } => {
                writer.write_u8(KIND_VOXEL_EDITS);
                write_grid(&mut writer, *grid);
                write_brick_coordinate(&mut writer, *brick);
                writer.write_u64(*resulting_digest);
                writer.write_varint(changes.len() as u64);
                for change in changes {
                    writer.write_varint(change.voxel.index() as u64);
                    writer.write_varint(u64::from(change.channel));
                    writer.write_varint(u64::from(change.value));
                }
            }
            Self::GameMessage { kind, payload } => {
                writer.write_u8(KIND_GAME_MESSAGE);
                writer.write_identifier(kind);
                writer.write_bytes(payload);
            }
            Self::TickCompleted { tick } => {
                writer.write_u8(KIND_TICK_COMPLETED);
                writer.write_u64(tick.get());
            }
            Self::Disconnected { reason } => {
                writer.write_u8(KIND_DISCONNECTED);
                writer.write_string(reason);
            }
            Self::CommandReply { text } => {
                writer.write_u8(KIND_COMMAND_REPLY);
                writer.write_string(text);
            }
            Self::Chat { speaker, text } => {
                writer.write_u8(KIND_CHAT);
                match speaker {
                    None => writer.write_u8(0),
                    Some(speaker) => {
                        writer.write_u8(1);
                        writer.write_raw(speaker.key.bytes());
                        writer.write_string(speaker.nickname.as_str());
                    }
                }
                writer.write_string(text);
            }
            Self::EntitiesSpawned(entities) => {
                writer.write_u8(KIND_ENTITIES_SPAWNED);
                writer.write_varint(entities.len() as u64);
                for entity in entities {
                    writer.write_varint(entity.id.get());
                    writer.write_identifier(&entity.kind);
                    write_entity_pose(&mut writer, &entity.pose);
                    write_components(&mut writer, &entity.components);
                }
            }
            Self::EntitiesChanged(changes) => {
                writer.write_u8(KIND_ENTITIES_CHANGED);
                writer.write_varint(changes.len() as u64);
                for change in changes {
                    writer.write_varint(change.id.get());
                    match &change.pose {
                        None => writer.write_u8(0),
                        Some(pose) => {
                            writer.write_u8(1);
                            write_entity_pose(&mut writer, pose);
                        }
                    }
                    write_components(&mut writer, &change.components);
                }
            }
            Self::Challenge { nonce } => {
                writer.write_u8(KIND_CHALLENGE);
                writer.write_raw(nonce);
            }
            Self::EntitiesDespawned(ids) => {
                writer.write_u8(KIND_ENTITIES_DESPAWNED);
                writer.write_varint(ids.len() as u64);
                for id in ids {
                    writer.write_varint(id.get());
                }
            }
            Self::GridsSpawned(grids) => {
                writer.write_u8(KIND_GRIDS_SPAWNED);
                writer.write_varint(grids.len() as u64);
                for grid in grids {
                    write_grid(&mut writer, grid.id);
                    write_level(&mut writer, grid.level);
                    write_grid_pose(&mut writer, &grid.pose);
                    match grid.content {
                        GridContent::Bricks => writer.write_u8(CONTENT_BRICKS),
                        GridContent::Generated(terrain) => {
                            writer.write_u8(CONTENT_GENERATED);
                            writer.write_varint(u64::from(terrain.generator));
                            write_brick_box(&mut writer, terrain.extent);
                        }
                        GridContent::Far { bounds } => {
                            writer.write_u8(CONTENT_FAR);
                            write_brick_box(&mut writer, bounds);
                        }
                    }
                }
            }
            Self::GridsChanged(changes) => {
                writer.write_u8(KIND_GRIDS_CHANGED);
                writer.write_varint(changes.len() as u64);
                for change in changes {
                    write_grid(&mut writer, change.id);
                    write_grid_pose(&mut writer, &change.pose);
                }
            }
            Self::GridRails(rails) => {
                writer.write_u8(KIND_GRID_RAILS);
                writer.write_varint(rails.len() as u64);
                for entry in rails {
                    write_grid(&mut writer, entry.id);
                    write_grid_pose(&mut writer, &entry.pose);
                    match &entry.rail {
                        None => writer.write_u8(0),
                        Some(rail) => {
                            debug_assert!(rail.len() <= MAXIMUM_RAIL_LENGTH, "a rail is too long");
                            writer.write_u8(1);
                            writer.write_bytes(rail);
                        }
                    }
                }
            }
            Self::SkyDateSet { sky_date } => {
                writer.write_u8(KIND_SKY_DATE_SET);
                writer.write_u64(sky_date.cast_unsigned());
            }
            Self::TimeRateSet { rate } => {
                writer.write_u8(KIND_TIME_RATE_SET);
                writer.write_u64(*rate);
            }
            Self::GridsDespawned(ids) => {
                writer.write_u8(KIND_GRIDS_DESPAWNED);
                writer.write_varint(ids.len() as u64);
                for id in ids {
                    write_grid(&mut writer, *id);
                }
            }
            Self::PackageReplaced { appended, package } => {
                writer.write_u8(KIND_PACKAGE_REPLACED);
                writer.write_varint(appended.len() as u64);
                for additions in appended {
                    writer.write_identifier(&additions.registry);
                    writer.write_varint(additions.identifiers.len() as u64);
                    for identifier in &additions.identifiers {
                        writer.write_identifier(identifier);
                    }
                }
                writer.write_bytes(package);
            }
            Self::Packs { listings, whole } => {
                writer.write_u8(KIND_PACKS);
                writer.write_u8(u8::from(*whole));
                write_listings(&mut writer, listings);
            }
            Self::PackChunk {
                root,
                offset,
                bytes,
            } => {
                writer.write_u8(KIND_PACK_CHUNK);
                writer.write_raw(root.as_bytes());
                writer.write_varint(*offset);
                writer.write_bytes(bytes);
            }
            Self::PlanetMaterials {
                planet,
                generator,
                version,
                slots,
            } => {
                writer.write_u8(KIND_PLANET_MATERIALS);
                writer.write_identifier(planet);
                write_shown_materials(&mut writer, generator, *version, slots);
            }
            Self::MaterialsMet {
                generator,
                version,
                materials,
            } => {
                writer.write_u8(KIND_MATERIALS_MET);
                write_shown_materials(&mut writer, generator, *version, materials);
            }
        }
        writer.into_bytes()
    }

    pub fn decode(frame: &[u8]) -> Result<Self, ProtocolError> {
        let mut reader = ByteReader::new(frame);
        let message = match reader.read_u8().map_err(|_| ProtocolError::EmptyFrame)? {
            KIND_WELCOME => Self::Welcome(Welcome {
                protocol_version: reader.read_u32()?,
                game: reader.read_identifier()?,
                client: ClientId::new(reader.read_u32()?),
                nickname: read_nickname(&mut reader)?,
                ticks_per_second: reader.read_u32()?,
                tick: Tick::new(reader.read_u64()?),
                sky_date: reader.read_u64()?.cast_signed(),
                sky_calendar: match reader.read_u8()? {
                    0 => None,
                    1 => Some([
                        reader.read_u64()?.cast_signed(),
                        reader.read_u64()?.cast_signed(),
                    ]),
                    _ => {
                        return Err(DecodeError::Invalid(
                            "a calendar that is neither there nor not",
                        )
                        .into());
                    }
                },
                world_description: reader.read_bytes()?.to_vec(),
                package: reader.read_bytes()?.to_vec(),
            }),
            KIND_INTEREST_CHANGED => {
                let level = read_level(&mut reader)?;
                let region = read_brick_box(&mut reader)?;
                let free = read_free_regions(&mut reader)?;
                let count = reader.read_count(5)?;
                let mut assignments = Vec::with_capacity(count);
                for _ in 0..count {
                    let origin = read_brick_coordinate(&mut reader)?;
                    let level = reader.read_u8()?;
                    let cube = BrickCube::new(origin, level).map_err(|_| {
                        DecodeError::Invalid("an assignment cube is misaligned or too large")
                    })?;
                    let generator = match reader.read_varint()? {
                        0 => None,
                        plus_one => Some(
                            u32::try_from(plus_one - 1)
                                .map_err(|_| DecodeError::Invalid("a generator id is too large"))?,
                        ),
                    };
                    assignments.push(GeneratorAssignment { cube, generator });
                }
                Self::InterestChanged {
                    level,
                    region,
                    free,
                    assignments,
                }
            }
            KIND_BRICK_CONTENTS => {
                let grid = read_grid(&mut reader)?;
                let brick = read_brick_coordinate(&mut reader)?;
                let mut encoded = reader.read_bytes()?;
                let contents = Brick::decode(&mut encoded)?;
                if !encoded.is_empty() {
                    return Err(DecodeError::TrailingBytes(encoded.len()).into());
                }
                Self::BrickContents {
                    grid,
                    brick,
                    contents: Arc::new(contents),
                }
            }
            KIND_VOXEL_EDITS => {
                let grid = read_grid(&mut reader)?;
                let brick = read_brick_coordinate(&mut reader)?;
                let resulting_digest = reader.read_u64()?;
                let count = reader.read_count(3)?;
                let mut changes = Vec::with_capacity(count);
                for _ in 0..count {
                    let voxel = usize::try_from(reader.read_varint()?)
                        .ok()
                        .and_then(LocalVoxelIndex::from_index)
                        .ok_or(DecodeError::Invalid("a voxel index is outside the brick"))?;
                    let channel = u16::try_from(reader.read_varint()?)
                        .map_err(|_| DecodeError::Invalid("a channel number is too large"))?;
                    let value = u32::try_from(reader.read_varint()?)
                        .map_err(|_| DecodeError::Invalid("a voxel value is too large"))?;
                    changes.push(VoxelChange {
                        voxel,
                        channel,
                        value,
                    });
                }
                Self::VoxelEdits {
                    grid,
                    brick,
                    changes,
                    resulting_digest,
                }
            }
            KIND_GAME_MESSAGE => Self::GameMessage {
                kind: reader.read_identifier()?,
                payload: reader.read_bytes()?.to_vec(),
            },
            KIND_TICK_COMPLETED => Self::TickCompleted {
                tick: Tick::new(reader.read_u64()?),
            },
            KIND_DISCONNECTED => Self::Disconnected {
                reason: reader.read_string()?.to_owned(),
            },
            KIND_COMMAND_REPLY => {
                let text = reader.read_string()?;
                if text.len() > MAXIMUM_COMMAND_LENGTH {
                    return Err(DecodeError::Invalid("a command reply is too long").into());
                }
                Self::CommandReply {
                    text: text.to_owned(),
                }
            }
            KIND_CHAT => {
                let speaker = match reader.read_u8()? {
                    0 => None,
                    1 => Some(Speaker {
                        key: PlayerKey::new(
                            reader.read_raw(32)?.try_into().expect("32 bytes were read"),
                        ),
                        nickname: read_nickname(&mut reader)?,
                    }),
                    _ => {
                        return Err(DecodeError::Invalid(
                            "a speaker is neither a player nor the server",
                        )
                        .into());
                    }
                };
                let text = reader.read_string()?;
                if text.len() > MAXIMUM_CHAT_LENGTH {
                    return Err(DecodeError::Invalid("a line of chat is too long").into());
                }
                Self::Chat {
                    speaker,
                    text: text.to_owned(),
                }
            }
            KIND_ENTITIES_SPAWNED => {
                // An id, a kind, a pose (at least 33 bytes) and a component count.
                let count = reader.read_count(40)?;
                let mut entities = Vec::with_capacity(count);
                for _ in 0..count {
                    entities.push(EntityState {
                        id: EntityId::new(reader.read_varint()?),
                        kind: reader.read_identifier()?,
                        pose: read_entity_pose(&mut reader)?,
                        components: read_components(&mut reader)?,
                    });
                }
                Self::EntitiesSpawned(entities)
            }
            KIND_ENTITIES_CHANGED => {
                let count = reader.read_count(3)?;
                let mut changes = Vec::with_capacity(count);
                for _ in 0..count {
                    let id = EntityId::new(reader.read_varint()?);
                    let pose = match reader.read_u8()? {
                        0 => None,
                        1 => Some(read_entity_pose(&mut reader)?),
                        _ => {
                            return Err(
                                DecodeError::Invalid("a pose is neither there nor not").into()
                            );
                        }
                    };
                    changes.push(EntityChange {
                        id,
                        pose,
                        components: read_components(&mut reader)?,
                    });
                }
                Self::EntitiesChanged(changes)
            }
            KIND_CHALLENGE => Self::Challenge {
                nonce: reader.read_raw(32)?.try_into().expect("32 bytes were read"),
            },
            KIND_ENTITIES_DESPAWNED => {
                let count = reader.read_count(1)?;
                let mut ids = Vec::with_capacity(count);
                for _ in 0..count {
                    ids.push(EntityId::new(reader.read_varint()?));
                }
                Self::EntitiesDespawned(ids)
            }
            KIND_GRIDS_SPAWNED => {
                // An id, a level, a pose, and whether there is terrain (at least 32 bytes).
                let count = reader.read_count(32)?;
                let mut grids = Vec::with_capacity(count);
                for _ in 0..count {
                    let id = read_ship(&mut reader)?;
                    let level = read_level(&mut reader)?;
                    let pose = read_grid_pose(&mut reader)?;
                    let content = match reader.read_u8()? {
                        CONTENT_BRICKS => GridContent::Bricks,
                        CONTENT_GENERATED => GridContent::Generated(GridTerrainState {
                            generator: u32::try_from(reader.read_varint()?).map_err(|_| {
                                DecodeError::Invalid("a generator number is too large")
                            })?,
                            extent: read_brick_box(&mut reader)?,
                        }),
                        CONTENT_FAR => GridContent::Far {
                            bounds: read_brick_box(&mut reader)?,
                        },
                        _ => {
                            return Err(DecodeError::Invalid(
                                "a ship's content is neither bricks, generated nor far",
                            )
                            .into());
                        }
                    };
                    grids.push(GridState {
                        id,
                        level,
                        pose,
                        content,
                    });
                }
                Self::GridsSpawned(grids)
            }
            KIND_GRIDS_CHANGED => {
                let count = reader.read_count(30)?;
                let mut changes = Vec::with_capacity(count);
                for _ in 0..count {
                    changes.push(GridChange {
                        id: read_ship(&mut reader)?,
                        pose: read_grid_pose(&mut reader)?,
                    });
                }
                Self::GridsChanged(changes)
            }
            KIND_GRID_RAILS => {
                // An id, a pose and whether there is a rail (at least 31 bytes).
                let count = reader.read_count(31)?;
                let mut rails = Vec::with_capacity(count);
                for _ in 0..count {
                    let id = read_ship(&mut reader)?;
                    let pose = read_grid_pose(&mut reader)?;
                    let rail = match reader.read_u8()? {
                        0 => None,
                        1 => {
                            let bytes = reader.read_bytes()?;
                            if bytes.len() > MAXIMUM_RAIL_LENGTH {
                                return Err(DecodeError::Invalid("a rail is too long").into());
                            }
                            Some(bytes.to_vec())
                        }
                        _ => {
                            return Err(DecodeError::Invalid(
                                "a ship has a rail or has none, and nothing else",
                            )
                            .into());
                        }
                    };
                    rails.push(GridRail { id, rail, pose });
                }
                Self::GridRails(rails)
            }
            KIND_SKY_DATE_SET => Self::SkyDateSet {
                sky_date: reader.read_u64()?.cast_signed(),
            },
            KIND_TIME_RATE_SET => Self::TimeRateSet {
                rate: reader.read_u64()?,
            },
            KIND_GRIDS_DESPAWNED => {
                let count = reader.read_count(1)?;
                let mut ids = Vec::with_capacity(count);
                for _ in 0..count {
                    ids.push(read_ship(&mut reader)?);
                }
                Self::GridsDespawned(ids)
            }
            KIND_PACKAGE_REPLACED => {
                // A registry's kind (an identifier is at least four bytes) and a count.
                let count = reader.read_count(5)?;
                let mut appended: Vec<RegistryAdditions> = Vec::with_capacity(count);
                for _ in 0..count {
                    let registry = reader.read_identifier()?;
                    if appended
                        .last()
                        .is_some_and(|last| last.registry >= registry)
                    {
                        return Err(DecodeError::Invalid(
                            "registries are out of order or repeated",
                        )
                        .into());
                    }
                    let entries = reader.read_count(4)?;
                    if entries == 0 {
                        return Err(DecodeError::Invalid(
                            "a registry with nothing appended is not listed",
                        )
                        .into());
                    }
                    let mut identifiers: Vec<NamespacedId> = Vec::with_capacity(entries);
                    for _ in 0..entries {
                        let identifier = reader.read_identifier()?;
                        if identifiers.contains(&identifier) {
                            return Err(DecodeError::Invalid(
                                "an entry is appended to a registry twice",
                            )
                            .into());
                        }
                        identifiers.push(identifier);
                    }
                    appended.push(RegistryAdditions {
                        registry,
                        identifiers,
                    });
                }
                Self::PackageReplaced {
                    appended,
                    package: reader.read_bytes()?.to_vec(),
                }
            }
            KIND_PACKS => {
                let whole = match reader.read_u8()? {
                    0 => false,
                    1 => true,
                    _ => {
                        return Err(DecodeError::Invalid(
                            "a list of packs is whole or not, 0 or 1",
                        )
                        .into());
                    }
                };
                Self::Packs {
                    listings: read_listings(&mut reader)?,
                    whole,
                }
            }
            KIND_PACK_CHUNK => {
                let root_bytes: [u8; 32] =
                    reader.read_raw(32)?.try_into().expect("32 bytes were read");
                let offset = reader.read_varint()?;
                let bytes = reader.read_bytes()?;
                if bytes.is_empty() || bytes.len() > MAXIMUM_PACK_CHUNK {
                    return Err(DecodeError::Invalid(
                        "a piece of a pack has no bytes or more than a piece may",
                    )
                    .into());
                }
                if offset
                    .checked_add(bytes.len() as u64)
                    .is_none_or(|end| end > maximum_pack_bytes())
                {
                    return Err(DecodeError::Invalid(
                        "a piece of a pack ends beyond the largest archive a client holds",
                    )
                    .into());
                }
                Self::PackChunk {
                    root: Hash::from_bytes(root_bytes),
                    offset,
                    bytes: bytes.to_vec(),
                }
            }
            KIND_PLANET_MATERIALS => {
                let planet = reader.read_identifier()?;
                let (generator, version, slots) = read_shown_materials(&mut reader)?;
                Self::PlanetMaterials {
                    planet,
                    generator,
                    version,
                    slots,
                }
            }
            KIND_MATERIALS_MET => {
                let (generator, version, materials) = read_shown_materials(&mut reader)?;
                Self::MaterialsMet {
                    generator,
                    version,
                    materials,
                }
            }
            unknown => return Err(ProtocolError::UnknownMessageKind(unknown)),
        };
        reader.finish()?;
        Ok(message)
    }
}

/// What `PlanetMaterials` and `MaterialsMet` say of materials: the generator that made them, its version, and each with its visible traits.
fn write_shown_materials(
    writer: &mut ByteWriter,
    generator: &NamespacedId,
    version: [u32; 3],
    materials: &[ShownMaterial],
) {
    writer.write_identifier(generator);
    for number in version {
        writer.write_varint(u64::from(number));
    }
    writer.write_varint(materials.len() as u64);
    for shown in materials {
        writer.write_identifier(&shown.material);
        writer.write_varint(shown.traits.len() as u64);
        for (name, value) in &shown.traits {
            writer.write_identifier(name);
            writer.write_signed_varint(*value);
        }
    }
}

type ShownMaterials = (NamespacedId, [u32; 3], Vec<ShownMaterial>);

fn read_shown_materials(reader: &mut ByteReader<'_>) -> Result<ShownMaterials, DecodeError> {
    let generator = reader.read_identifier()?;
    let mut version = [0; 3];
    for number in &mut version {
        *number = u32::try_from(reader.read_varint()?)
            .map_err(|_| DecodeError::Invalid("a version number is too large"))?;
    }
    // An identifier is at least four bytes, and the count of traits one.
    let count = reader.read_count(5)?;
    if count == 0 || count > MAXIMUM_MATERIAL_SLOTS {
        return Err(DecodeError::Invalid(
            "no material is shown, or more than may be at once",
        ));
    }
    let mut materials = Vec::with_capacity(count);
    for _ in 0..count {
        let material = reader.read_identifier()?;
        // An identifier and a number.
        let trait_count = reader.read_count(5)?;
        let mut traits: Vec<(NamespacedId, i64)> = Vec::with_capacity(trait_count);
        for _ in 0..trait_count {
            let name = reader.read_identifier()?;
            if traits.last().is_some_and(|(last, _)| *last >= name) {
                return Err(DecodeError::Invalid(
                    "visible traits are out of order or repeated",
                ));
            }
            traits.push((name, reader.read_signed_varint()?));
        }
        materials.push(ShownMaterial { material, traits });
    }
    Ok((generator, version, materials))
}

/// The id of a ship: a root grid is a level, which a client knows from the world description and is never told of.
/// A nickname the server sent: it made it, so one that is not valid is a damaged frame.
fn read_nickname(reader: &mut ByteReader<'_>) -> Result<Nickname, DecodeError> {
    Nickname::parse(reader.read_string()?).ok_or(DecodeError::Invalid("a nickname is not valid"))
}

fn read_ship(reader: &mut ByteReader<'_>) -> Result<GridId, DecodeError> {
    let id = read_grid(reader)?;
    if id.root_level().is_some() {
        return Err(DecodeError::Invalid(
            "the root grid of a level is not a ship",
        ));
    }
    Ok(id)
}

/// A list of components: a count, then each identifier and its bytes. The identifiers are in order,
/// once each, so there is one way to write any list.
fn write_components(writer: &mut ByteWriter, components: &[(NamespacedId, Vec<u8>)]) {
    writer.write_varint(components.len() as u64);
    for (identifier, bytes) in components {
        writer.write_identifier(identifier);
        writer.write_bytes(bytes);
    }
}

fn read_components(
    reader: &mut ByteReader<'_>,
) -> Result<Vec<(NamespacedId, Vec<u8>)>, DecodeError> {
    let count = reader.read_count(5)?;
    let mut components: Vec<(NamespacedId, Vec<u8>)> = Vec::with_capacity(count);
    for _ in 0..count {
        let identifier = reader.read_identifier()?;
        if components
            .last()
            .is_some_and(|(last, _)| *last >= identifier)
        {
            return Err(DecodeError::Invalid(
                "components are out of order or repeated",
            ));
        }
        components.push((identifier, reader.read_bytes()?.to_vec()));
    }
    Ok(components)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use voxel_grid::ChannelStorage;
    use voxel_grid::test_support::StandardTestLayout;
    use voxel_space::BRICK_VOXEL_COUNT;
    use voxel_space::test_support::{brick_coordinate, local_voxel_index};

    use super::*;

    fn id(text: &str) -> NamespacedId {
        text.parse().unwrap()
    }

    fn sample_brick() -> Arc<Brick> {
        let fixture = StandardTestLayout::default();
        let mut brick = Brick::new(&fixture.layout);
        brick.set(fixture.material, LocalVoxelIndex::new(1, 2, 3), 7);
        brick.set(fixture.temperature, LocalVoxelIndex::new(0, 0, 31), 900);
        Arc::new(brick)
    }

    fn samples() -> Vec<ServerMessage> {
        vec![
            ServerMessage::Welcome(Welcome {
                protocol_version: 2,
                game: id("voxunami_cave:game"),
                client: ClientId::new(3),
                nickname: Nickname::parse("Alex").unwrap(),
                ticks_per_second: 20,
                tick: Tick::new(12_345),
                sky_date: 9_876_543_210,
                sky_calendar: Some([i64::MIN, 94_000_000_000]),
                world_description: vec![5; 40],
                package: vec![6; 25],
            }),
            ServerMessage::InterestChanged {
                level: LevelIndex::new(1),
                region: BrickBox::around(BrickCoordinate::new(0, -2, 9), 3),
                free: vec![
                    BrickBox::around(BrickCoordinate::new(500, 0, -40), 2),
                    BrickBox::around(BrickCoordinate::new(-7, 9, 9), 0),
                ],
                assignments: vec![
                    GeneratorAssignment {
                        cube: BrickCube::new(BrickCoordinate::new(-8, 0, 8), 3).unwrap(),
                        generator: Some(0),
                    },
                    GeneratorAssignment {
                        cube: BrickCube::new(BrickCoordinate::new(0, 0, 0), 3).unwrap(),
                        generator: None,
                    },
                ],
            },
            ServerMessage::InterestChanged {
                level: LevelIndex::MAIN,
                region: BrickBox::around(BrickCoordinate::ORIGIN, 0),
                free: Vec::new(),
                assignments: Vec::new(),
            },
            ServerMessage::BrickContents {
                grid: GridId::root(LevelIndex::new(300)),
                brick: BrickCoordinate::new(-5, 6, 7),
                contents: sample_brick(),
            },
            ServerMessage::BrickContents {
                grid: ship(),
                brick: BrickCoordinate::new(0, 0, -1),
                contents: sample_brick(),
            },
            ServerMessage::VoxelEdits {
                grid: ship(),
                brick: BrickCoordinate::new(0, 0, -1),
                changes: vec![VoxelChange {
                    voxel: LocalVoxelIndex::new(2, 2, 2),
                    channel: 1,
                    value: 9,
                }],
                resulting_digest: 7,
            },
            ServerMessage::VoxelEdits {
                grid: GridId::root(LevelIndex::new(2)),
                brick: BrickCoordinate::new(1, 1, 1),
                changes: vec![
                    VoxelChange {
                        voxel: LocalVoxelIndex::new(0, 0, 0),
                        channel: 0,
                        value: 4,
                    },
                    VoxelChange {
                        voxel: LocalVoxelIndex::new(31, 31, 31),
                        channel: 65_535,
                        value: u32::MAX,
                    },
                ],
                resulting_digest: 0xDEAD_BEEF_0123_4567,
            },
            ServerMessage::GameMessage {
                kind: id("voxunami_cave:entities"),
                payload: vec![0, 1, 2],
            },
            ServerMessage::TickCompleted {
                tick: Tick::new(u64::MAX),
            },
            ServerMessage::Disconnected {
                reason: "the server is shutting down".to_owned(),
            },
            ServerMessage::CommandReply {
                text: "you are in the nether".to_owned(),
            },
            ServerMessage::Chat {
                speaker: Some(Speaker {
                    key: PlayerKey::new([5; 32]),
                    nickname: Nickname::parse("Alex_2").unwrap(),
                }),
                text: "hello {>1+1} \\ everyone".to_owned(),
            },
            ServerMessage::Chat {
                speaker: None,
                text: "you are chatting too fast".to_owned(),
            },
            ServerMessage::EntitiesSpawned(vec![
                EntityState {
                    id: EntityId::new(1),
                    kind: id("voxunami_cave:item"),
                    pose: sample_pose(3),
                    components: vec![
                        (id("engine:item_stack"), vec![1, 2, 3]),
                        (id("voxunami_cave:spin"), vec![]),
                    ],
                },
                EntityState {
                    id: EntityId::new(u64::MAX),
                    kind: id("a:b"),
                    pose: sample_pose(-9),
                    components: Vec::new(),
                },
            ]),
            ServerMessage::EntitiesSpawned(Vec::new()),
            ServerMessage::EntitiesChanged(vec![
                EntityChange {
                    id: EntityId::new(2),
                    pose: Some(sample_pose(0)),
                    components: Vec::new(),
                },
                EntityChange {
                    id: EntityId::new(7),
                    pose: None,
                    components: vec![(id("a:health"), vec![9, 0, 0, 0])],
                },
            ]),
            ServerMessage::EntitiesDespawned(vec![EntityId::new(1), EntityId::new(300)]),
            ServerMessage::EntitiesDespawned(Vec::new()),
            ServerMessage::Challenge { nonce: [77; 32] },
            ServerMessage::GridsSpawned(vec![
                GridState {
                    id: ship(),
                    level: LevelIndex::new(1),
                    pose: sample_grid_pose(3),
                    content: GridContent::Bricks,
                },
                GridState {
                    id: GridId::new(u64::MAX),
                    level: LevelIndex::MAIN,
                    pose: sample_grid_pose(-9),
                    content: GridContent::Generated(GridTerrainState {
                        generator: 2,
                        extent: BrickBox::around(BrickCoordinate::new(0, -3, 7), 2000),
                    }),
                },
                GridState {
                    id: GridId::new(GridId::FIRST_ALLOCATED + 9),
                    level: LevelIndex::new(2),
                    pose: sample_grid_pose(5),
                    content: GridContent::Far {
                        bounds: BrickBox::around(BrickCoordinate::new(-4, 0, 1), 3),
                    },
                },
            ]),
            ServerMessage::GridsSpawned(Vec::new()),
            ServerMessage::Packs {
                listings: vec![
                    crate::packs::sample_listing(
                        "my_pack",
                        &[
                            ("pack.json", b"{}"),
                            ("blocks/a.json", b"A"),
                            ("code/rules.py", b"withheld"),
                        ],
                    ),
                    crate::packs::sample_listing("other", &[("pack.json", b"{\"id\":\"other\"}")]),
                ],
                whole: true,
            },
            ServerMessage::Packs {
                listings: vec![crate::packs::sample_listing(
                    "private_beside",
                    &[("pack.json", b"{}")],
                )],
                whole: false,
            },
            ServerMessage::Packs {
                listings: Vec::new(),
                whole: false,
            },
            ServerMessage::Packs {
                listings: Vec::new(),
                whole: true,
            },
            ServerMessage::PackChunk {
                root: Hash::of(b"a pack"),
                offset: 0,
                bytes: vec![80, 75, 3, 4],
            },
            ServerMessage::PackChunk {
                root: Hash::from_bytes([255; 32]),
                offset: 65_536 * 3,
                bytes: vec![9; MAXIMUM_PACK_CHUNK],
            },
            ServerMessage::GridsChanged(vec![GridChange {
                id: ship(),
                pose: sample_grid_pose(0),
            }]),
            ServerMessage::GridsDespawned(vec![ship(), GridId::new(GridId::FIRST_ALLOCATED + 300)]),
            ServerMessage::GridRails(vec![
                GridRail {
                    id: ship(),
                    rail: Some(vec![7; 155]),
                    pose: sample_grid_pose(0),
                },
                GridRail {
                    id: GridId::new(GridId::FIRST_ALLOCATED + 300),
                    rail: None,
                    pose: sample_grid_pose(-5),
                },
                GridRail {
                    id: ship(),
                    rail: Some(vec![1; MAXIMUM_RAIL_LENGTH]),
                    pose: sample_grid_pose(i128::from(u32::MAX)),
                },
            ]),
            ServerMessage::GridRails(Vec::new()),
            ServerMessage::SkyDateSet { sky_date: i64::MIN },
            ServerMessage::SkyDateSet { sky_date: i64::MAX },
            ServerMessage::TimeRateSet { rate: 0 },
            ServerMessage::TimeRateSet {
                rate: 1_000_000_000,
            },
            ServerMessage::TimeRateSet { rate: u64::MAX },
            ServerMessage::PackageReplaced {
                appended: vec![
                    RegistryAdditions {
                        registry: id("a:block"),
                        identifiers: vec![id("a:marble"), id("b:glass")],
                    },
                    RegistryAdditions {
                        registry: id("a:item"),
                        identifiers: vec![id("a:wand")],
                    },
                ],
                package: vec![1, 2, 3],
            },
            ServerMessage::PackageReplaced {
                appended: Vec::new(),
                package: Vec::new(),
            },
            ServerMessage::PlanetMaterials {
                planet: id("a:planet"),
                generator: id("a:rocks"),
                version: [0, 1, 200],
                slots: vec![
                    ShownMaterial {
                        material: id("a:m1"),
                        traits: Vec::new(),
                    },
                    ShownMaterial {
                        material: id("a:m2"),
                        traits: vec![(id("a:color"), -3), (id("a:shine"), 70_000)],
                    },
                ],
            },
            ServerMessage::MaterialsMet {
                generator: id("a:rocks"),
                version: [3, 0, 1],
                materials: vec![ShownMaterial {
                    material: id("a:m3"),
                    traits: vec![(id("a:color"), 255)],
                }],
            },
        ]
    }

    fn ship() -> GridId {
        GridId::new(GridId::FIRST_ALLOCATED + 5)
    }

    fn sample_grid_pose(brick_x: i128) -> GridPose {
        let pose = sample_pose(brick_x);
        GridPose::new(pose.position, pose.orientation)
    }

    fn sample_pose(brick_x: i128) -> EntityPose {
        EntityPose::new(
            voxel_space::GridId::root(LevelIndex::new(1)),
            voxel_space::WorldPosition::new(BrickCoordinate::new(brick_x, 0, 1), [0.5, 31.0, 2.0]),
            voxel_space::Orientation::from_yaw_pitch(0.5, -0.25),
        )
    }

    #[test]
    fn every_message_survives_encoding() {
        for message in samples() {
            assert_eq!(
                ServerMessage::decode(&message.encode()),
                Ok(message.clone()),
                "{message:?}"
            );
        }
    }

    #[test]
    fn the_clock_and_calendar_of_the_world_are_in_the_welcome_before_the_description() {
        let welcome = |sky_calendar| {
            ServerMessage::Welcome(Welcome {
                protocol_version: 0x0A0B_0C0D,
                game: id("a:b"),
                client: ClientId::new(1),
                nickname: Nickname::parse("Alex").unwrap(),
                ticks_per_second: 20,
                tick: Tick::new(0x0102),
                sky_date: 0x1112_1314_1516_1718,
                sky_calendar,
                world_description: vec![0xDE],
                package: vec![0xAD],
            })
        };
        let layout = |calendar: &[u8]| {
            let mut bytes = vec![
                1, // the kind
                0x0D, 0x0C, 0x0B, 0x0A, // the version
                3, b'a', b':', b'b', // the game
                1, 0, 0, 0, // the client
                4, b'A', b'l', b'e', b'x', // the nickname the server made
                20, 0, 0, 0, // ticks per second
                2, 1, 0, 0, 0, 0, 0, 0, // the tick
                0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, // the clock
            ];
            bytes.extend_from_slice(calendar);
            bytes.extend_from_slice(&[1, 0xDE]); // the description
            bytes.extend_from_slice(&[1, 0xAD]); // the package
            bytes
        };
        // No calendar is one byte; a calendar is that byte, then the first and the last second its dates are promised for.
        assert_eq!(welcome(None).encode(), layout(&[0]));
        let calendar = Some([0x2122_2324_2526_2728, -2]);
        assert_eq!(
            welcome(calendar).encode(),
            layout(&[
                1, 0x28, 0x27, 0x26, 0x25, 0x24, 0x23, 0x22, 0x21, 0xFE, 0xFF, 0xFF, 0xFF, 0xFF,
                0xFF, 0xFF, 0xFF
            ])
        );
        assert_eq!(
            ServerMessage::decode(&welcome(calendar).encode()).unwrap(),
            welcome(calendar)
        );
        assert!(
            ServerMessage::decode(&layout(&[2])).is_err(),
            "the byte that says whether there is a calendar must be 0 or 1"
        );
    }

    #[test]
    fn materials_met_have_this_layout_with_no_planet_and_none_or_too_many_are_refused() {
        let shown = |number: usize| ShownMaterial {
            material: id(&format!("a:m{number}")),
            traits: vec![(id("a:t"), 5)],
        };
        let met = |materials: Vec<ShownMaterial>| ServerMessage::MaterialsMet {
            generator: id("a:g"),
            version: [1, 2, 3],
            materials,
        };
        // The kind, the generator, the three numbers of the version, the count, then for each the material, the count of traits and each name and zigzag value.
        let mut expected = vec![20, 3];
        expected.extend_from_slice(b"a:g");
        expected.extend_from_slice(&[1, 2, 3, 1, 4]);
        expected.extend_from_slice(b"a:m0");
        expected.extend_from_slice(&[1, 3]);
        expected.extend_from_slice(b"a:t");
        expected.push(10);
        assert_eq!(met(vec![shown(0)]).encode(), expected);

        let accepted = |materials| ServerMessage::decode(&met(materials).encode()).is_ok();
        assert!(!accepted(Vec::new()));
        assert!(accepted((0..MAXIMUM_MATERIAL_SLOTS).map(shown).collect()));
        assert!(!accepted(
            (0..MAXIMUM_MATERIAL_SLOTS + 1).map(shown).collect()
        ));
    }

    #[test]
    fn a_planets_materials_have_this_layout_and_none_too_many_or_traits_out_of_order_are_refused() {
        let message = ServerMessage::PlanetMaterials {
            planet: id("a:p"),
            generator: id("a:g"),
            version: [1, 2, 3],
            slots: vec![ShownMaterial {
                material: id("a:m"),
                traits: vec![(id("a:t"), -2)],
            }],
        };
        // The kind, the planet and the generator (each a length and its text), the three numbers of the version, the count of slots, then for each the material,
        // the count of traits and each trait's name and zigzag value.
        let mut expected = vec![19, 3];
        expected.extend_from_slice(b"a:p");
        expected.push(3);
        expected.extend_from_slice(b"a:g");
        expected.extend_from_slice(&[1, 2, 3, 1, 3]);
        expected.extend_from_slice(b"a:m");
        expected.extend_from_slice(&[1, 3]);
        expected.extend_from_slice(b"a:t");
        expected.push(3);
        assert_eq!(message.encode(), expected);

        let refused = |slots: Vec<ShownMaterial>| {
            matches!(
                ServerMessage::decode(
                    &ServerMessage::PlanetMaterials {
                        planet: id("a:p"),
                        generator: id("a:g"),
                        version: [0; 3],
                        slots,
                    }
                    .encode()
                ),
                Err(ProtocolError::Malformed(DecodeError::Invalid(_)))
            )
        };
        let plain = |number: usize| ShownMaterial {
            material: id(&format!("a:m{number}")),
            traits: Vec::new(),
        };
        assert!(refused(Vec::new()));
        assert!(refused(
            (0..MAXIMUM_MATERIAL_SLOTS + 1).map(plain).collect()
        ));
        assert!(!refused((0..MAXIMUM_MATERIAL_SLOTS).map(plain).collect()));
        for traits in [
            vec![(id("a:b"), 0), (id("a:a"), 0)],
            vec![(id("a:a"), 0), (id("a:a"), 1)],
        ] {
            assert!(refused(vec![ShownMaterial {
                material: id("a:m"),
                traits,
            }]));
        }
    }

    #[test]
    fn a_replaced_package_is_the_appended_entries_of_each_registry_and_then_the_package() {
        // The kind, the count of registries, then for each the registry (an identifier: a length and its text), the count and the entries, and last the package as bytes.
        assert_eq!(
            ServerMessage::PackageReplaced {
                appended: vec![
                    RegistryAdditions {
                        registry: id("a:b"),
                        identifiers: vec![id("a:c"), id("a:d")],
                    },
                    RegistryAdditions {
                        registry: id("a:i"),
                        identifiers: vec![id("a:w")],
                    },
                ],
                package: vec![0xAD, 0xAE],
            }
            .encode(),
            [
                16, // the kind
                2,  // two registries
                3, b'a', b':', b'b', 2, 3, b'a', b':', b'c', 3, b'a', b':', b'd', // the first
                3, b'a', b':', b'i', 1, 3, b'a', b':', b'w', // the second
                2, 0xAD, 0xAE, // the package
            ]
        );
        assert_eq!(
            ServerMessage::PackageReplaced {
                appended: Vec::new(),
                package: vec![7],
            }
            .encode(),
            [16, 0, 1, 7]
        );
    }

    #[test]
    fn a_replaced_package_has_one_spelling_registries_in_order_none_empty_no_entry_twice() {
        let encoded = |registries: &[(&str, &[&str])]| {
            let mut bytes = vec![16, registries.len() as u8];
            for (registry, identifiers) in registries {
                bytes.push(registry.len() as u8);
                bytes.extend(registry.bytes());
                bytes.push(identifiers.len() as u8);
                for identifier in *identifiers {
                    bytes.push(identifier.len() as u8);
                    bytes.extend(identifier.bytes());
                }
            }
            bytes.extend([1, 9]);
            bytes
        };
        assert!(ServerMessage::decode(&encoded(&[("a:b", &["a:c"]), ("a:i", &["a:w"])])).is_ok());
        for (what, bytes) in [
            (
                "registries out of order",
                encoded(&[("a:i", &["a:w"]), ("a:b", &["a:c"])]),
            ),
            (
                "one registry twice",
                encoded(&[("a:b", &["a:c"]), ("a:b", &["a:d"])]),
            ),
            ("a registry with nothing appended", encoded(&[("a:b", &[])])),
            (
                "an entry twice in a registry",
                encoded(&[("a:b", &["a:c", "a:c"])]),
            ),
        ] {
            assert!(
                matches!(
                    ServerMessage::decode(&bytes),
                    Err(ProtocolError::Malformed(DecodeError::Invalid(_)))
                ),
                "{what} is refused as invalid"
            );
        }
    }

    #[test]
    fn the_messages_about_packs_have_the_layout_pinned_and_refuse_what_the_encoder_would_not_write()
    {
        // A piece: kind, the root, the offset, the bytes with their length.
        let mut chunk = vec![18];
        chunk.extend([7; 32]);
        chunk.extend([0xAC, 0x02, 3, 1, 2, 3]);
        assert_eq!(
            ServerMessage::PackChunk {
                root: Hash::from_bytes([7; 32]),
                offset: 300,
                bytes: vec![1, 2, 3],
            }
            .encode(),
            chunk
        );
        // The list: kind, whether it is the whole of what the server runs, then the count.
        let list = |whole: bool| ServerMessage::Packs {
            listings: Vec::new(),
            whole,
        };
        assert_eq!(list(true).encode(), [17, 1, 0]);
        assert_eq!(list(false).encode(), [17, 0, 0]);
        assert!(matches!(
            ServerMessage::decode(&[17, 2, 0]),
            Err(ProtocolError::Malformed(DecodeError::Invalid(_)))
        ));
        let piece = |offset: u64, bytes: &[u8]| {
            ServerMessage::PackChunk {
                root: Hash::from_bytes([1; 32]),
                offset,
                bytes: bytes.to_vec(),
            }
            .encode()
        };
        // no bytes, too many bytes, and an end beyond the largest archive
        for (what, frame) in [
            ("a piece with nothing in it", piece(0, &[])),
            (
                "a piece larger than a piece may be",
                piece(0, &vec![0; MAXIMUM_PACK_CHUNK + 1]),
            ),
            (
                "a piece that ends too far on",
                piece(maximum_pack_bytes(), &[1]),
            ),
            ("an offset that overflows", piece(u64::MAX, &[1])),
        ] {
            assert!(
                matches!(
                    ServerMessage::decode(&frame),
                    Err(ProtocolError::Malformed(DecodeError::Invalid(_)))
                ),
                "{what} is refused as invalid"
            );
        }
        assert!(ServerMessage::decode(&piece(maximum_pack_bytes() - 1, &[1])).is_ok());
        // a short root
        let mut short = vec![18];
        short.extend([7; 31]);
        assert!(ServerMessage::decode(&short).is_err());
    }

    #[test]
    fn the_wire_layout_is_pinned() {
        // Changing a layout needs a new protocol version.
        assert_eq!(
            ServerMessage::TickCompleted {
                tick: Tick::new(0x0102)
            }
            .encode(),
            [6, 2, 1, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            ServerMessage::Disconnected {
                reason: "bye".to_owned()
            }
            .encode(),
            [7, 3, b'b', b'y', b'e']
        );
        assert_eq!(
            ServerMessage::GameMessage {
                kind: id("a:b"),
                payload: vec![9]
            }
            .encode(),
            [5, 3, b'a', b':', b'b', 1, 9]
        );
        assert_eq!(
            ServerMessage::CommandReply {
                text: "ok".to_owned()
            }
            .encode(),
            [8, 2, b'o', b'k']
        );
        assert_eq!(
            ServerMessage::Chat {
                speaker: None,
                text: "ok".to_owned()
            }
            .encode(),
            [21, 0, 2, b'o', b'k']
        );
        let mut spoken = vec![21, 1];
        spoken.extend([8; 32]);
        spoken.extend([2, b'A', b'l', 2, b'h', b'i']);
        assert_eq!(
            ServerMessage::Chat {
                speaker: Some(Speaker {
                    key: PlayerKey::new([8; 32]),
                    nickname: Nickname::parse("Al").unwrap(),
                }),
                text: "hi".to_owned()
            }
            .encode(),
            spoken
        );
        let mut challenge = vec![12];
        challenge.extend([3; 32]);
        assert_eq!(
            ServerMessage::Challenge { nonce: [3; 32] }.encode(),
            challenge
        );
        assert_eq!(
            ServerMessage::EntitiesDespawned(vec![EntityId::new(1), EntityId::new(300)]).encode(),
            [11, 2, 1, 0xAC, 0x02]
        );
        // A ship's number is 2^32 + 5: a varint of 5 bytes. The kind, a count, then the numbers.
        assert_eq!(
            ServerMessage::GridsDespawned(vec![ship(), GridId::new(GridId::FIRST_ALLOCATED)])
                .encode(),
            [
                15, 2, 0x85, 0x80, 0x80, 0x80, 0x10, 0x80, 0x80, 0x80, 0x80, 0x10
            ]
        );
        let mut changed = vec![14, 1, 0x85, 0x80, 0x80, 0x80, 0x10];
        // The brick, then the offset and the orientation as the bits of 64-bit floats (the orientation since version 7, the offset since 11).
        changed.extend([0, 0, 0]);
        changed.extend(1.0f64.to_bits().to_le_bytes());
        changed.extend(2.0f64.to_bits().to_le_bytes());
        changed.extend(3.0f64.to_bits().to_le_bytes());
        for component in [0.0f64, 0.0, 0.0, 1.0] {
            changed.extend(component.to_bits().to_le_bytes());
        }
        assert_eq!(
            ServerMessage::GridsChanged(vec![GridChange {
                id: ship(),
                pose: GridPose::new(
                    voxel_space::WorldPosition::new(BrickCoordinate::ORIGIN, [1.0, 2.0, 3.0]),
                    voxel_space::Orientation::IDENTITY
                ),
            }])
            .encode(),
            changed
        );
        assert_eq!(
            ServerMessage::EntitiesChanged(vec![EntityChange {
                id: EntityId::new(5),
                pose: None,
                components: vec![(id("a:b"), vec![7])],
            }])
            .encode(),
            [10, 1, 5, 0, 1, 3, b'a', b':', b'b', 1, 7]
        );
        assert_eq!(
            ServerMessage::VoxelEdits {
                grid: GridId::root(LevelIndex::new(1)),
                brick: BrickCoordinate::new(1, 0, 0),
                changes: vec![VoxelChange {
                    voxel: LocalVoxelIndex::new(1, 0, 0),
                    channel: 300,
                    value: 5
                }],
                resulting_digest: 1,
            }
            .encode(),
            [4, 1, 1, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0xAC, 2, 5]
        );
        assert_eq!(
            ServerMessage::InterestChanged {
                level: LevelIndex::new(2),
                region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                free: Vec::new(),
                assignments: vec![GeneratorAssignment {
                    cube: BrickCube::new(BrickCoordinate::new(0, 0, 0), 0).unwrap(),
                    generator: Some(2)
                }],
            }
            .encode(),
            [
                2, 2, 1, 1, 1, 1, 1, 1, 1, 2, 1, 2, 1, 2, 0, 1, 0, 0, 0, 0, 3
            ]
        );
        // The free regions come after the region, as a count and then boxes.
        assert_eq!(
            ServerMessage::InterestChanged {
                level: LevelIndex::new(2),
                region: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                free: vec![BrickBox::around(BrickCoordinate::ORIGIN, 0)],
                assignments: Vec::new(),
            }
            .encode(),
            [
                2, 2, 1, 1, 1, 1, 1, 1, 1, 2, 1, 2, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0
            ]
        );
    }

    #[test]
    fn tick_boundaries_are_recognised_from_the_first_byte() {
        for message in samples() {
            assert_eq!(
                is_tick_boundary(&message.encode()),
                matches!(message, ServerMessage::TickCompleted { .. })
            );
        }
        assert!(!is_tick_boundary(&[]));
    }

    #[test]
    fn damaged_frames_are_errors_not_panics() {
        assert_eq!(ServerMessage::decode(&[]), Err(ProtocolError::EmptyFrame));
        assert_eq!(
            ServerMessage::decode(&[0]),
            Err(ProtocolError::UnknownMessageKind(0))
        );
        for message in samples() {
            let frame = message.encode();
            for length in 0..frame.len() {
                assert!(
                    ServerMessage::decode(&frame[..length]).is_err(),
                    "{message:?} truncated to {length}"
                );
            }
            let mut trailing = frame.clone();
            trailing.push(0);
            assert!(ServerMessage::decode(&trailing).is_err(), "{message:?}");
        }
    }

    #[test]
    fn a_voxel_edit_outside_the_brick_is_refused() {
        let edit_frame = |voxel_index: u64| {
            let mut writer = ByteWriter::new();
            writer.write_u8(KIND_VOXEL_EDITS);
            writer.write_varint(0); // level
            for coordinate in [0, 0, 0] {
                writer.write_wide_signed(coordinate);
            }
            writer.write_u64(0); // digest
            writer.write_varint(1); // one change
            writer.write_varint(voxel_index);
            writer.write_varint(0); // channel
            writer.write_varint(0); // value
            writer.into_bytes()
        };
        let last_voxel = (BRICK_VOXEL_COUNT - 1) as u64;
        assert!(ServerMessage::decode(&edit_frame(last_voxel)).is_ok());
        assert!(ServerMessage::decode(&edit_frame(last_voxel + 1)).is_err());
        assert!(ServerMessage::decode(&edit_frame(u64::MAX)).is_err());
    }

    #[test]
    fn a_ship_with_terrain_is_told_of_with_the_generator_and_the_extent_and_a_bad_one_is_refused() {
        let frame = |terrain: &dyn Fn(&mut ByteWriter)| {
            let mut writer = ByteWriter::new();
            writer.write_u8(KIND_GRIDS_SPAWNED);
            writer.write_varint(1);
            write_grid(&mut writer, ship());
            write_level(&mut writer, LevelIndex::MAIN);
            write_grid_pose(&mut writer, &sample_grid_pose(0));
            terrain(&mut writer);
            writer.into_bytes()
        };
        let box_of = |low: [i128; 3], high: [i128; 3]| {
            move |writer: &mut ByteWriter| {
                for corner in [low, high] {
                    for component in corner {
                        writer.write_wide_signed(component);
                    }
                }
            }
        };
        // The right bytes are read as the terrain they say.
        let good = frame(&|writer| {
            writer.write_u8(1);
            writer.write_varint(5);
            box_of([-20; 3], [19; 3])(writer);
        });
        let ServerMessage::GridsSpawned(grids) = ServerMessage::decode(&good).unwrap() else {
            panic!("not the message that was written");
        };
        assert_eq!(
            grids[0].content,
            GridContent::Generated(GridTerrainState {
                generator: 5,
                extent: BrickBox::new(
                    BrickCoordinate::new(-20, -20, -20),
                    BrickCoordinate::new(19, 19, 19)
                )
                .unwrap()
            })
        );
        // A flag that is none of the three, a generator beyond 32 bits, corners the wrong way round and a message cut short are not.
        assert!(
            ServerMessage::decode(&frame(&|writer| {
                writer.write_u8(3);
                writer.write_varint(0);
                box_of([0; 3], [1; 3])(writer);
            }))
            .is_err()
        );
        assert!(
            ServerMessage::decode(&frame(&|writer| {
                writer.write_u8(1);
                writer.write_varint(u64::from(u32::MAX) + 1);
                box_of([0; 3], [1; 3])(writer);
            }))
            .is_err()
        );
        assert!(
            ServerMessage::decode(&frame(&|writer| {
                writer.write_u8(1);
                writer.write_varint(0);
                box_of([1; 3], [0; 3])(writer);
            }))
            .is_err()
        );
        assert!(ServerMessage::decode(&good[..good.len() - 1]).is_err());
    }

    #[test]
    fn a_far_ship_is_told_of_with_its_box_and_no_bricks_and_a_bad_box_or_a_cut_message_is_refused()
    {
        let frame = |low: [i128; 3], high: [i128; 3], cut: usize| {
            let mut writer = ByteWriter::new();
            writer.write_u8(KIND_GRIDS_SPAWNED);
            writer.write_varint(1);
            write_grid(&mut writer, ship());
            write_level(&mut writer, LevelIndex::MAIN);
            write_grid_pose(&mut writer, &sample_grid_pose(0));
            writer.write_u8(2);
            for corner in [low, high] {
                for component in corner {
                    writer.write_wide_signed(component);
                }
            }
            let bytes = writer.into_bytes();
            bytes[..bytes.len() - cut].to_vec()
        };
        let ServerMessage::GridsSpawned(grids) =
            ServerMessage::decode(&frame([-3, 0, 5], [10, 2, 5], 0)).unwrap()
        else {
            panic!("not the message that was written");
        };
        assert_eq!(
            grids[0].content,
            GridContent::Far {
                bounds: BrickBox::new(
                    BrickCoordinate::new(-3, 0, 5),
                    BrickCoordinate::new(10, 2, 5)
                )
                .unwrap()
            }
        );
        // (Corners the wrong way round, and a message with the end of the box missing.)
        assert!(ServerMessage::decode(&frame([1; 3], [0; 3], 0)).is_err());
        assert!(ServerMessage::decode(&frame([0; 3], [1; 3], 1)).is_err());
    }

    #[test]
    fn the_root_grid_of_a_level_is_never_told_of_as_a_ship() {
        let root = GridId::root(LevelIndex::new(1));
        for message in [
            ServerMessage::GridsSpawned(vec![GridState {
                id: root,
                level: LevelIndex::MAIN,
                pose: sample_grid_pose(0),
                content: GridContent::Bricks,
            }]),
            ServerMessage::GridsChanged(vec![GridChange {
                id: root,
                pose: sample_grid_pose(0),
            }]),
            ServerMessage::GridsDespawned(vec![root]),
            ServerMessage::GridRails(vec![GridRail {
                id: root,
                rail: None,
                pose: sample_grid_pose(0),
            }]),
        ] {
            assert!(
                ServerMessage::decode(&message.encode()).is_err(),
                "{message:?}"
            );
        }
    }

    #[test]
    fn the_rails_of_ships_and_a_set_clock_are_written_as_the_spec_says() {
        // Kind 22, a count, then for each ship its id, its pose, a flag and the rail with its length.
        let pose = sample_grid_pose(0);
        let mut expected = vec![22, 1];
        expected.extend(
            ServerMessage::GridsChanged(vec![GridChange { id: ship(), pose }]).encode()[2..].iter(),
        );
        expected.extend([1, 3, 9, 8, 7]);
        assert_eq!(
            ServerMessage::GridRails(vec![GridRail {
                id: ship(),
                rail: Some(vec![9, 8, 7]),
                pose,
            }])
            .encode(),
            expected
        );
        let mut none = vec![22, 1];
        none.extend(
            ServerMessage::GridsChanged(vec![GridChange { id: ship(), pose }]).encode()[2..].iter(),
        );
        none.push(0);
        assert_eq!(
            ServerMessage::GridRails(vec![GridRail {
                id: ship(),
                rail: None,
                pose,
            }])
            .encode(),
            none
        );
        let mut clock = vec![23];
        clock.extend(0x0102_0304_0506_0708u64.to_le_bytes());
        assert_eq!(
            ServerMessage::SkyDateSet {
                sky_date: 0x0102_0304_0506_0708
            }
            .encode(),
            clock
        );
        let mut rate = vec![24];
        rate.extend(1_000_000_000u64.to_le_bytes());
        assert_eq!(
            ServerMessage::TimeRateSet {
                rate: 1_000_000_000
            }
            .encode(),
            rate
        );
    }

    #[test]
    fn a_malformed_rail_message_is_refused() {
        let pose = sample_grid_pose(0);
        let good = ServerMessage::GridRails(vec![GridRail {
            id: ship(),
            rail: Some(vec![5; 10]),
            pose,
        }])
        .encode();
        // The flag is at the end of the pose, before the length: a flag that is neither 0 nor 1.
        let flag_position = good.len() - 10 - 1 - 1;
        assert_eq!(good[flag_position], 1);
        let mut wrong_flag = good.clone();
        wrong_flag[flag_position] = 2;
        assert!(ServerMessage::decode(&wrong_flag).is_err());
        // A rail longer than the most (the message up to the flag, then a flag and a length that is one too many).
        let mut too_long = good[..flag_position].to_vec();
        too_long.push(1);
        let mut writer = ByteWriter::new();
        writer.write_bytes(&vec![5; MAXIMUM_RAIL_LENGTH + 1]);
        too_long.extend(writer.into_bytes());
        assert!(ServerMessage::decode(&too_long).is_err());
        // A count that says more ships than the message has bytes for, and a clock cut short.
        assert!(ServerMessage::decode(&[22, 100, 1, 2, 3]).is_err());
        assert!(ServerMessage::decode(&[23, 1, 2, 3]).is_err());
        // Cut at any place, a good message is refused and does not panic.
        for length in 0..good.len() {
            assert!(ServerMessage::decode(&good[..length]).is_err(), "{length}");
        }
    }

    #[test]
    fn a_brick_with_a_malformed_channel_is_refused() {
        let mut frame = ServerMessage::BrickContents {
            grid: GridId::MAIN,
            brick: BrickCoordinate::ORIGIN,
            contents: Arc::new(Brick::from_channels(vec![ChannelStorage::uniform(1)])),
        }
        .encode();
        // Kind, level, three coordinates, brick length, channel count (2 bytes), then the storage tag.
        let tag_position = 1 + 1 + 3 + 1 + 2;
        assert_eq!(frame[tag_position], 0);
        frame[tag_position] = 77;
        assert!(matches!(
            ServerMessage::decode(&frame),
            Err(ProtocolError::MalformedBrick(_))
        ));
    }

    fn arbitrary_brick() -> impl Strategy<Value = Arc<Brick>> {
        proptest::collection::vec((local_voxel_index(), 0u32..40, 0u32..2000), 0..40).prop_map(
            |edits| {
                let fixture = StandardTestLayout::default();
                let mut brick = Brick::new(&fixture.layout);
                for (voxel, material, temperature) in edits {
                    brick.set(fixture.material, voxel, material);
                    brick.set(fixture.temperature, voxel, temperature);
                }
                Arc::new(brick)
            },
        )
    }

    proptest! {
        #[test]
        fn bricks_and_edits_round_trip(
            coordinate in brick_coordinate(),
            contents in arbitrary_brick(),
            changes in proptest::collection::vec((local_voxel_index(), any::<u16>(), any::<u32>()), 0..30),
            digest in any::<u64>(),
            grid in any::<u64>(),
        ) {
            let grid = GridId::new(grid);
            let brick_message = ServerMessage::BrickContents { grid, brick: coordinate, contents };
            prop_assert_eq!(ServerMessage::decode(&brick_message.encode()), Ok(brick_message));
            let edit_message = ServerMessage::VoxelEdits {
                grid,
                brick: coordinate,
                changes: changes
                    .into_iter()
                    .map(|(voxel, channel, value)| VoxelChange { voxel, channel, value })
                    .collect(),
                resulting_digest: digest,
            };
            prop_assert_eq!(ServerMessage::decode(&edit_message.encode()), Ok(edit_message));
        }

        #[test]
        fn decoding_arbitrary_bytes_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..120)) {
            let _ = ServerMessage::decode(&bytes);
        }

        #[test]
        fn changing_any_byte_of_a_valid_frame_never_panics(
            which in 0usize..8,
            position in any::<prop::sample::Index>(),
            replacement in any::<u8>(),
        ) {
            let mut frame = samples()[which].encode();
            let position = position.index(frame.len());
            frame[position] = replacement;
            let _ = ServerMessage::decode(&frame);
        }
    }
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    #[test]
    fn a_line_of_chat_may_be_as_long_as_the_limit_and_no_longer() {
        let longest = ServerMessage::Chat {
            speaker: None,
            text: "a".repeat(MAXIMUM_CHAT_LENGTH),
        };
        assert_eq!(ServerMessage::decode(&longest.encode()), Ok(longest));
        let too_long = ServerMessage::Chat {
            speaker: None,
            text: "a".repeat(MAXIMUM_CHAT_LENGTH + 1),
        };
        assert!(ServerMessage::decode(&too_long.encode()).is_err());
    }

    #[test]
    fn a_speaker_that_is_neither_a_player_nor_the_server_and_a_nickname_that_is_not_valid_are_damage()
     {
        assert!(ServerMessage::decode(&[21, 2, 0]).is_err());
        let mut invalid = vec![21, 1];
        invalid.extend([8; 32]);
        invalid.extend([3, b'a', b' ', b'b', 0]);
        assert!(ServerMessage::decode(&invalid).is_err());
    }
}
