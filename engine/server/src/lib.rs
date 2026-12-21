//! The authoritative game server.
//!
//! A [`Server`] owns the world and runs the game's ticks. Clients connect through
//! [`transport`] connections, say which bricks they want to watch, and are sent those bricks (only the
//! ones that differ from what the client can generate itself) and every change to them. What the
//! game does is supplied as [`GameLogic`]; the server knows nothing about any particular game.
//!
//! Scaling: a client costs the server work in proportion to what it watches, never to the size of the
//! world. Finding the clients an edit concerns is currently a scan of all clients; a spatial index
//! over their watched regions is the step that takes this from dozens to thousands of clients.

mod command_line;
mod config;
mod far_ship_settings;
mod game_logic;
mod generated_cache;
mod grid_replication;
mod grid_view;
mod interest;
mod merge;
mod nicknames;
mod packs;
mod planet_materials;
mod prefetch;
mod rail_settings;
mod replication;
mod server;
mod server_world;
mod ship_settings;
mod structure_change;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use command_line::CommandLine;
pub use config::ServerConfig;
pub use far_ship_settings::{FarShipSettings, LEAVING_FRACTION};
pub use game_logic::GameLogic;
pub use grid_view::{GridView, ServerGrid};
pub use merge::{MergeError, MergePlan, TurnValues};
pub use packs::ServedPack;
pub use rail_settings::{RailSettings, RailSettingsError};
pub use server::{LeaveReason, PackageReplacementError, Server, ServerError, StepReport};
pub use server_world::{
    AccessError, Audience, ChannelChange, ContactRoom, DateJump, DetachError, FlightState,
    GridForce, GridTorque, MOST_BRICKS_MADE_TOGETHER, NotCoasting, PredictedRail, Prediction,
    PredictionEnd, RailGroup, RailWork, ServerWorld, ShipStorageError, SplitError, SplitPart,
    WarpHolder,
};
pub use ship_settings::{LogoutPolicy, ShipSettings, ShipSettingsError};
pub use structure_change::{StructureChange, VoxelsCarried};
