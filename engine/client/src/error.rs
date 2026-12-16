use protocol::{EntityId, ProtocolError, Tick};
use voxel_space::{BrickCoordinate, GridId, LevelIndex};
use world_storage::{LoadError, TranslationError};

/// Why a client could not follow its server's stream. After any of these the client's view cannot be
/// trusted, and the usual response is to disconnect and reconnect.
#[derive(Clone, Debug, thiserror::Error)]
pub enum ClientError {
    #[error("the connection is closed")]
    ConnectionClosed,
    #[error("the server disconnected this client: {0}")]
    DisconnectedByServer(String),
    #[error("a frame from the server could not be understood: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("the server speaks protocol version {0}, which this program does not")]
    UnsupportedProtocolVersion(u32),
    #[error("the server's world description could not be loaded: {0}")]
    WorldDescription(String),
    #[error("the server sent something its own tables do not account for: {0}")]
    Translation(#[from] TranslationError),
    #[error("the server sent {0} at a time the conversation does not allow it")]
    UnexpectedMessage(&'static str),
    #[error("tick {found} arrived where tick {expected} was due")]
    TickOutOfOrder { expected: Tick, found: Tick },
    #[error(
        "the server sent contents for brick {1} of {0}, outside the region it was told to watch"
    )]
    BrickOutsideWatchedRegion(GridId, BrickCoordinate),
    #[error("the server sent changes to brick {1} of {0}, which this client has no contents for")]
    EditToUnknownBrick(GridId, BrickCoordinate),
    #[error("brick {1} of {0} differs from the server's after applying its changes")]
    OutOfSync(GridId, BrickCoordinate),
    #[error("the server told this client of {0}, which it already knew")]
    GridAlreadyKnown(GridId),
    #[error("the server named {0}, which this client was not told of")]
    UnknownGrid(GridId),
    #[error("the server sent a rail for {0} that cannot be read")]
    BadRail(GridId),
    #[error(
        "the server gave {grid} a rail that goes round {parent}, which is not a ship with a lower number that this client places from a rail"
    )]
    RailParent { grid: GridId, parent: GridId },
    #[error(
        "the server sent a place for {0}, which it told this client to place itself, and the client's own place for it is another"
    )]
    RailDisagrees(GridId),
    #[error(
        "the server sent a place for {0}, which it told this client to place itself from its rail"
    )]
    PosedARailedGrid(GridId),
    #[error("the server sent a brick of {0}, which it told of as far away, a ship that has none")]
    BrickOfAFarGrid(GridId),
    #[error("the server named {0}, which its world description does not have")]
    UnknownLevel(LevelIndex),
    #[error("the server told this client of {0}, which it already knew")]
    EntityAlreadyKnown(EntityId),
    #[error("the server changed or removed {0}, which this client was not told of")]
    UnknownEntity(EntityId),
    #[error("the server sent the pack {pack} wrongly: {reason}")]
    BadPack { pack: String, reason: String },
    #[error("the server replaced the package in a way this client cannot follow: {0}")]
    PackageReplacement(String),
}

impl From<LoadError> for ClientError {
    fn from(error: LoadError) -> Self {
        Self::WorldDescription(error.to_string())
    }
}
