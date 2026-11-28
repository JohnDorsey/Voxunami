//! Coarse cells: what far away voxels are drawn as (`docs/specs/lod-spec.md`).
//!
//! A [`CoarseCell`] stands for a cube of `2^n` voxels along each edge (detail level `n`, [`voxel_space::LevelOfDetail`]): its dominant block, how much of it
//! is filled, how bright it is, and how much of its surface touches air. Eight cells make the cell one level up ([`combine`]); a [`CoarseNode`] is 32 x 32
//! x 32 cells, the coarse counterpart of a brick, and eight nodes make the node one level up.
//!
//! Which nodes of a grid to draw for a viewer, finer near and coarser far, is [`select_nodes`]; for an orthographic view, one level over a box, [`select_orthographic`].
//!
//! Cells are made from stored voxels by `voxel_meshing` (which knows what a face is) and from a density field by `terrain` (which knows what the
//! ground is). They are for drawing only: nothing in the simulation reads them. The nodes of a ship that nothing can generate are kept in a file of their own
//! beside the ship's (`world_storage::far_nodes`), written with [`node_codec`] and the names of the blocks, never their numbers.

mod cell;
mod edited;
mod far_ship;
mod fine_region;
mod node;
pub mod node_codec;
mod orthographic;
mod selection;
mod swap;

pub use cell::{BRIGHTEST_LIGHT_UP_TO_LEVEL, CoarseCell, DRAWN_FILL, FULL_LIGHT, combine};
pub use edited::EditedCubes;
pub use far_ship::{far_ship_empty_cubes, far_ship_nodes_to_send, select_far_ship};
pub use fine_region::FineRegion;
pub use node::{CELLS_PER_NODE, CoarseNode, NODE_EDGE};
pub use orthographic::{OrthographicView, orthographic_level, select_orthographic};
pub use selection::{
    DetailSettings, MAXIMUM_DETAIL_LEVEL, Selection, ViewSelection, Zoom, brick_centre,
    select_around_brick, select_nodes,
};
pub use swap::{
    Refinement, Swap, intermediate_cubes, plan_progressive_swaps, plan_progressive_swaps_between,
    plan_swaps, refinements,
};
