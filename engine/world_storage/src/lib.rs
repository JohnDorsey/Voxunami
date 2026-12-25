//! Saving and loading worlds.
//!
//! A world file is a [container] of checksummed sections. The engine defines a few
//! ([engine_sections]); plugins may add their own, which are opaque to everything here. The rule
//! the whole crate is built around: **loading and saving a world must never lose data, even when
//! plugins that wrote it are not installed.**
//!
//! - Content is named by identifier (`plugin:name`) in the file and numbered at runtime. Loading
//!   translates, giving unknown identifiers placeholder entries; saving translates back, so unknown
//!   content is written under its original name.
//! - Channels nobody defines, registry tables nobody supplies, and sections nobody owns are kept
//!   verbatim.
//! - Terrain the generator can reproduce is not stored; only bricks that differ from it are.

mod approach;
mod calendar;
pub mod container;
pub mod engine_sections;
mod exact_offset;
pub mod far_nodes;
pub mod file;
mod fit_orbit;
mod grid_frame;
mod hand_over;
mod hull;
mod moving_grids;
mod planet_materials;
mod private_world;
pub mod rail;
mod ship_file;
mod ship_files;
#[cfg(feature = "test-support")]
pub mod test_support;
mod translation;
mod world;

pub use calendar::{CalendarTime, SkyCalendar};
pub use container::{ContainerError, Section};
pub use engine_sections::GeneratorRecipe;
pub use grid_frame::GridFrame;
pub use hull::HullBox;
#[cfg(any(test, feature = "test-support"))]
pub use moving_grids::RenumberError;
pub use moving_grids::{GridStore, GridTerrain, GroupCentre, MovingGrid, ParkedGrid, PilotLogout};
pub use planet_materials::{DescribedMaterial, PlanetWithSlots};
pub use private_world::{
    Fingerprint, GeneratorVersion, MaterialGenerator, MaterialOrigin, MaterialRecord, PrivateFile,
    PrivateFileError, PrivateWorld, WithoutPrivateFile, private_file_beside,
};
pub use ship_file::{
    ParsedShip, ShipContents, ShipFileError, ShipFlight, ShipFormat, flight_id, rail_id, ship_id,
    terrain_id,
};
pub use ship_files::{
    DirectoryShipFiles, MemoryShipFiles, NotAShipFileName, ShipFileName, ShipFiles,
};
pub use translation::{SourceTranslator, TranslationError};
pub use voxel_space::LevelIndex;
pub use world::{
    BrickSource, FarFileMaker, LevelData, LevelError, LoadContext, LoadError, LoadReport,
    ParsedWorld, RecipeError, SaveError, SavedShip, ShipLoadError, ShipParkError, WorldData,
    WorldSave, WorldTimes, describe_date, describe_sky_date,
};
