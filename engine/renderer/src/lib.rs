//! Draws voxel bricks with wgpu.
//!
//! The renderer is built to run on integrated GPUs: meshes are packed 8-byte quads expanded in the
//! vertex shader, bricks outside the view are culled before any GPU work, and distance fog hides
//! the edge of the loaded world so a short view distance looks intentional.
//!
//! Besides bricks it draws avatars: a small figure for each other player, in one of a fixed set of colours.
//!
//! Placement is camera-relative. Each brick's offset from the camera is computed from exact
//! integer brick coordinates, so images are identical wherever in the world the scene is.

mod block_textures;
mod camera;
mod contact_volume;
mod crosshair;
mod engine_shaders;
mod graphics_context;
mod mesh_store;
mod occupancy_volume;
mod overlay;
mod shader_pack;
mod shader_settings;
mod shadow;
mod shadow_maps;
mod sky;
mod sun;
mod sun_boxes;
mod voxel_renderer;

pub use block_textures::{
    MOST_PICTURE_SIZES, MOST_PICTURES_OF_A_SIZE, PictureSize, PictureWrite, PictureWriteError,
};
pub use camera::{Camera, Frustum, Projection};
pub use engine_shaders::{EngineShaderError, EngineShaderTexts};
pub use graphics_context::{
    AdapterPreference, GraphicsContext, GraphicsError, describe, new_instance,
};
pub use occupancy_volume::VolumeStatistics;
pub use overlay::OverlayRect;
pub use shader_pack::{
    DEFAULT_RELIEF, Relief, SHADER_PACK_INTERFACE, ShaderPack, ShaderPackError, ShaderPackProblem,
    default_lighting,
};
pub use shader_settings::{
    DEFAULT_SCENE_LIFT, SettingChoices, SettingDeclaration, SettingKind, SettingValue,
    engine_settings,
};
pub use shadow::{
    BLEND_FROM, CASCADE_RESOLUTION, Cascade, DEPTH_BIAS_TEXELS, EDGE_TEXELS, FACING_FULL_FROM,
    FIRST_HALF_WIDTH, FITTED_REACH, HIGHEST_CASTER, LightBasis, MAP_LAYERS, MAXIMUM_CASCADES,
    SKY_CASCADES, SKY_INNER_TAP_RADIUS, SKY_TAP_RADIUS, SKY_TAPS, SKY_WALL_PUSH,
    SMALLEST_CASTER_TEXELS, cascade_for, facing, half_widths, reach_of, sky_half_widths, sky_place,
    texel_of,
};
pub use sky::{
    DistantBody, Heavens, LEAST_BODY_PIXELS, MAXIMUM_DISTANT_BODIES, SMALL_BODY_MAGNIFICATION,
    STAR_CELL_ANGLE, STAR_CELLS_ACROSS, STAR_CHANCE, SUN_DISC_RADIUS, Star, StarCell, star_cell_of,
    star_hash, star_in_cell,
};
pub use sun::{
    FAR_TURNED_FROM, MAXIMUM_SUN_BALLS, MOST_OF_A_BALL, NEAR_UNTURNED_TO, SUN_DISC_SOFTNESS,
    SunBall, SunOccluder, Sunlight, TURNED_NO_MORE_FROM, TURNED_UP_TO, TWILIGHT_SOFTNESS,
    balls_and_ground, daylight_at, sun_visibility, sunlight, zenith,
};
pub use voxel_renderer::{
    AVATAR_COLOR_COUNT, Atmosphere, Avatar, ContactDebug, DEFAULT_CORNER_SHADE,
    DEFAULT_PICTURE_DISTANCE, EntityBox, EntityShape, HeldMesh, MAXIMUM_GAME_MATERIALS,
    RenderStatistics, VoxelRenderer, srgb_to_linear_color,
};
