//! Ships as rigid bodies: [`GridBodiesPlugin`] moves the grids of a world with gravity, forces and collisions, using [`physics::BodyWorld`].
//!
//! The plugin keeps a body world for each level that has ships, in step with the server's world: a ship that appears gets a body, the
//! bricks of a ship that change have their colliders and mass made again, the terrain near ships has colliders, and each tick the ships
//! are put where the bodies went. What the blocks mean to a body (the collision of each block, the terrain of a level and the voxels of a ship
//! as sources of it) is in [`collision`], which a game also uses for the bodies of its players.

mod breaking;
pub mod collision;
pub mod connectivity;
pub mod docking;
pub mod joint_desk;
pub mod joints;
mod plugin;

pub use docking::{BlockFace, DockedPair, Docking, DockingSettings, JointKind, UndockError};
pub use joint_desk::JointDesk;
pub use joints::JointSettings;
pub use plugin::{
    BodiesReport, FRAME_RADIUS_BRICKS, GridBodiesConfig, GridBodiesPlugin,
    SETTLING_TERRAIN_BRICKS_PER_TICK, SHIP_BRICKS_PER_TICK,
};
pub use plugin::{JointRigid, joint_axle_kind, joint_ball_kind, joint_hinge_kind};
