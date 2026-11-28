use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroU64;
use std::sync::Arc;

use block_models::{BlockDefinition, BlockTable, Shape, ShapeBox};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use region_octree::BrickCube;
use voxel_grid::ChannelStorage;
use voxel_meshing::{
    BrickChannels, BrickNeighbourhood, BrickOccupancy, PackedBrickMesh, PackedDetailedQuad,
    PackedQuad, mesh_brick,
};
use voxel_space::{
    BRICK_VOXEL_COUNT, BrickCoordinate, GridId, GridPose, LocalVoxelIndex, Orientation,
    WorldPosition,
};
use wgpu::util::DeviceExt;

use crate::block_textures::{
    BlockTextures, PictureSize, PictureWrite, PictureWriteError, has_relief, relief_of,
    words_with_relief_flags,
};
use crate::camera::{Camera, Frustum, Projection};
use crate::contact_volume::{ContactGpu, WindowUniform, WindowsUniform};
use crate::crosshair::Crosshair;
use crate::engine_shaders::{EngineShaderError, EngineShaderTexts};
use crate::graphics_context::GraphicsContext;
use crate::mesh_store::MeshStore;
use crate::occupancy_volume::{
    MAXIMUM_WINDOWS, SLOT_BYTES, Volume, VolumeKey, VolumeStatistics, WINDOW_BRICKS, WINDOW_ENTRIES,
};
use crate::overlay::{Overlay, OverlayRect};
use crate::shader_pack::{DEFAULT_LIGHTING, Relief, ShaderPack, ShaderPackError, Shading};
use crate::shader_settings::{SettingChoices, SettingDeclaration, ShaderSettings};
use crate::shadow::{
    Cascade, LightBasis, MAP_LAYERS, MAXIMUM_CASCADES, SKY_CASCADES, SUN_DRIFT, half_widths,
    sky_half_widths,
};
use crate::shadow_maps::{
    Casters, ShadowPipelines, ShadowTarget, comparison_sampler, shadow_frame_layout,
};
use crate::sky::{Heavens, SUN_DISC_RADIUS};
use crate::sun::{
    MAXIMUM_SUN_BALLS, SUN_DISC_SOFTNESS, SunOccluder, TWILIGHT_SOFTNESS, balls_and_ground,
    length_and_direction, zenith,
};
use crate::sun_boxes::nearest_sun_boxes;

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Radius of a sphere around a brick: half the diagonal of a 32-voxel cube.
const BRICK_BOUNDING_RADIUS: f32 = 27.72;
const BRICK_CENTER_OFFSET: f32 = 16.0;
/// How many cells a brick (or a coarse node) is wide: its quads are on planes from 0 to this along each axis.
const BRICK_WIDTH_IN_CELLS: f32 = 32.0;
/// How many quads of shadow maps may be drawn again in a frame to keep them up to date (a map that is wrong is always drawn again, and one map is always allowed): a cascade
/// keeps its map while the camera stays near the middle of it, and drawing the terrain of a whole picture is most of what shadows cost.
const REFRESH_BUDGET_QUADS: usize = 1_500_000;
/// What the calls that draw one thing into a shadow map cost, in quads (see [`REFRESH_BUDGET_QUADS`]).
const SHADOW_CALL_COST_QUADS: usize = 300;
/// Things that move (other players, boxes, ships) are drawn into the maps whose texels are this wide, in voxels, or less: a figure of two voxels is no shadow in a cascade of
/// texels of several, and a map that held it would have to be drawn again whenever it moved.
const DYNAMIC_CASTER_TEXEL_LIMIT: f32 = 1.0;

/// How many frames a map of terrain that has changed (a brick came or went, or was edited) is kept before it is drawn again: none for the fine cascades, so that a block that
/// is placed has its shadow at once, and more for each coarser, which have more terrain to draw and shadows that a texel's change of would not be seen in.
fn terrain_refresh_age(index: usize) -> u64 {
    1 << index.saturating_sub(2)
}

/// A placement is the position of the brick's corner relative to the camera (a `vec4`), the three columns of the turn of the grid it
/// is in (a `mat3x3`, each column padded to a `vec4`), and the number of the window of voxels that block the sun that its faces are traced in (a `vec4<u32>`, of which the
/// first is used).
const PLACEMENT_SIZE: u64 = 80;

/// How many different avatar colours there are. Their material values are the last of all the values a quad can
/// carry (`AVATAR_MATERIAL_BASE` and the 15 after it), which no game material can reach, so games have every
/// value below [`MAXIMUM_GAME_MATERIALS`].
pub const AVATAR_COLOR_COUNT: usize = 16;
/// The material value of the first avatar colour. The shader knows it too (`AVATAR_BASE` in `voxel.wgsl`).
pub(crate) const AVATAR_MATERIAL_BASE: u32 =
    voxel_meshing::MAXIMUM_MATERIAL - AVATAR_COLOR_COUNT as u32 + 1;
/// How many materials a game may have: a block and a colour for each state of each block that has colours. They are in a
/// buffer of the GPU of 16 bytes each (16 MiB at most), so the number is a choice, not a limit of the picture's format
/// (which has room for 16 million).
pub const MAXIMUM_GAME_MATERIALS: usize = 1 << 20;
/// sRGB, chosen to be told apart from each other and from the usual terrain colours.
const AVATAR_COLORS: [[f32; 3]; AVATAR_COLOR_COUNT] = [
    [1.00, 0.20, 0.20],
    [0.20, 0.45, 1.00],
    [1.00, 0.85, 0.10],
    [0.75, 0.25, 0.95],
    [1.00, 0.55, 0.05],
    [0.10, 0.90, 0.90],
    [1.00, 0.45, 0.75],
    [0.95, 0.95, 0.95],
    [0.10, 0.10, 0.12],
    [0.55, 0.95, 0.15],
    [0.55, 0.30, 0.10],
    [0.30, 0.30, 0.95],
    [0.90, 0.10, 0.50],
    [0.20, 0.65, 0.55],
    [0.65, 0.65, 0.20],
    [0.50, 0.50, 0.60],
];
/// An avatar's mesh is a voxel model in a brick; this local voxel is where the player's eyes are.
const AVATAR_EYE_VOXEL: u8 = 16;
/// Radius of a sphere around an avatar, for culling.
const AVATAR_BOUNDING_RADIUS: f32 = 2.0;

/// Another player, drawn where their eyes are: a head over a body, in a colour of their own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Avatar {
    /// Where the player's eyes are.
    pub position: WorldPosition,
    /// Which of the [`AVATAR_COLOR_COUNT`] colours; larger numbers wrap around.
    pub color: u32,
}

/// Radius of a sphere around an entity's box, for culling.
const ENTITY_BOX_BOUNDING_RADIUS: f32 = 1.0;

/// What an entity that is drawn as a thing without a model is shaped like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EntityShape {
    /// A box of the size the [`EntityBox`] says.
    #[default]
    Box,
    /// A ball of half a voxel across (the ball of a joint), made of boxes as the world is: a cross of four, with a flat top and bottom, the size being ignored.
    Ball,
    /// A cylinder of half a voxel across and half a voxel long (the cylinder of a hinge), made of boxes as the world is, with its length along its own x axis (turned as the box's
    /// [`EntityBox::orientation`] says), the size being ignored.
    Cylinder,
}

/// The boxes that a ball is made of, in eighths of a voxel in a cell of eight, about its middle: a plus of two boxes that is four across and two high, and a cap on it and under it that is two across
/// and one high (so it is four eighths, half a voxel, across and high, and has no corners).
pub(crate) fn ball_boxes() -> [ShapeBox; 4] {
    [
        ShapeBox {
            min: [2, 3, 3],
            max: [6, 5, 5],
        },
        ShapeBox {
            min: [3, 3, 2],
            max: [5, 5, 6],
        },
        ShapeBox {
            min: [3, 2, 3],
            max: [5, 3, 5],
        },
        ShapeBox {
            min: [3, 5, 3],
            max: [5, 6, 5],
        },
    ]
}

/// The boxes that a cylinder is made of, in eighths of a voxel in a cell of eight, about its middle: the round of the ball's plus (two boxes, four across and two thick, crossing) four long, along x. Seen
/// from the end it is the ball's cross (12 of 16 cells), and from the side a whole square of 16.
pub(crate) fn cylinder_boxes() -> [ShapeBox; 2] {
    [
        ShapeBox {
            min: [2, 2, 3],
            max: [6, 6, 5],
        },
        ShapeBox {
            min: [2, 3, 2],
            max: [6, 5, 6],
        },
    ]
}

/// Where the corner of the mesh of an entity's box is to be put, and how the mesh is turned, for the middle of its voxel to be at `relative` (from the camera) with the turn `orientation`: the
/// mesh is a voxel in the middle of a brick, turned about that voxel's middle, so the corner is where the turned middle is not. No turn leaves the box upright in the world, as it always was.
fn entity_box_corner(relative: Vec3, orientation: Orientation) -> (Vec3, [[f32; 3]; 3]) {
    let eye = Vec3::splat(f32::from(AVATAR_EYE_VOXEL) + 0.5);
    if orientation == Orientation::IDENTITY {
        return (relative - eye, NO_TURN);
    }
    let turn = GridPose::new(
        WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
        orientation,
    )
    .rotation_matrix()
    .map(|row| row.map(|entry| entry as f32));
    let turned_eye = Vec3::new(
        turn[0][0] * eye.x + turn[0][1] * eye.y + turn[0][2] * eye.z,
        turn[1][0] * eye.x + turn[1][1] * eye.y + turn[1][2] * eye.z,
        turn[2][0] * eye.x + turn[2][1] * eye.y + turn[2][2] * eye.z,
    );
    (relative - turned_eye, turn)
}

/// An entity drawn as a box: a thing that is not a player, and has no model yet (an item on the ground).
/// Boxes are placed like avatars, and made like blocks that do not fill their cell, so their sizes are in
/// eighths of a voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityBox {
    /// The middle of the box.
    pub position: WorldPosition,
    /// How big the box is along each axis, in eighths of a voxel. Each is made even and from 2 to 8, so that
    /// the box can be centred on `position`. (A ball is of one size, and ignores this.)
    pub size: [u8; 3],
    /// The palette value it is drawn in (the same values the blocks of the world are drawn in); the values
    /// the avatars use are not for boxes.
    pub material: u32,
    /// What it is shaped like.
    pub shape: EntityShape,
    /// How it is turned, about the middle of the box: none for a thing that stands upright in the world (an item, a ball); a cylinder is turned so that its length runs the way it should.
    pub orientation: Orientation,
}

impl EntityBox {
    /// What the box is made of, as the renderer remembers its mesh: the size made even and put from 2 to 8 (a ball's is its own), and the material put among the game's.
    pub(crate) fn key(&self) -> (u32, [u8; 3], EntityShape) {
        let material = self.material.clamp(1, MAXIMUM_GAME_MATERIALS as u32 - 1);
        let size = match self.shape {
            EntityShape::Box => self.size.map(|size| size.clamp(1, 8).div_ceil(2) * 2),
            EntityShape::Ball | EntityShape::Cylinder => [4; 3],
        };
        (material, size, self.shape)
    }
}

/// The mesh of a box of one material and size: a voxel at the middle of a brick whose shape is a box.
fn box_mesh(material: u32, size: [u8; 3], shape: EntityShape) -> PackedBrickMesh {
    let mut values = vec![0u32; BRICK_VOXEL_COUNT];
    let at = LocalVoxelIndex::new(AVATAR_EYE_VOXEL, AVATAR_EYE_VOXEL, AVATAR_EYE_VOXEL);
    values[at.index()] = 1;
    let storage = ChannelStorage::from_values(&values);
    let shape = match shape {
        EntityShape::Box => Shape::from_boxes(&[ShapeBox {
            min: size.map(|size| (8 - size) / 2),
            max: size.map(|size| (8 + size) / 2),
        }]),
        EntityShape::Ball => Shape::from_boxes(&ball_boxes()),
        EntityShape::Cylinder => Shape::from_boxes(&cylinder_boxes()),
    };
    let solid = BlockDefinition::cube([0.5; 3]).with_shapes(vec![shape]);
    let air = BlockDefinition::air();
    let definitions: Vec<Option<&BlockDefinition>> = vec![Some(&air), Some(&solid)];
    with_material(
        mesh_brick(
            &BrickNeighbourhood {
                center: BrickChannels::blocks_only(&storage),
                neighbours: [None; 6],
            },
            &BlockTable::from_definitions(&definitions),
        )
        .pack(),
        material,
    )
}

/// What a binding of the pictures of one size is: an array of filterable colour textures.
/// The layout of what the shadow passes bind when they read pictures: the frame's uniform with an offset for each cascade's copy, the palette (to find a face's picture), and the
/// pictures and their sampler (to find where it is clear). The same bindings, by number, as the picture's own frame layout.
fn shadow_picture_layout(device: &wgpu::Device, frame_size: u64) -> wgpu::BindGroupLayout {
    let picture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: picture_array_type(),
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("shadow picture layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(frame_size),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(16),
                },
                count: None,
            },
            picture(4),
            picture(5),
            picture(6),
            picture(7),
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// The layout of the bind group that holds the companions of the pictures, an array for each size of each kind: the specular pictures (bindings 0 to 3: emission, for now) and
/// the normal pictures (bindings 4 to 7: bumps). It is the fourth group, which only the pipelines that draw pictures have in their layout. It is a group of its own, and not more
/// bindings of the frame's, so that the pipelines that draw no pictures keep the layout they had before there were companions (the integrated AMD card's shadow tests flake
/// less with it, it was thought: `docs/test-flakes.md`; it is kept as the layout that grows without touching the others).
fn companion_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..2 * crate::MOST_PICTURE_SIZES as u32)
        .map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: picture_array_type(),
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("companion layout"),
        entries: &entries,
    })
}

fn picture_array_type() -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    }
}

/// A palette as the shader reads it: linear RGB (sRGB in), and one magenta entry if there are none, since a buffer is not empty. The fourth number of an entry is
/// 1.0, or if the entry has a picture (`words` is parallel to the colours, 0 for none) the number whose bits are those of 1.0 with the picture's word under them: a
/// number between 1 and 2, which nothing in a GPU's path changes, and which the shader reads back as bits.
fn linear_palette(colors: &[[f32; 3]], words: &[u32]) -> Vec<[f32; 4]> {
    assert!(
        words.is_empty() || words.len() == colors.len(),
        "a picture word for each colour, or none at all"
    );
    let mut linear: Vec<[f32; 4]> = colors
        .iter()
        .enumerate()
        .map(|(index, color)| {
            let [red, green, blue] = srgb_to_linear_color(*color);
            let word = words.get(index).copied().unwrap_or(0);
            assert!(word < 1 << 23, "a picture word is under 2^23");
            [red, green, blue, f32::from_bits(ONE_BITS | word)]
        })
        .collect();
    if linear.is_empty() {
        linear.push([1.0, 0.0, 1.0, 1.0]);
    }
    linear
}

/// The bits of 1.0: the fourth number of a palette entry is these with the word of its picture in the bits below.
const ONE_BITS: u32 = 0x3F80_0000;

/// How far from the camera, in voxels, a picture on a face begins to fade into the face's flat colour, until the player says otherwise.
pub const DEFAULT_PICTURE_DISTANCE: f32 = 64.0;

/// The fade of a picture lasts this share of the distance it begins at.
const PICTURE_FADE_SHARE: f32 = 0.25;

/// The same mesh with every quad given this material value, whatever it had. (A mesh is made with a small block number, not with
/// a table that has a block for each of the million values there can be.)
fn with_material(mut mesh: PackedBrickMesh, material: u32) -> PackedBrickMesh {
    const MATERIAL_BITS: u32 = 0x00FF_FFFF;
    for quad in &mut mesh.quads {
        quad.material = quad.material & !MATERIAL_BITS | material;
    }
    for quad in &mut mesh.detailed {
        quad.words[3] = quad.words[3] & !MATERIAL_BITS | material;
    }
    mesh
}

/// The mesh of an avatar of one colour: two voxels, the head with the eyes in it over the body.
fn avatar_mesh(color: usize) -> PackedBrickMesh {
    let mut values = vec![0u32; BRICK_VOXEL_COUNT];
    for y in [AVATAR_EYE_VOXEL - 1, AVATAR_EYE_VOXEL] {
        let at = LocalVoxelIndex::new(AVATAR_EYE_VOXEL, y, AVATAR_EYE_VOXEL);
        values[at.index()] = 1;
    }
    let storage = ChannelStorage::from_values(&values);
    // The mesh is made of block 1 (an opaque cube, air being 0) and given the avatar's material value.
    with_material(
        mesh_brick(
            &BrickNeighbourhood {
                center: BrickChannels::blocks_only(&storage),
                neighbours: [None; 6],
            },
            &BlockTable::of_cubes(&[false, true]),
        )
        .pack(),
        AVATAR_MATERIAL_BASE + color as u32,
    )
}

/// Colours are given in sRGB, as in an image editor; the renderer converts them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Atmosphere {
    pub sky_color: [f32; 3],
    /// Distance in voxels where distant terrain starts to fade into the sky.
    pub fog_start: f32,
    /// Distance in voxels where it has fully faded.
    pub fog_end: f32,
    /// Direction towards the sun (need not be normalized).
    pub sun_direction: [f32; 3],
    /// The direction the sides of faces are shaded by, if it is not the sun's: a face is a little brighter the more it looks along it, whatever lights it (the lamps and
    /// the ambient light; the sun lights by its own direction). `None`, the default, is the sun's direction. A world whose sun moves sets it, so that a lamp lights a
    /// wall as it did at every time of the day.
    pub side_direction: Option<[f32; 3]>,
    /// How bright, from 0 to 255, a face is that no light reaches. A face's brightness is its light
    /// and this one combined like screen blending in an image editor (each as a fraction of full
    /// brightness, one minus the product of what is missing from each), so light adds to the
    /// ambient and never goes beyond full. 0, the default, is no ambient light: brightness is the
    /// face's light alone.
    pub ambient_light: u8,
    /// How bright, from 0 to 255, the sun makes a face that looks straight at it and that nothing is in the way of (see [`VoxelRenderer::set_sun_occluders`]): by the
    /// cosine of the angle between the face and `sun_direction`. It adds to the face's light and the ambient light like another screen blend. 0, the default, is a world
    /// with no sun: its pictures are as they were.
    pub sun_light: u8,
    /// How bright, from 0 to 255, the sky makes every face the sun can reach, from whichever side (a face on the side away from the sun is shaded as ever). The sky is
    /// the sun's light scattered, so it goes where the sun does: a place the sun does not reach has none. 0 is none.
    pub sky_light: u8,
    /// Whether the terrain and everything drawn casts shadows (see `crate::shadow`): the sun lights only what it reaches, and the sky's light is cut to
    /// [`Atmosphere::sky_light_in_shadow`] where it does not. The renderer draws the shadow maps for it (they cost a second drawing of what is near the sun's way,
    /// finest for what is near the camera), and only while there is a sun or a sky light to shade. `false`, the default, is no shadows, and pictures as they were.
    pub shadows: bool,
    /// The share, from 0 to 255, of the sky's light that reaches a place the sun does not (one in the shadow of the terrain, or a face turned from the sun), while
    /// [`Atmosphere::shadows`] are on: the sky is scattered light, so a shadow is not black, but it is not told how much of the sky is hidden, which only a cave knows. 255, the
    /// default, is no darkening at all.
    pub sky_light_in_shadow: u8,
    /// The share, from 0 to 255, of the sky's light that reaches a place with the terrain over it (a roof, a hill over a cave, an overhang), while [`Atmosphere::shadows`] are on
    /// and there is a ground or a planet to say which way is up (see [`VoxelRenderer::set_sun_occluders`]): the sky is over a place as far as the terrain seen from straight
    /// above is not, over the columns round the place (13 of them, out to 8 voxels; a place on a wall is the one in front of it, 9 voxels out), and only near the camera (the
    /// four maps reach 11, 39, 94 and 205 voxels); farther the sky is taken to be open. The renderer draws a second set of maps for it, of the terrain from above, which are
    /// kept while the camera stays near the middle of each and the terrain does not change, whatever the sun does. 255, the default, is no cover counted at all, and
    /// pictures as they were; 0 is a cave that is black by day.
    pub sky_light_under_cover: u8,
    /// How bright, from 0 to 255, the light of the stars and the night sky makes every face the sun does not reach, where the sky is open over it (a face under a roof, with the
    /// cover of the sky counted by [`Atmosphere::sky_light_under_cover`] and the shadows on, gets the share of it that one says: a cave is as dark at night as by day). It is
    /// the sky's light at night: it goes as the sun's goes (none by day, all of it once the sun is hidden from the place), and it lights faces the way the sky does. 0, the default,
    /// is a black night.
    pub night_light: u8,
    /// What is in the sky besides its colour: the stars, and the sun as a disc with a glow (see [`Heavens`]). Drawn before the terrain, so the terrain hides it. The default is an
    /// empty sky, and then nothing is drawn for it and pictures are as they were.
    pub heavens: Heavens,
}

impl Default for Atmosphere {
    fn default() -> Self {
        Self {
            sky_color: [0.55, 0.72, 0.92],
            fog_start: 400.0,
            fog_end: 900.0,
            sun_direction: [0.4, 0.8, 0.3],
            side_direction: None,
            ambient_light: 0,
            sun_light: 0,
            sky_light: 0,
            shadows: false,
            sky_light_in_shadow: 255,
            sky_light_under_cover: 255,
            night_light: 0,
            heavens: Heavens::default(),
        }
    }
}

/// What a frame drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStatistics {
    /// Bricks and coarse nodes drawn.
    pub bricks_drawn: usize,
    /// Of those, the coarse nodes.
    pub coarse_nodes_drawn: usize,
    pub bricks_culled: usize,
    /// Whole-voxel quads and detailed quads together.
    pub quads_drawn: usize,
    /// Of those, the detailed ones.
    pub detailed_quads_drawn: usize,
    /// Of the quads of the bricks and nodes drawn, how many were not sent to the graphics card because they are on faces that cannot look at the camera.
    pub quads_looking_away_skipped: usize,
    pub avatars_drawn: usize,
    pub entity_boxes_drawn: usize,
    /// How many cascades of the shadow map were drawn again this frame (0 while there are no shadows, or no sun to cast them, and while the maps are kept), and how many things
    /// were drawn into them in all.
    pub shadow_cascades_drawn: usize,
    pub shadow_casters_drawn: usize,
    /// How many cascades of the sky's maps (the terrain seen from straight above, for [`Atmosphere::sky_light_under_cover`]) were drawn again this frame.
    pub sky_cascades_drawn: usize,
    /// How many windows of voxels that block the sun the faces were walked in this frame (0: the picture was drawn with the shader that has no walk of the sun's ray, which is
    /// the case while no voxel that blocks the sun was told of, and while there are no shadows; the faces are shaded at their corners all the same where some voxel was told of).
    pub traced_windows: usize,
    /// Whether the walk was the one that goes through the eighths of voxels that block the sun in part (some brick has such voxels), which is a shader of its own and slower.
    pub walked_shapes: bool,
    /// Whether the walk was the one that also goes through the windows of the grids other than the face's own (two or more windows are traced), which is a shader of its own and
    /// slower.
    pub walked_other_windows: bool,
    /// Whether the walk was the one that also tests the sun's ray against the boxes of the nearest entities (an avatar or a box is set, and the walk is asked to know them), which
    /// is a shader of its own and slower.
    pub walked_entities: bool,
}

/// What the shader that walks the sun's ray through the voxels draws instead of the picture, to look at the walk alone (a tool for the tests of the walk, and for whoever
/// writes a shader that uses it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContactDebug {
    /// The picture.
    #[default]
    Off,
    /// White where the sun's ray from the face is not blocked within `cells` cells, black where it is, and nothing else: no light, no fog, no picture. 0 cells is as many as
    /// the renderer would search for the face. Faces in no window of voxels, and faces that do not look at the sun, are white. It is drawn only while some voxel that blocks
    /// the sun was told of.
    Answer { cells: u32 },
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_projection: [[f32; 4]; 4],
    fog_color: [f32; 4],
    fog_range: [f32; 4],
    sun_direction: [f32; 4],
    side_direction: [f32; 4],
    /// x: the sun's light, y: the sky's (0 to 1), z: 1 if the level's ground is flat, w: how many balls follow.
    sun_light: [f32; 4],
    /// The balls that can hide the sun: the middle relative to the camera and the radius.
    sun_balls: [[f32; 4]; MAXIMUM_SUN_BALLS],
    /// x: how many cascades there are (0: no shadows), y: the share of the sky's light that reaches a place in a shadow, z: the share that reaches a place with the terrain over
    /// it, w: how many cascades of the sky there are (0: the cover is not counted).
    shadow: [f32; 4],
    cascades: [CascadeUniform; MAXIMUM_CASCADES],
    /// The cascades of the sky: maps of the terrain seen from straight above.
    sky_cascades: [CascadeUniform; SKY_CASCADES],
    /// From a point on the near plane in clip space to the direction it looks along, relative to the camera (the inverse of `view_projection`): the sky is drawn from it.
    sky_rays: [[f32; 4]; 4],
    /// The rows of the frame of the field of stars (a direction of the world, in the field).
    star_frame: [[f32; 4]; 3],
    /// The sun's disc: the linear colour (xyz) and the angular radius in radians (w).
    sun_disc: [f32; 4],
    /// x: how brightly the stars shine, y: how bright the glow round the sun is, z: how many radians a pixel is across, w: the night light (0 to 1).
    heavens: [f32; 4],
    /// Linear RGB of each avatar colour.
    avatars: [[f32; 4]; AVATAR_COLOR_COUNT],
    /// x: how far from the camera a picture on a face begins to fade into the face's flat colour, y: how far it is gone (0: pictures are not drawn), z: 1 if each pixel of
    /// a picture is wholly in the light or wholly in the shade (`pixelated_place` in `pictures_on.wgsl`), 0 if not.
    pictures: [f32; 4],
    /// x: how much one level of the shade of the corners of a face darkens it (`SHADE_PER_LEVEL`'s place, [`VoxelRenderer::set_corner_shade`]).
    shade: [f32; 4],
}

/// How much a level of the shade of the corners of a face darkens its ambient light, unless [`VoxelRenderer::set_corner_shade`] says another: a fifth, so that the darkest corner
/// (level 3) keeps two fifths.
pub const DEFAULT_CORNER_SHADE: f32 = 0.2;

/// A cascade of the shadow map as the shader has it: the matrix from a place relative to the camera to the map, how far from the camera the cascade is looked in,
/// the width of a texel in voxels, the depth range in voxels and half the width of the map in voxels.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CascadeUniform {
    matrix: [[f32; 4]; 4],
    limits: [f32; 4],
}

/// The meshes of a brick on the GPU: whole-voxel quads, and detailed ones if it has any. The quads are in the order of the faces they are on (a shadow map is drawn from
/// the faces that look away from the sun, which are a few of the six).
struct GpuBrick {
    quads: Option<wgpu::Buffer>,
    quad_count: u32,
    /// Where the quads of each face begin: those of face `f` are `quad_faces[f]..quad_faces[f + 1]`.
    quad_faces: [u32; 7],
    detailed: Option<wgpu::Buffer>,
    detailed_count: u32,
    detailed_faces: [u32; 7],
    /// The blocks on it (palette places), which say with the palette whether it cuts holes (see [`any_cuts_holes`]).
    blocks: Box<[u32]>,
    /// Whether a block on it cuts holes: it is then drawn with the shaders that leave out the pixels of holes.
    cuts_holes: bool,
}

/// The blocks on a mesh, each once (the avatar colours, which are not blocks, left out).
fn blocks_on(mesh: &PackedBrickMesh) -> Box<[u32]> {
    let mut found: Vec<u32> = Vec::new();
    let materials = mesh
        .quads
        .iter()
        .map(|quad| quad.material & voxel_meshing::MAXIMUM_MATERIAL)
        .chain(
            mesh.detailed
                .iter()
                .map(|quad| quad.words[3] & voxel_meshing::MAXIMUM_MATERIAL),
        );
    for material in materials {
        if material < AVATAR_MATERIAL_BASE
            && found.last() != Some(&material)
            && !found.contains(&material)
        {
            found.push(material);
        }
    }
    found.into_boxed_slice()
}

/// Whether one of `blocks` cuts holes, by the words of the palette (bit 17 of a picture's word: see `FacePicture::word`; the shader reads the same).
fn any_cuts_holes(words: &[u32], blocks: &[u32]) -> bool {
    blocks.iter().any(|&block| {
        words
            .get(block as usize)
            .is_some_and(|word| word & (1 << 17) != 0)
    })
}

impl GpuBrick {
    fn quad_total(&self) -> usize {
        (self.quad_count + self.detailed_count) as usize
    }

    /// The ranges of quads on the faces that look away from the sun when the brick is turned by `rotation` (the sun's direction is a unit vector, in the world): what a
    /// shadow map is drawn from. Neighbouring faces' ranges are joined.
    fn back_faces(faces: &[u32; 7], rotation: &[[f32; 3]; 3], toward_sun: Vec3) -> FaceRanges {
        Self::faces_where(faces, rotation, toward_sun, |facing| facing < 0.0)
    }

    /// The ranges of quads on the faces that look toward `toward_light` (a unit vector, in the world, up for the sky's maps): the highest thing over a column is one of them, and
    /// it is what a sky map is drawn from.
    fn front_faces(faces: &[u32; 7], rotation: &[[f32; 3]; 3], toward_light: Vec3) -> FaceRanges {
        Self::faces_where(faces, rotation, toward_light, |facing| facing > 0.0)
    }

    /// The ranges of quads on the faces that look back at an orthographic camera that looks along `forward` (or are edge on to it).
    fn faces_toward_the_eye(
        faces: &[u32; 7],
        rotation: &[[f32; 3]; 3],
        forward: Vec3,
    ) -> FaceRanges {
        Self::faces_where(faces, rotation, forward, |cosine| cosine < EDGE_ON)
    }

    /// The ranges of quads on the faces whose normal, turned by `rotation`, has a cosine with `direction` that `wanted` says yes to. Neighbouring faces' ranges are joined.
    fn faces_where(
        faces: &[u32; 7],
        rotation: &[[f32; 3]; 3],
        direction: Vec3,
        wanted: impl Fn(f32) -> bool,
    ) -> FaceRanges {
        let mut ranges = FaceRanges::default();
        for face in 0..6 {
            let (axis, sign) = (face / 2, if face % 2 == 1 { 1.0 } else { -1.0 });
            let normal = Vec3::new(rotation[0][axis], rotation[1][axis], rotation[2][axis]) * sign;
            let range = faces[face]..faces[face + 1];
            if !wanted(normal.dot(direction)) || range.is_empty() {
                continue;
            }
            ranges.push_joined(range);
        }
        ranges
    }

    /// Calls `each` with the ranges of quads on the faces that can look at the camera, which is at `camera` in the cells of the brick (see [`Placement::camera_in_cells`]): the
    /// brick's quads lie on planes from 0 to 32 along each axis, so a face on the +x side can look at the camera only if it is past x = 0, and a face on the -x side only if it
    /// is short of x = 32. The others would be thrown away by the rasteriser (the pipelines cull back faces) after their vertices were shaded, which is most of the cost of a
    /// frame. Neighbouring faces' ranges are joined, so there are at most three.
    fn each_range_facing_camera(
        faces: &[u32; 7],
        camera: Vec3,
        mut each: impl FnMut(std::ops::Range<u32>),
    ) {
        let slack = facing_slack(camera);
        let mut pending: Option<std::ops::Range<u32>> = None;
        for face in 0..6 {
            let looks = if face % 2 == 1 {
                camera[face / 2] > -slack
            } else {
                camera[face / 2] < BRICK_WIDTH_IN_CELLS + slack
            };
            let range = faces[face]..faces[face + 1];
            if !looks || range.is_empty() {
                continue;
            }
            match &mut pending {
                Some(last) if last.end == range.start => last.end = range.end,
                _ => {
                    if let Some(done) = pending.replace(range) {
                        each(done);
                    }
                }
            }
        }
        if let Some(last) = pending {
            each(last);
        }
    }

    /// The ranges of quads a map of this kind is drawn from, for the light in this direction.
    fn map_faces(
        kind: MapKind,
        faces: &[u32; 7],
        rotation: &[[f32; 3]; 3],
        toward_light: Vec3,
    ) -> FaceRanges {
        match kind {
            MapKind::Sun => Self::back_faces(faces, rotation, toward_light),
            MapKind::Sky => Self::front_faces(faces, rotation, toward_light),
        }
    }

    /// How many quads a map of this kind from this light draws of the brick placed with this turn.
    fn map_quads(&self, kind: MapKind, rotation: &[[f32; 3]; 3], toward_light: Vec3) -> usize {
        [&self.quad_faces, &self.detailed_faces]
            .into_iter()
            .flat_map(|faces| Self::map_faces(kind, faces, rotation, toward_light))
            .map(|range| range.len())
            .sum()
    }
}

/// At most three ranges of quads, in order (the faces of a brick are six, and neighbours that are drawn are joined, so there are
/// never more), kept without an allocation: there are thousands of these a frame.
#[derive(Clone, Debug, Default)]
struct FaceRanges {
    ranges: [std::ops::Range<u32>; 3],
    count: usize,
}

impl FaceRanges {
    /// A range after the ones that are there, joined to the last if it begins where that ends.
    fn push_joined(&mut self, range: std::ops::Range<u32>) {
        match self.ranges[..self.count].last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => {
                self.ranges[self.count] = range;
                self.count += 1;
            }
        }
    }
}

impl std::ops::Deref for FaceRanges {
    type Target = [std::ops::Range<u32>];

    fn deref(&self) -> &Self::Target {
        &self.ranges[..self.count]
    }
}

impl IntoIterator for FaceRanges {
    type Item = std::ops::Range<u32>;
    type IntoIter = std::iter::Take<std::array::IntoIter<std::ops::Range<u32>, 3>>;

    fn into_iter(self) -> Self::IntoIter {
        self.ranges.into_iter().take(self.count)
    }
}

#[cfg(test)]
impl PartialEq<Vec<std::ops::Range<u32>>> for FaceRanges {
    fn eq(&self, other: &Vec<std::ops::Range<u32>>) -> bool {
        **self == other[..]
    }
}

/// What a face must be able to look at to be drawn.
#[derive(Clone, Copy)]
enum SeenFrom {
    /// Every face is drawn.
    Anywhere,
    /// A perspective camera at this place, in the cells of what is drawn.
    Point(Vec3),
    /// An orthographic camera looking this way (in the world's axes), at what is turned by `rotation`: it sees the same faces wherever it is.
    Direction {
        forward: Vec3,
        rotation: [[f32; 3]; 3],
    },
}

/// How far from edge on a face may be turned from an orthographic camera and still be drawn, as a cosine: what rounding can make of a face that is exactly edge on.
const EDGE_ON: f32 = 1.0e-4;

/// Draws the quads of the buffer that is set, in the order of the faces they are on (`faces`): those on faces that can be seen from `from`. Returns how many quads were
/// left out.
fn draw_quads_facing(pass: &mut wgpu::RenderPass<'_>, faces: &[u32; 7], from: SeenFrom) -> usize {
    let total = faces[6];
    let mut drawn = 0;
    let mut draw = |range: std::ops::Range<u32>| {
        drawn += range.len() as u32;
        pass.draw_indexed(0..6, 0, range);
    };
    match from {
        SeenFrom::Anywhere => draw(0..total),
        SeenFrom::Point(camera) => GpuBrick::each_range_facing_camera(faces, camera, draw),
        SeenFrom::Direction { forward, rotation } => {
            GpuBrick::faces_toward_the_eye(faces, &rotation, forward)
                .into_iter()
                .for_each(&mut draw);
        }
    }
    (total - drawn) as usize
}

/// What the faces of a thing placed so are seen from: a point, or (`along`, for an orthographic camera) a direction.
fn seen_from(skip: bool, along: Option<Vec3>, placement: &Placement) -> SeenFrom {
    match along {
        _ if !skip => SeenFrom::Anywhere,
        Some(forward) => SeenFrom::Direction {
            forward,
            rotation: placement.rotation,
        },
        None => SeenFrom::Point(placement.camera_in_cells()),
    }
}

/// Where the things on each face begin, for things in the order of their faces (0 to 5): the number of things before the first of each face, and the total after the last.
fn face_starts(faces: impl Iterator<Item = u32>) -> [u32; 7] {
    let mut starts = [0u32; 7];
    for face in faces {
        starts[face as usize + 1] += 1;
    }
    for face in 0..6 {
        starts[face + 1] += starts[face];
    }
    starts
}

/// The whole quads of a mesh in the order they are drawn: grouped by the face they are on (bits 25 to 27 of the geometry), which the draws of the faces that can be seen
/// take (see [`face_starts`]), and within a face the nearest first for whoever sees it. A face that looks the positive way along its axis is seen only from past its
/// plane, so the plane farthest along the axis is the nearest; one that looks the other way is seen from before it, so the first is. That holds from every place, so the
/// order needs no camera. The early depth test then leaves out much of what the quads drawn first hide: a quarter of the samples a frame of Cave shaded at 1080p, and
/// 12 percent of its time on an integrated GPU. The order of the mesh is kept within a plane.
fn quads_in_drawn_order(quads: &[PackedQuad]) -> Vec<PackedQuad> {
    // (Counted and then placed: eight faces, which is what three bits hold, by thirty-two planes.)
    const PLANES: usize = 32;
    let place = |quad: &PackedQuad| {
        let face = (quad.geometry >> 25) & 7;
        let along = (quad.geometry >> (5 * (face / 2).min(2))) & 31;
        let nearness = if face & 1 == 1 { 31 - along } else { along };
        face as usize * PLANES + nearness as usize
    };
    let mut starts = [0usize; 8 * PLANES];
    for quad in quads {
        starts[place(quad)] += 1;
    }
    let mut next = 0;
    for start in &mut starts {
        next += std::mem::replace(start, next);
    }
    let mut drawn = quads.to_vec();
    for quad in quads {
        let start = &mut starts[place(quad)];
        drawn[*start] = *quad;
        *start += 1;
    }
    drawn
}

/// The same for detailed quads, whose planes are in eighths of a voxel, 0 to 256 along a brick (the face is in bits 16 to 18 of the third word).
fn detailed_in_drawn_order(quads: &[PackedDetailedQuad]) -> Vec<PackedDetailedQuad> {
    let mut drawn = quads.to_vec();
    drawn.sort_by_key(|quad| {
        let [first, second, third, _] = quad.words;
        let face = (third >> 16) & 7;
        let along = [first & 0xFFFF, first >> 16, second & 0xFFFF][(face / 2).min(2) as usize];
        (face, if face & 1 == 1 { 256 - along } else { along })
    });
    drawn
}

/// Where one brick, avatar or box is drawn: the position of its corner relative to the camera, and the turn of what it is part of.
#[derive(Clone, Copy)]
struct Placement {
    offset: Vec3,
    /// Voxels to a unit of the mesh: 1 for a brick, `2^n` for a coarse node of detail level `n`.
    scale: f32,
    /// `rotation[row][column]`; the identity for what is not part of a ship.
    rotation: [[f32; 3]; 3],
    /// The number (1 and up) of the window of voxels that block the sun that the faces are traced in, or 0 for none.
    volume: u32,
}

impl Placement {
    /// Where the camera is in the cells of what is placed, in its own (turned) axes: the brick spans 0 to 32 along each. The corner is at `offset` from the camera, so the camera
    /// is at `-offset` from the corner; the turn is undone by its transpose, and a cell is `scale` voxels.
    fn camera_in_cells(&self) -> Vec3 {
        let from_corner = -self.offset;
        let turn = &self.rotation;
        Vec3::new(
            turn[0][0] * from_corner.x + turn[1][0] * from_corner.y + turn[2][0] * from_corner.z,
            turn[0][1] * from_corner.x + turn[1][1] * from_corner.y + turn[2][1] * from_corner.z,
            turn[0][2] * from_corner.x + turn[1][2] * from_corner.y + turn[2][2] * from_corner.z,
        ) / self.scale
    }
}

/// How far past the edge of a brick the camera may be, in cells, and still have the faces on that side kept: the rounding of `f32` in the place of the camera in the cells
/// (a few times `2^-23` of the largest part of it, about `4e-7`) must never be what drops a face that shows. `1e-5` of the width of a brick and of the camera's distance is
/// more than twenty times that, and for a camera near the brick (the case where the choice matters) it is a few thousandths of a cell.
fn facing_slack(camera: Vec3) -> f32 {
    1e-5 * (BRICK_WIDTH_IN_CELLS + camera.abs().max_element())
}

const NO_TURN: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The width in voxels of a cell of a node of detail `level`, 2^level, as the exact `f32` it is (levels up to 116 are far inside the range of an `f32`, which
/// reaches 2^127; a shift of an integer would not fit from level 64).
fn cell_scale(level: u8) -> f32 {
    assert!(level <= 127, "2^{level} is not an f32");
    f32::from_bits((127 + u32::from(level)) << 23)
}

/// The sphere that holds a node whose lowest corner is at `corner` (relative to the camera) and whose mesh is in units of `scale` voxels: its middle
/// and its radius, which are those of a brick times the scale.
fn node_sphere(corner: Vec3, scale: f32) -> (Vec3, f32) {
    (
        corner + Vec3::splat(BRICK_CENTER_OFFSET * scale),
        BRICK_BOUNDING_RADIUS * scale,
    )
}

/// Why a mesh a frame walks can be looked up: it was found in the draw list, and nothing changes the lists while a frame is planned.
const DRAWN: &str = "a mesh the frame walks is in the draw list";

/// A mesh the renderer holds, by what it is the mesh of: a brick of the terrain, a brick of a grid (a ship or a planet), a coarse node of the terrain or of a grid (detail level
/// 1 or more: cells of `2^n` voxels). It is **drawn** or **hidden** ([`VoxelRenderer::hide_mesh`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeldMesh {
    Brick(BrickCoordinate),
    GridBrick(GridId, BrickCoordinate),
    Node(BrickCube),
    GridNode(GridId, BrickCube),
}

/// The turn and place of a ship for one frame, as the camera sees it.
struct ShipFrame {
    rotation: [[f64; 3]; 3],
    /// The vector from the camera to the ship's origin.
    origin: [f64; 3],
}

/// Where the windows of the volume of voxels that block the sun are for one picture, and which of them are traced.
struct VolumeFrame {
    uniform: WindowsUniform,
    /// By window: its number for the shader (from 1) if it is traced, else 0.
    numbers: [u32; MAXIMUM_WINDOWS],
}

/// What a placement draws: a brick or node the renderer holds, an avatar's mesh, or a box's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MeshKey {
    Held(HeldMesh),
    Avatar(usize),
    Box((u32, [u8; 3], EntityShape)),
}

/// What a map is a picture of: everything that casts a shadow seen from the sun (it keeps what is nearest the sun, the backs of things), or the terrain seen from straight above
/// (it keeps what is highest over each column, the faces that look up).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapKind {
    Sun,
    Sky,
}

impl MapKind {
    /// The layer of the maps' texture, and the place in the cache of kept maps, of the first cascade of this kind.
    fn first_layer(self) -> usize {
        match self {
            MapKind::Sun => 0,
            MapKind::Sky => MAXIMUM_CASCADES,
        }
    }

    /// The cascade of this kind of this half width, for a camera at this place across the light.
    fn cascade(self, half_width: f32, camera_across_the_light: [f64; 2]) -> Cascade {
        match self {
            MapKind::Sun => Cascade::new(half_width, camera_across_the_light),
            MapKind::Sky => Cascade::new_for_sky(half_width, camera_across_the_light),
        }
    }

    /// Whether the map of this cascade holds the things that move (the sky's never do: they cast shadows, they are not a roof).
    fn holds_things_that_move(self, cascade: &Cascade) -> bool {
        self == MapKind::Sun && cascade.texel <= DYNAMIC_CASTER_TEXEL_LIMIT
    }
}

/// One thing that may be drawn this frame: what it is, where it is placed, and the sphere that holds it (relative to the camera), for deciding whether the camera sees it and
/// whether a shadow map wants it.
struct Drawable {
    mesh: MeshKey,
    placement: Placement,
    middle: Vec3,
    radius: f32,
    /// Whether it moves (a ship, an avatar, a box) and not the terrain, or the ground of a planet: the maps that keep their picture for a while hold only the terrain.
    dynamic: bool,
}

/// Every thing that may be drawn this frame: the bricks and nodes first (`pieces` of them), then the avatars (up to `avatars_end`), then the boxes.
struct Gathered {
    drawables: Vec<Drawable>,
    pieces: usize,
    avatars_end: usize,
}

/// How a kept map stands: what has become of the camera, the sun and the world since it was drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Standing {
    /// Whether the map still holds everything within its reach of the camera.
    holds: bool,
    /// The sine of the angle the sun has turned since (infinite if it has turned over).
    turned: f32,
    /// Whether the terrain has changed since, and (for a cascade fine enough to hold them) the things that move.
    terrain_changed: bool,
    things_changed: bool,
    /// How many frames ago it was drawn.
    waited: u64,
}

impl Standing {
    /// Whether the map is wrong, not just out of date: it does not hold what it must, or the sun has turned too far (ten times what is allowed to be a little).
    fn is_wrong(&self) -> bool {
        !self.holds || self.turned > 10.0 * SUN_DRIFT
    }
}

/// Whether the map of cascade `index`, which something in the picture is looked up in, is to be drawn again, given how the map that is kept stands (if there is one), how many
/// quads of maps have been drawn again in this frame already, and (asked for only when it matters) how many quads it takes to draw this one: always if there is none or it
/// is wrong; if it is only out of date, when it has waited its time (see [`terrain_refresh_age`]), for as many frames as it has times the budget in quads to draw, and there is
/// room in the frame (the first map drawn again in a frame is always allowed).
fn draw_again(
    standing: Option<Standing>,
    index: usize,
    spent: usize,
    cost: impl FnOnce() -> usize,
) -> bool {
    let Some(standing) = standing else {
        return true;
    };
    if standing.is_wrong() {
        return true;
    }
    let changed = standing.terrain_changed || standing.things_changed;
    if !changed && standing.turned <= SUN_DRIFT {
        return false;
    }
    let wait = if changed {
        terrain_refresh_age(index)
    } else {
        1
    };
    if standing.waited < wait {
        return false;
    }
    let cost = cost();
    let affordable = spent == 0 || spent + cost <= REFRESH_BUDGET_QUADS;
    affordable && standing.waited >= cost.div_ceil(REFRESH_BUDGET_QUADS) as u64
}

/// A cascade's map as it was drawn last, kept while it still serves.
struct CascadeCache {
    cascade: Cascade,
    basis: LightBasis,
    /// Where the camera was.
    camera: WorldPosition,
    /// What the renderer held then: the terrain, and the things that move.
    terrain_version: u64,
    dynamic_version: u64,
    /// The frame it was drawn in.
    frame: u64,
}

/// A cascade of the shadow map for this frame, and what is drawn into it.
struct PlannedCascade {
    /// The cascade as its map was drawn (this frame, or before), and the sun's frame it was drawn in.
    cascade: Cascade,
    basis: LightBasis,
    /// The camera's place relative to where it was when the map was drawn (nothing if it is drawn this frame).
    moved: Vec3,
    /// Whether the pictures look places up in it this frame: there is a map to look in that is right for the camera.
    used: bool,
    /// Whether its map is drawn this frame; if not, what it holds is kept.
    drawn: bool,
    /// The things drawn into it, by index in the frame's drawables (none if it is not drawn).
    casters: Vec<usize>,
}

/// The shadow maps of this frame: the sun's, and the sky's if the sky's cover is counted.
struct ShadowPlan {
    cascades: Vec<PlannedCascade>,
    sky: Vec<PlannedCascade>,
}

/// What a frame's maps are planned against: the camera and the things drawn, how near and how far from the camera the things seen are, and the number of this frame.
struct SeenFromTheCamera<'a> {
    camera: &'a Camera,
    drawables: &'a [Drawable],
    nearest: f32,
    farthest: f32,
    /// The corners of the box an orthographic camera sees, relative to it; `None` for a perspective one.
    seen_box: Option<[Vec3; 8]>,
    frame: u64,
}

/// The places in the placements buffer of the things drawn this frame: each thing drawn has one, however many passes it is drawn in.
struct Slots {
    slot_of: Vec<Option<u32>>,
    placements: Vec<Placement>,
}

impl Slots {
    fn new(count: usize) -> Self {
        Self {
            slot_of: vec![None; count],
            placements: Vec::new(),
        }
    }

    /// The slot of a drawable, given one if it has none.
    fn slot(&mut self, drawables: &[Drawable], index: usize) -> u32 {
        *self.slot_of[index].get_or_insert_with(|| {
            self.placements.push(drawables[index].placement);
            self.placements.len() as u32 - 1
        })
    }

    fn get(&self, index: usize) -> u32 {
        self.slot_of[index].expect("a drawable that is drawn has a slot")
    }
}

struct PlacementBuffer {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    capacity: usize,
}

struct SizedTarget {
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// The corners, relative to the camera, of the box that holds what an orthographic camera sees: as wide and high as its picture, and along the way it looks from the nearest to
/// the farthest of the things seen (`spheres`: the middle relative to the camera and the radius of each), within its near and far planes. `None` for a perspective camera.
fn box_seen(
    camera: &Camera,
    aspect_ratio: f32,
    spheres: impl Iterator<Item = (Vec3, f32)>,
) -> Option<[Vec3; 8]> {
    let Projection::Orthographic { height, depth } = camera.projection else {
        return None;
    };
    let forward = camera.forward();
    let (mut nearest, mut farthest) = (f32::INFINITY, f32::NEG_INFINITY);
    for (middle, radius) in spheres {
        let ahead = middle.dot(forward);
        nearest = nearest.min(ahead - radius);
        farthest = farthest.max(ahead + radius);
    }
    let end = camera.near_plane + depth;
    let (nearest, farthest) = (
        nearest.clamp(camera.near_plane, end),
        farthest.clamp(camera.near_plane, end),
    );
    let right = camera.right() * (height * aspect_ratio * 0.5);
    let up = camera.up() * (height * 0.5);
    Some(std::array::from_fn(|index| {
        let side = |bit: usize| if index >> bit & 1 == 1 { 1.0 } else { -1.0 };
        let ahead = if index >> 2 & 1 == 1 {
            farthest
        } else {
            nearest
        };
        right * side(0) + up * side(1) + forward * ahead
    }))
}

/// The matrix the sky is drawn with: from a point of the near plane in clip space to the direction the pixel looks along. For a perspective camera that is the inverse of its
/// matrix; an orthographic camera looks along one direction at every pixel, so the matrix sends every point to that direction.
fn sky_rays_of(camera: &Camera, view_projection: glam::Mat4) -> glam::Mat4 {
    if camera.is_orthographic() {
        glam::Mat4::from_cols(
            glam::Vec4::ZERO,
            glam::Vec4::ZERO,
            glam::Vec4::ZERO,
            camera.forward().extend(1.0),
        )
    } else {
        view_projection.inverse()
    }
}

/// Draws bricks of meshed voxels. Positions are camera-relative: each brick's offset from the
/// camera is computed in exact integer arithmetic, so precision does not degrade far from the
/// origin.
pub struct VoxelRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    color_format: wgpu::TextureFormat,
    /// The pipelines of the shader with no picture.
    plain_pipelines: VoxelPipelines,
    /// The same two pipelines made with the shader that draws pictures, once some block has any (until then no pipeline reads a texture, and a renderer draws as it did
    /// before blocks had pictures). The pipeline layout is kept to make them with.
    picture_pipelines: Option<VoxelPipelines>,
    pictures_in_use: bool,
    pipeline_layout: wgpu::PipelineLayout,
    /// The layout of the pipelines made with the shader that draws pictures (without the walk of the sun's ray): the same, and the companion pictures (specular, normal) as the
    /// fourth group.
    picture_pipeline_layout: wgpu::PipelineLayout,
    companion_layout: wgpu::BindGroupLayout,
    companion_group: wgpu::BindGroup,
    /// Draws the sky (the stars and the sun) over the whole picture, before the terrain, and its layout (to make it again when a setting changes).
    sky_pipeline: wgpu::RenderPipeline,
    sky_pipeline_layout: wgpu::PipelineLayout,
    frame_layout: wgpu::BindGroupLayout,
    /// The frame's uniform for the picture, and after it one copy for each cascade of the maps (the sun's, then the sky's), each at a multiple of `frame_stride`.
    frame_buffer: wgpu::Buffer,
    frame_stride: u64,
    /// Linear RGB of every game material, which the shader reads by material value.
    palette_buffer: wgpu::Buffer,
    /// What the palette was made from (`set_palette_with_pictures`), kept so that it is made again when a written picture gains or loses its relief ([`VoxelRenderer::set_picture`]):
    /// the colours, the picture word of each, and whether each picture has a relief, by size and layer.
    palette_colors: Vec<[f32; 3]>,
    palette_words: Vec<u32>,
    picture_relief: Vec<Vec<bool>>,
    /// The pictures of blocks on the GPU, and how far from the camera they are drawn.
    block_textures: BlockTextures,
    picture_distance: f32,
    /// Whether the shadow of a face is looked up at the middle of the picture's pixel each pixel of the screen is in ([`VoxelRenderer::set_pixelated_shadows`]).
    pixelated_shadows: bool,
    /// How much one level of the shade of the corners of a face darkens its ambient light ([`VoxelRenderer::set_corner_shade`]).
    corner_shade: f32,
    frame_bind_group: wgpu::BindGroup,
    /// The shadow maps: drawn into when there are shadows, looked up in by the pictures.
    shadow_target: ShadowTarget,
    shadow_sampler: wgpu::Sampler,
    shadow_pipelines: ShadowPipelines,
    sky_pipelines: ShadowPipelines,
    shadow_frame_group: wgpu::BindGroup,
    /// What the shadow passes bind when blocks that cut holes are in use: the frame's copies, the palette and the pictures; with the pipelines that read them. (Made when the
    /// first picture of such a block is set, so that a renderer without them draws its maps exactly as it did.)
    shadow_picture_layout: wgpu::BindGroupLayout,
    shadow_picture_group: wgpu::BindGroup,
    picture_shader: Option<wgpu::ShaderModule>,
    cutouts_in_use: bool,
    /// The shadow pipelines of a world with blocks that cut holes: the sun's and the sky's, each for the meshes with holes and for those with none.
    cutout_shadow_pipelines: Option<(CutoutShadows, CutoutShadows)>,
    placement_layout: wgpu::BindGroupLayout,
    placements: PlacementBuffer,
    placement_stride: u64,
    /// The bytes of the placements of the last frame, kept so that a frame does not allocate megabytes.
    placement_bytes: Vec<u8>,
    /// Which voxels block the sun, for the walk of the sun's ray (`docs/specs/contact-trace-spec.md`), and what the graphics card holds of it: made when the first voxel that blocks
    /// the sun is told of, so that a renderer that is never told of any draws with the shader that has no walk.
    volume: Volume,
    contact: Option<ContactGpu>,
    contact_debug: ContactDebug,
    /// Whether the picture draws only the faces of a brick that can look at the camera (see [`GpuBrick::each_range_facing_camera`]); on unless a test turns it off.
    skip_faces_looking_away: bool,
    /// Whether the sun's ray is tested against the boxes of the nearest entities (the default).
    entities_in_the_sun_walk: bool,
    /// What the voxel shaders are made with besides the engine's text: the lighting of the shader pack ([`DEFAULT_LIGHTING`] or a pack's), how the relief of pictures is drawn
    /// ([`DEFAULT_RELIEF`] or the pack's) and the values of the settings ([`VoxelRenderer::set_shader_pack_with_settings`]).
    shading: Shading,
    /// The choices of settings the shading was made from (what [`VoxelRenderer::set_shader_pack_with_settings`] was last given that it took).
    shading_choices: SettingChoices,
    /// What the pack the shading was made for declared of settings: the defaults it set for the engine's, and its own.
    shading_declared: (SettingChoices, Vec<SettingDeclaration>),
    /// The cells of the shapes of the block table that stop the sun in part (`BlockTable::shape_cells`), and whether the graphics card has them yet.
    sun_shapes: Vec<[u64; 8]>,
    sun_shapes_written: bool,
    /// The meshes held, each store with the ones that are drawn (the only ones a frame walks) and the ones that are hidden ([`MeshStore`]): the bricks of the terrain, the
    /// bricks of ships in the ships' own coordinates (a ship without a pose is not drawn), and the coarse nodes (detail level 1 or more) of the terrain and of ships.
    bricks: MeshStore<BrickCoordinate, GpuBrick>,
    ship_bricks: MeshStore<(GridId, BrickCoordinate), GpuBrick>,
    coarse_nodes: MeshStore<BrickCube, GpuBrick>,
    ship_coarse_nodes: MeshStore<(GridId, BrickCube), GpuBrick>,
    ship_poses: BTreeMap<GridId, GridPose>,
    /// The grids that are ground (the terrain of a planet), which a shadow map holds like the terrain of a level and not like a ship ([`VoxelRenderer::set_grid_is_ground`]).
    ground_grids: BTreeSet<GridId>,
    avatar_meshes: Vec<GpuBrick>,
    avatars: Vec<Avatar>,
    entity_boxes: Vec<EntityBox>,
    /// The meshes of the boxes there have been, by material and size, made when first asked for.
    box_meshes: HashMap<(u32, [u8; 3], EntityShape), GpuBrick>,
    atmosphere: Atmosphere,
    sun_occluders: Vec<SunOccluder>,
    /// How many times the terrain held changed (a brick or node came, went or was replaced), and the things that move (ships, avatars, boxes): what a kept map is held
    /// against, to know that it is out of date.
    terrain_version: u64,
    dynamic_version: u64,
    /// How many pictures have been drawn with shadows, and the maps as they were last drawn, one for each cascade (the sun's, then the sky's).
    shadow_frame: u64,
    shadow_cache: Vec<Option<CascadeCache>>,
    depth: Option<SizedTarget>,
    offscreen: Option<SizedTarget>,
    crosshair: Crosshair,
    /// The corners of the two triangles that each quad is drawn as (see `corner_of` in `voxel.wgsl`).
    quad_indices: wgpu::Buffer,
    crosshair_enabled: bool,
    overlay: Overlay,
}

impl std::fmt::Debug for VoxelRenderer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VoxelRenderer")
            .field("color_format", &self.color_format)
            .field("brick_count", &self.bricks.drawn_len())
            .field("quad_count", &self.total_quad_count())
            .finish()
    }
}

// sRGB to linear needs a power function; this is client-side cosmetics, not simulation.
#[allow(clippy::disallowed_methods)]
pub(crate) fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_to_linear_color(color: [f32; 3]) -> [f32; 3] {
    color.map(srgb_to_linear)
}

/// The colour raised to the power of one over `lift` (the setting `scene_lift`: the shader's `lifted` takes the same constant, `SCENE_LIFT`), so that the darks are brighter and
/// black and full brightness stay where they are. The shader lifts what it draws; the colour the picture is cleared to (the sky where the shader does not draw it) is lifted here.
// A power function; this is client-side cosmetics, not simulation.
#[allow(clippy::disallowed_methods)]
fn lifted_color(color: [f32; 3], lift: f32) -> [f32; 3] {
    color.map(|part| {
        if part <= 0.0 {
            0.0
        } else {
            part.powf(1.0 / lift)
        }
    })
}

impl VoxelRenderer {
    /// `color_format` must be an sRGB format (the shader outputs linear colour).
    pub fn new(context: &GraphicsContext, color_format: wgpu::TextureFormat) -> Self {
        assert!(
            color_format.is_srgb(),
            "the renderer needs an sRGB colour format"
        );
        let device = context.device.clone();
        let queue = context.queue.clone();

        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(size_of::<FrameUniform>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(16),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                // The pictures of blocks, an array for each size, and the sampler that reads them.
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: picture_array_type(),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: picture_array_type(),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: picture_array_type(),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: picture_array_type(),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let companion_layout = companion_layout(&device);
        let placement_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("placement layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(PLACEMENT_SIZE),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel pipeline layout"),
            bind_group_layouts: &[Some(&frame_layout), Some(&placement_layout)],
            immediate_size: 0,
        });
        // (The third group is the sun's ray's, which the pipelines with the walk have and these do not: a hole keeps the specular pictures at the number the shader says.)
        let picture_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("voxel pipeline layout with pictures"),
                bind_group_layouts: &[
                    Some(&frame_layout),
                    Some(&placement_layout),
                    None,
                    Some(&companion_layout),
                ],
                immediate_size: 0,
            });

        let shader = voxel_shader(&device, false, SunWalk::None, &Shading::engine_default());
        let plain_pipelines = VoxelPipelines::new(
            &device,
            &pipeline_layout,
            &shader,
            color_format,
            false,
            SunWalk::None,
            &Shading::engine_default(),
        );

        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky pipeline layout"),
            bind_group_layouts: &[Some(&frame_layout)],
            immediate_size: 0,
        });
        let sky_pipeline = sky_pipeline(&device, &sky_layout, &shader, color_format);

        let alignment = u64::from(device.limits().min_uniform_buffer_offset_alignment);
        let frame_stride = (size_of::<FrameUniform>() as u64).next_multiple_of(alignment);
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uniform"),
            size: frame_stride * (1 + MAP_LAYERS as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let palette_buffer = Self::palette_buffer(&device, &[], &[]);
        let shadow_target = ShadowTarget::new(&device, false);
        let shadow_sampler = comparison_sampler(&device);
        let block_textures = BlockTextures::new(&device, &queue, &[]);
        let companion_group = Self::companion_group(&device, &companion_layout, &block_textures);
        let frame_bind_group = Self::frame_bind_group(
            &device,
            &frame_layout,
            &frame_buffer,
            &palette_buffer,
            &shadow_target,
            &shadow_sampler,
            &block_textures,
        );
        let shadow_frame_layout = shadow_frame_layout(&device, size_of::<FrameUniform>() as u64);
        let shadow_frame_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow frame bind group"),
            layout: &shadow_frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &frame_buffer,
                    offset: 0,
                    size: NonZeroU64::new(size_of::<FrameUniform>() as u64),
                }),
            }],
        });

        let shadow_picture_layout =
            shadow_picture_layout(&device, size_of::<FrameUniform>() as u64);
        let shadow_picture_group = Self::shadow_picture_group(
            &device,
            &shadow_picture_layout,
            &frame_buffer,
            &palette_buffer,
            &block_textures,
        );

        let placement_stride = PLACEMENT_SIZE.next_multiple_of(alignment);
        let placements =
            Self::create_placement_buffer(&device, &placement_layout, placement_stride, 64);

        let shadow_pipelines = ShadowPipelines::new(
            &device,
            &shader,
            &shadow_frame_layout,
            &placement_layout,
            wgpu::Face::Front,
            Casters::Plain,
        );
        let sky_pipelines = ShadowPipelines::new(
            &device,
            &shader,
            &shadow_frame_layout,
            &placement_layout,
            wgpu::Face::Back,
            Casters::Plain,
        );
        let crosshair = Crosshair::new(&device, color_format);
        // The corners of the two triangles of a quad: with an index buffer the vertex stage runs once for each of the four, not for each of the six.
        let quad_indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("quad corners"),
            contents: bytemuck::cast_slice(&[0u16, 1, 2, 0, 2, 3]),
            usage: wgpu::BufferUsages::INDEX,
        });
        let device_for_overlay = device.clone();
        // The pool of the volume is one buffer, as big as a binding may be.
        let limits = device.limits();
        let pool_bytes = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let maximum_slots = (pool_bytes / SLOT_BYTES as u64) as usize;
        let mut renderer = Self {
            device,
            queue,
            color_format,
            plain_pipelines,
            picture_pipelines: None,
            pictures_in_use: false,
            pipeline_layout,
            picture_pipeline_layout,
            companion_layout,
            companion_group,
            sky_pipeline,
            sky_pipeline_layout: sky_layout,
            frame_layout,
            frame_buffer,
            frame_stride,
            palette_buffer,
            palette_colors: Vec::new(),
            palette_words: Vec::new(),
            picture_relief: Vec::new(),
            block_textures,
            picture_distance: DEFAULT_PICTURE_DISTANCE,
            pixelated_shadows: false,
            corner_shade: DEFAULT_CORNER_SHADE,
            frame_bind_group,
            shadow_target,
            shadow_sampler,
            shadow_pipelines,
            sky_pipelines,
            shadow_frame_group,
            shadow_picture_layout,
            shadow_picture_group,
            picture_shader: None,
            cutouts_in_use: false,
            cutout_shadow_pipelines: None,
            placement_layout,
            placements,
            placement_stride,
            placement_bytes: Vec::new(),
            volume: Volume::new(maximum_slots),
            contact: None,
            contact_debug: ContactDebug::Off,
            skip_faces_looking_away: true,
            entities_in_the_sun_walk: true,
            shading: Shading::engine_default(),
            shading_choices: SettingChoices::new(),
            shading_declared: (SettingChoices::new(), Vec::new()),
            sun_shapes: Vec::new(),
            sun_shapes_written: false,
            bricks: MeshStore::default(),
            ship_bricks: MeshStore::default(),
            coarse_nodes: MeshStore::default(),
            ship_coarse_nodes: MeshStore::default(),
            ship_poses: BTreeMap::new(),
            ground_grids: BTreeSet::new(),
            avatar_meshes: Vec::new(),
            avatars: Vec::new(),
            entity_boxes: Vec::new(),
            box_meshes: HashMap::new(),
            atmosphere: Atmosphere::default(),
            sun_occluders: Vec::new(),
            terrain_version: 0,
            dynamic_version: 0,
            shadow_frame: 0,
            shadow_cache: (0..MAP_LAYERS).map(|_| None).collect(),
            depth: None,
            offscreen: None,
            crosshair,
            quad_indices,
            crosshair_enabled: false,
            overlay: Overlay::new(&device_for_overlay, color_format),
        };
        renderer.avatar_meshes = (0..AVATAR_COLOR_COUNT)
            .map(|color| renderer.gpu_brick(&avatar_mesh(color)))
            .collect();
        renderer
    }

    /// The GPU's copy of a palette: linear RGB for each colour (sRGB in), and one magenta entry if there are none, since a buffer is
    /// not empty.
    fn palette_buffer(device: &wgpu::Device, colors: &[[f32; 3]], words: &[u32]) -> wgpu::Buffer {
        let linear = linear_palette(colors, words);
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("palette"),
            contents: bytemuck::cast_slice(&linear),
            usage: wgpu::BufferUsages::STORAGE,
        })
    }

    fn frame_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        frame_buffer: &wgpu::Buffer,
        palette_buffer: &wgpu::Buffer,
        shadow_target: &ShadowTarget,
        shadow_sampler: &wgpu::Sampler,
        block_textures: &BlockTextures,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame bind group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: frame_buffer,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<FrameUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: palette_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shadow_target.array_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::Sampler(&block_textures.sampler),
                },
            ],
        })
    }

    /// The group of the companion pictures: the specular arrays, one for each size of picture, and then the normal arrays.
    fn companion_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        block_textures: &BlockTextures,
    ) -> wgpu::BindGroup {
        let entries: Vec<wgpu::BindGroupEntry<'_>> = block_textures
            .specular_views
            .iter()
            .chain(&block_textures.normal_views)
            .enumerate()
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("companion bind group"),
            layout,
            entries: &entries,
        })
    }

    fn gpu_brick(&self, mesh: &PackedBrickMesh) -> GpuBrick {
        let buffer = |label: &str, words: Vec<u32>| {
            (!words.is_empty()).then(|| {
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytemuck::cast_slice(&words),
                        usage: wgpu::BufferUsages::VERTEX,
                    })
            })
        };
        let quads = quads_in_drawn_order(&mesh.quads);
        let detailed = detailed_in_drawn_order(&mesh.detailed);
        let quad_face = |quad: &PackedQuad| (quad.geometry >> 25) & 7;
        let detailed_face = |quad: &PackedDetailedQuad| (quad.words[2] >> 16) & 7;
        let blocks = blocks_on(mesh);
        GpuBrick {
            cuts_holes: any_cuts_holes(&self.palette_words, &blocks),
            blocks,
            quad_faces: face_starts(quads.iter().map(quad_face)),
            quads: buffer(
                "quads",
                quads
                    .iter()
                    .flat_map(|quad| [quad.geometry, quad.material])
                    .collect(),
            ),
            quad_count: quads.len() as u32,
            detailed_faces: face_starts(detailed.iter().map(detailed_face)),
            detailed: buffer(
                "detailed quads",
                detailed.iter().flat_map(|quad| quad.words).collect(),
            ),
            detailed_count: detailed.len() as u32,
        }
    }

    fn create_placement_buffer(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        stride: u64,
        capacity: usize,
    ) -> PlacementBuffer {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("brick placements"),
            size: stride * capacity as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("placement bind group"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: NonZeroU64::new(PLACEMENT_SIZE),
                }),
            }],
        });
        PlacementBuffer {
            buffer,
            bind_group,
            capacity,
        }
    }

    /// Sets the rectangles drawn over every picture from now on, after the crosshair, in order, later over earlier (see
    /// [`OverlayRect`]); none draws nothing. The user interface is drawn with these.
    pub fn set_overlay(&mut self, rects: &[OverlayRect]) {
        self.overlay.set(&self.device, rects);
    }

    /// How many rectangles of the overlay are drawn (those with a size).
    pub fn overlay_rect_count(&self) -> usize {
        self.overlay.count()
    }

    /// Draws a crosshair at the centre of every picture, for aiming. Off by default.
    pub fn set_crosshair(&mut self, enabled: bool) {
        self.crosshair_enabled = enabled;
    }

    /// Sets the colour of material values `0..colors.len()` (sRGB). Larger values draw magenta, which is also how content from a
    /// missing plugin shows up. At most [`MAXIMUM_GAME_MATERIALS`] can be drawn.
    pub fn set_palette(&mut self, colors: &[[f32; 3]]) {
        self.set_palette_with_pictures(colors, &[], &[]);
    }

    /// As [`VoxelRenderer::set_palette`], and some of the entries have pictures on them: `words` is parallel to `colors` (a `FacePicture::word`, or 0 for a flat colour;
    /// or empty for none at all), and `sizes` are the pictures the words name, by size, smallest first: a word's size is its number in this list and its place is the
    /// place among the pictures of that size. A face of such an entry is drawn in its picture up to the distance of [`VoxelRenderer::set_picture_distance`], fading
    /// into the flat colour beyond it. At most [`crate::MOST_PICTURE_SIZES`] sizes and [`crate::MOST_PICTURES_OF_A_SIZE`] pictures of a size.
    pub fn set_palette_with_pictures(
        &mut self,
        colors: &[[f32; 3]],
        words: &[u32],
        sizes: &[PictureSize<'_>],
    ) {
        assert!(
            colors.len() <= MAXIMUM_GAME_MATERIALS,
            "at most {MAXIMUM_GAME_MATERIALS} materials can be drawn"
        );
        // (The shader's words say which pictures have a relief to look past: the one bit the renderer adds, `HAS_RELIEF`.)
        self.picture_relief = relief_of(sizes);
        self.palette_colors = colors.to_vec();
        self.palette_words = words.to_vec();
        self.mark_holes();
        self.palette_buffer = Self::palette_buffer(
            &self.device,
            colors,
            &words_with_relief_flags(words, &self.picture_relief),
        );
        self.block_textures = BlockTextures::new(&self.device, &self.queue, sizes);
        self.pictures_in_use = words.iter().any(|&word| word != 0);
        // (Bit 17 of a picture's word says the block cuts holes: see `FacePicture::word`.)
        self.cutouts_in_use = words.iter().any(|&word| word & (1 << 17) != 0);
        if self.pictures_in_use && self.picture_shader.is_none() {
            self.picture_shader = Some(voxel_shader(
                &self.device,
                true,
                SunWalk::None,
                &self.shading,
            ));
        }
        if let Some(shader) = &self.picture_shader {
            if self.pictures_in_use && self.picture_pipelines.is_none() {
                self.picture_pipelines = Some(VoxelPipelines::new(
                    &self.device,
                    &self.picture_pipeline_layout,
                    shader,
                    self.color_format,
                    true,
                    SunWalk::None,
                    &self.shading,
                ));
            }
            if self.cutouts_in_use && self.cutout_shadow_pipelines.is_none() {
                let make = |culled| {
                    let pipelines = |casters| {
                        ShadowPipelines::new(
                            &self.device,
                            shader,
                            &self.shadow_picture_layout,
                            &self.placement_layout,
                            culled,
                            casters,
                        )
                    };
                    CutoutShadows {
                        holes: pipelines(Casters::Holes),
                        solid: pipelines(Casters::SolidAmongHoles),
                    }
                };
                self.cutout_shadow_pipelines =
                    Some((make(wgpu::Face::Front), make(wgpu::Face::Back)));
            }
        }
        self.remake_frame_bind_group();
        // The maps that were drawn were drawn with other pictures, and are drawn again.
        self.terrain_version += 1;
    }

    /// Says again of every mesh held whether a block on it cuts holes, which the palette says.
    fn mark_holes(&mut self) {
        let words = &self.palette_words;
        let meshes = self
            .bricks
            .values_mut()
            .chain(self.ship_bricks.values_mut())
            .chain(self.coarse_nodes.values_mut())
            .chain(self.ship_coarse_nodes.values_mut())
            .chain(self.avatar_meshes.iter_mut())
            .chain(self.box_meshes.values_mut());
        for mesh in meshes {
            mesh.cuts_holes = any_cuts_holes(words, &mesh.blocks);
        }
    }

    /// Writes this picture (and its companions) over the one at `layer` among those of the size number `class`, which is the number in the words of the palette
    /// ([`VoxelRenderer::set_palette_with_pictures`]): from the next picture on, the faces that have it are drawn with it, as if it had been given at the start (the same bytes,
    /// the smaller levels under it too). The picture is as big as the place it goes to, and a companion that is `None` clears the one that was there. A picture that does not fit
    /// is an error and nothing is changed.
    pub fn set_picture(
        &mut self,
        class: usize,
        layer: usize,
        picture: &PictureWrite<'_>,
    ) -> Result<(), PictureWriteError> {
        self.block_textures
            .write_picture(&self.queue, class, layer, picture)?;
        // (The shader that walks a relief leaves a face alone unless the word says it has one, so a picture that gains or loses its relief changes its word in the palette.)
        let relief = has_relief(picture.normal);
        let known = self
            .picture_relief
            .get_mut(class)
            .and_then(|size| size.get_mut(layer))
            .expect("write_picture found the place");
        if *known != relief {
            *known = relief;
            self.palette_buffer = Self::palette_buffer(
                &self.device,
                &self.palette_colors,
                &words_with_relief_flags(&self.palette_words, &self.picture_relief),
            );
            self.remake_frame_bind_group();
        }
        // The maps that were drawn were drawn with the old picture (a cut-out one shades by its holes), and are drawn again.
        self.terrain_version += 1;
        Ok(())
    }

    /// How far from the camera, in voxels, a picture on a face begins to fade into the face's flat colour (it is gone a quarter of that distance farther). 0 draws no
    /// pictures at all. The default is [`DEFAULT_PICTURE_DISTANCE`]. Coarse levels of detail never have pictures.
    pub fn set_picture_distance(&mut self, voxels: f32) {
        let distance = if voxels.is_finite() {
            voxels.max(0.0)
        } else {
            0.0
        };
        if distance != self.picture_distance {
            // (The shadows of blocks that cut holes follow the distance: the maps that were drawn are drawn again.)
            self.terrain_version += 1;
        }
        self.picture_distance = distance;
    }

    /// Chooses whether each pixel of a block's picture is wholly in the light of the sun or wholly in a shadow (`true`), so that the edge of a shadow steps along the picture's
    /// pixels, or the shadow is looked up where each pixel of the screen is (`false`, the default). It changes only where the shadow is looked up, never the maps, and costs a
    /// few instructions a pixel. The edge is exact where a texel of the shadow map is no wider than a picture's (the finest cascade, up to about 28 voxels from the camera at the
    /// default size of the maps) and steps in the map's texels beyond; faces with no picture (beyond the picture distance, coarse nodes, avatars, boxes) are as they were.
    pub fn set_pixelated_shadows(&mut self, on: bool) {
        self.pixelated_shadows = on;
    }

    /// Chooses how much each level of the shade of the corners of a face (0 to 3, from the voxels beside it: ambient occlusion) cuts the ambient light that reaches it: the share
    /// of its brightness a face loses at level 1, so that a corner at level 3 keeps one minus three times this. 0 is no shade, and the most is a third (level 3 is black). The
    /// default is [`DEFAULT_CORNER_SHADE`]. The sun's light is not cut. (Untuned: the default was a guess.)
    ///
    /// Panics if it is not from 0 to a third.
    pub fn set_corner_shade(&mut self, per_level: f32) {
        assert!(
            (0.0..=1.0 / 3.0).contains(&per_level),
            "a level of shade cuts from nothing to a third, not {per_level}"
        );
        self.corner_shade = per_level;
    }

    fn remake_frame_bind_group(&mut self) {
        self.frame_bind_group = Self::frame_bind_group(
            &self.device,
            &self.frame_layout,
            &self.frame_buffer,
            &self.palette_buffer,
            &self.shadow_target,
            &self.shadow_sampler,
            &self.block_textures,
        );
        self.companion_group =
            Self::companion_group(&self.device, &self.companion_layout, &self.block_textures);
        self.shadow_picture_group = Self::shadow_picture_group(
            &self.device,
            &self.shadow_picture_layout,
            &self.frame_buffer,
            &self.palette_buffer,
            &self.block_textures,
        );
    }

    /// What a shadow pass that reads pictures binds: the frame's copies (an offset for each cascade), the palette, and the pictures with their sampler.
    fn shadow_picture_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        frame_buffer: &wgpu::Buffer,
        palette_buffer: &wgpu::Buffer,
        block_textures: &BlockTextures,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow picture bind group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: frame_buffer,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<FrameUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: palette_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&block_textures.views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::Sampler(&block_textures.sampler),
                },
            ],
        })
    }

    /// Sets which avatars are drawn from now on, replacing the previous ones.
    pub fn set_avatars(&mut self, avatars: &[Avatar]) {
        if self.avatars != avatars {
            self.dynamic_version += 1;
            self.avatars = avatars.to_vec();
        }
    }

    /// Sets which boxes are drawn from now on, replacing the previous ones.
    pub fn set_entity_boxes(&mut self, boxes: &[EntityBox]) {
        for entity_box in boxes {
            let key = entity_box.key();
            if !self.box_meshes.contains_key(&key) {
                let (material, size, shape) = key;
                let mesh = self.gpu_brick(&box_mesh(material, size, shape));
                self.box_meshes.insert(key, mesh);
            }
        }
        if self.entity_boxes != boxes {
            self.dynamic_version += 1;
            self.entity_boxes = boxes.to_vec();
        }
    }

    pub fn set_atmosphere(&mut self, atmosphere: Atmosphere) {
        self.atmosphere = atmosphere;
    }

    /// Sets what can stand between a place and the sun, replacing what was set: balls (the planets and moons, as the balls inside them that are ground all through) and
    /// the ground of a level that is flat. The sun lights a place by [`Atmosphere::sun_light`] and [`Atmosphere::sky_light`] in the share that gets past them
    /// ([`crate::sun_visibility`] is the rule, with a soft edge); with none set the sun reaches everywhere. Only the nearest [`MAXIMUM_SUN_BALLS`] balls are used.
    pub fn set_sun_occluders(&mut self, occluders: &[SunOccluder]) {
        self.sun_occluders = occluders.to_vec();
    }

    /// Puts a mesh in the store it belongs to, as drawn if it is new and `new_is_drawn`, as hidden if it is new and not, and where it is if it is there already. An empty
    /// mesh removes it. Counts a change of the draw list, and only that, for the shadow maps that are kept.
    fn put_mesh(&mut self, held: HeldMesh, mesh: &PackedBrickMesh, new_is_drawn: bool) {
        if let HeldMesh::Node(cube) | HeldMesh::GridNode(_, cube) = held {
            assert!(cube.level() > 0, "a cube of level 0 is a brick");
        }
        if mesh.is_empty() {
            self.remove_mesh(held);
            return;
        }
        let gpu = self.gpu_brick(mesh);
        let changed = match held {
            HeldMesh::Brick(coordinate) => self.bricks.put(coordinate, gpu, new_is_drawn),
            HeldMesh::GridBrick(grid, coordinate) => {
                self.ship_bricks.put((grid, coordinate), gpu, new_is_drawn)
            }
            HeldMesh::Node(cube) => self.coarse_nodes.put(cube, gpu, new_is_drawn),
            HeldMesh::GridNode(grid, cube) => {
                self.ship_coarse_nodes.put((grid, cube), gpu, new_is_drawn)
            }
        };
        self.draw_list_changed(held, changed);
    }

    /// Forgets a mesh wherever it is.
    fn remove_mesh(&mut self, held: HeldMesh) {
        let changed = match held {
            HeldMesh::Brick(coordinate) => self.bricks.remove(&coordinate),
            HeldMesh::GridBrick(grid, coordinate) => self.ship_bricks.remove(&(grid, coordinate)),
            HeldMesh::Node(cube) => self.coarse_nodes.remove(&cube),
            HeldMesh::GridNode(grid, cube) => self.ship_coarse_nodes.remove(&(grid, cube)),
        };
        self.draw_list_changed(held, changed);
    }

    /// Counts a change of what is drawn, of the terrain or of a grid (the maps that are kept are out of date), if `changed`.
    fn draw_list_changed(&mut self, held: HeldMesh, changed: bool) {
        if !changed {
            return;
        }
        match held {
            HeldMesh::Brick(_) | HeldMesh::Node(_) => self.terrain_version += 1,
            HeldMesh::GridBrick(grid, _) | HeldMesh::GridNode(grid, _) => self.grid_changed(grid),
        }
    }

    /// Takes a mesh out of what is drawn and keeps it on the graphics card: the frame does not walk it, cull it, or draw shadows from it, and [`VoxelRenderer::show_mesh`]
    /// puts it back as it was, with nothing made again. Whether it was drawn.
    pub fn hide_mesh(&mut self, held: HeldMesh) -> bool {
        let moved = match held {
            HeldMesh::Brick(coordinate) => self.bricks.hide(&coordinate),
            HeldMesh::GridBrick(grid, coordinate) => self.ship_bricks.hide(&(grid, coordinate)),
            HeldMesh::Node(cube) => self.coarse_nodes.hide(&cube),
            HeldMesh::GridNode(grid, cube) => self.ship_coarse_nodes.hide(&(grid, cube)),
        };
        self.draw_list_changed(held, moved);
        moved
    }

    /// Puts a hidden mesh back in what is drawn. Whether it was hidden.
    pub fn show_mesh(&mut self, held: HeldMesh) -> bool {
        let moved = match held {
            HeldMesh::Brick(coordinate) => self.bricks.show(&coordinate),
            HeldMesh::GridBrick(grid, coordinate) => self.ship_bricks.show(&(grid, coordinate)),
            HeldMesh::Node(cube) => self.coarse_nodes.show(&cube),
            HeldMesh::GridNode(grid, cube) => self.ship_coarse_nodes.show(&(grid, cube)),
        };
        self.draw_list_changed(held, moved);
        moved
    }

    /// Replaces the mesh of one that is held, **hidden if it is new**: the way to make a picture that is not drawn yet (for a view that is not the one on the screen), without
    /// a frame in which it is, and without the shadow maps that are kept being drawn again for it. A mesh that is drawn stays drawn (this replaces it as the calls that upload
    /// it do), and one that is hidden stays hidden. An empty mesh removes it. Panics for a node of level 0, which is a brick.
    pub fn upload_hidden_mesh(&mut self, held: HeldMesh, mesh: &PackedBrickMesh) {
        self.put_mesh(held, mesh, false);
    }

    /// Whether a mesh is held and not drawn.
    pub fn is_mesh_hidden(&self, held: HeldMesh) -> bool {
        match held {
            HeldMesh::Brick(coordinate) => self.bricks.is_hidden(&coordinate),
            HeldMesh::GridBrick(grid, coordinate) => {
                self.ship_bricks.is_hidden(&(grid, coordinate))
            }
            HeldMesh::Node(cube) => self.coarse_nodes.is_hidden(&cube),
            HeldMesh::GridNode(grid, cube) => self.ship_coarse_nodes.is_hidden(&(grid, cube)),
        }
    }

    /// How many meshes are held and not drawn, of the four kinds: what costs the graphics card its memory and a frame nothing.
    pub fn hidden_mesh_count(&self) -> usize {
        self.bricks.hidden_len()
            + self.ship_bricks.hidden_len()
            + self.coarse_nodes.hidden_len()
            + self.ship_coarse_nodes.hidden_len()
    }

    /// Replaces the mesh of one brick; it is drawn if it is new (a brick that is hidden stays hidden: [`VoxelRenderer::upload_hidden_mesh`]). An empty mesh removes the brick,
    /// drawn or hidden.
    pub fn upload_brick(&mut self, coordinate: BrickCoordinate, mesh: &PackedBrickMesh) {
        self.put_mesh(HeldMesh::Brick(coordinate), mesh, true);
    }

    /// Forgets a brick, drawn or hidden.
    pub fn remove_brick(&mut self, coordinate: BrickCoordinate) {
        self.remove_mesh(HeldMesh::Brick(coordinate));
    }

    /// How many bricks of the terrain are drawn.
    pub fn brick_count(&self) -> usize {
        self.bricks.drawn_len()
    }

    /// Whether a brick of the terrain is drawn.
    pub fn has_brick(&self, coordinate: BrickCoordinate) -> bool {
        self.bricks.drawn(&coordinate).is_some()
    }

    /// Whole-voxel quads and detailed quads of every brick and node drawn, of the terrain and of ships.
    pub fn total_quad_count(&self) -> usize {
        self.bricks
            .drawn_values()
            .chain(self.ship_bricks.drawn_values())
            .chain(self.coarse_nodes.drawn_values())
            .chain(self.ship_coarse_nodes.drawn_values())
            .map(GpuBrick::quad_total)
            .sum()
    }

    /// Replaces the mesh of one brick of a ship, in the ship's own coordinates. An empty mesh removes the brick. The ship is drawn
    /// once it has a pose ([`VoxelRenderer::set_grid_pose`]).
    pub fn upload_grid_brick(
        &mut self,
        grid: GridId,
        coordinate: BrickCoordinate,
        mesh: &PackedBrickMesh,
    ) {
        self.put_mesh(HeldMesh::GridBrick(grid, coordinate), mesh, true);
    }

    /// Forgets a brick of a ship, drawn or hidden.
    pub fn remove_grid_brick(&mut self, grid: GridId, coordinate: BrickCoordinate) {
        self.remove_mesh(HeldMesh::GridBrick(grid, coordinate));
    }

    /// Notes that something of a grid changed (a brick, a node, its pose, whether it is ground): the maps that hold the things that move are out of date, and those that hold
    /// the terrain too if the grid is ground.
    fn grid_changed(&mut self, grid: GridId) {
        self.dynamic_version += 1;
        if self.ground_grids.contains(&grid) {
            self.terrain_version += 1;
        }
    }

    /// Replaces the mesh of a coarse node of the terrain: a cube of bricks of detail level 1 or more (`mesh_coarse_node` makes the mesh, in cells of
    /// `2^level` voxels). An empty mesh removes the node. Panics for level 0, which is a brick (see [`VoxelRenderer::upload_brick`]).
    ///
    /// The renderer draws what it holds and does not choose: a node and the bricks inside it that are both held are both drawn, so whoever selects the
    /// nodes (`coarse_cells::select_nodes`) removes what a node replaces.
    pub fn upload_coarse_node(&mut self, cube: BrickCube, mesh: &PackedBrickMesh) {
        self.put_mesh(HeldMesh::Node(cube), mesh, true);
    }

    /// Forgets a coarse node of the terrain, drawn or hidden.
    pub fn remove_coarse_node(&mut self, cube: BrickCube) {
        self.remove_mesh(HeldMesh::Node(cube));
    }

    /// How many coarse nodes of the terrain are drawn.
    pub fn coarse_node_count(&self) -> usize {
        self.coarse_nodes.drawn_len()
    }

    /// Whether a coarse node of the terrain is drawn.
    pub fn has_coarse_node(&self, cube: BrickCube) -> bool {
        self.coarse_nodes.drawn(&cube).is_some()
    }

    /// The same for a coarse node of a ship, in the ship's own coordinates.
    pub fn upload_grid_coarse_node(
        &mut self,
        grid: GridId,
        cube: BrickCube,
        mesh: &PackedBrickMesh,
    ) {
        self.put_mesh(HeldMesh::GridNode(grid, cube), mesh, true);
    }

    /// Forgets a coarse node of a ship, drawn or hidden.
    pub fn remove_grid_coarse_node(&mut self, grid: GridId, cube: BrickCube) {
        self.remove_mesh(HeldMesh::GridNode(grid, cube));
    }

    /// How many coarse nodes of ships are drawn.
    pub fn grid_coarse_node_count(&self) -> usize {
        self.ship_coarse_nodes.drawn_len()
    }

    /// Says where a ship is and how it is turned: its bricks are drawn there from the next picture on.
    pub fn set_grid_pose(&mut self, grid: GridId, pose: GridPose) {
        if self.ship_poses.insert(grid, pose) != Some(pose) {
            self.grid_changed(grid);
        }
    }

    /// Says whether a grid is ground: the terrain of a planet, which does not move as a ship does (a planet on a rail moves a little in a tick, and a map that is kept is drawn
    /// again for it as it is for terrain that changed). The shadow maps of a texel wider than a voxel, which keep their picture for a while, hold the ground and not the ships;
    /// before this the ground of a planet was in none of them, and cast no shadow farther than a few hundred voxels. The sky's maps hold the ground too, as a roof.
    pub fn set_grid_is_ground(&mut self, grid: GridId, ground: bool) {
        if ground != self.ground_grids.contains(&grid) {
            // (Changed from what it was: counted with the ground's own versions, as it is no longer what it was.)
            self.terrain_version += 1;
            self.dynamic_version += 1;
            if ground {
                self.ground_grids.insert(grid);
            } else {
                self.ground_grids.remove(&grid);
            }
        }
    }

    /// Forgets a ship, its pose and all its bricks and nodes, drawn or hidden.
    pub fn remove_grid(&mut self, grid: GridId) {
        self.grid_changed(grid);
        self.ground_grids.remove(&grid);
        self.ship_poses.remove(&grid);
        self.ship_bricks.retain(|(held, _)| *held != grid);
        self.ship_coarse_nodes.retain(|(held, _)| *held != grid);
        self.volume.clear_grid(VolumeKey::Grid(grid));
    }

    /// How many bricks of ships are drawn.
    pub fn grid_brick_count(&self) -> usize {
        self.ship_bricks.drawn_len()
    }

    /// Tells which voxels of a brick of the terrain block the sun whole, for the walk of the sun's ray through the voxels: the first few cells of the ray from a face are
    /// searched before the shadow map is asked, which removes the strip of light the map leaves at the foot of a wall (`docs/specs/contact-trace-spec.md`). A brick that was
    /// not told of is not known, and the sun is not taken to be blocked in it; telling of a brick again replaces what was told. The shader that walks the ray is used from the
    /// first brick that holds something that blocks the sun, and while there are shadows to correct.
    ///
    /// The bricks told of must be near each other, within a quarter of 64 bricks of the camera: a brick 64 bricks from another one in every direction shares its place in the
    /// tables, and the one told of last is the one that is kept.
    pub fn set_occupancy(&mut self, coordinate: BrickCoordinate, occupancy: &BrickOccupancy) {
        self.volume.set(VolumeKey::Terrain, coordinate, occupancy);
    }

    /// Tells that a brick of the terrain is gone: it is not known again.
    pub fn clear_occupancy(&mut self, coordinate: BrickCoordinate) {
        self.volume.clear(VolumeKey::Terrain, coordinate);
    }

    /// As [`VoxelRenderer::set_occupancy`], for a brick of a ship (or a planet), in the ship's own coordinates. At most four grids (counting the terrain) are traced at once; the
    /// others are drawn as if the volume were not there, and counted in [`VolumeStatistics::rejected`].
    pub fn set_grid_occupancy(
        &mut self,
        grid: GridId,
        coordinate: BrickCoordinate,
        occupancy: &BrickOccupancy,
    ) {
        self.volume
            .set(VolumeKey::Grid(grid), coordinate, occupancy);
    }

    /// Tells that a brick of a ship is gone.
    pub fn clear_grid_occupancy(&mut self, grid: GridId, coordinate: BrickCoordinate) {
        self.volume.clear(VolumeKey::Grid(grid), coordinate);
    }

    /// What the volume of voxels that block the sun holds.
    pub fn occupancy_statistics(&self) -> VolumeStatistics {
        self.volume.statistics()
    }

    /// The grids of ships and planets that have a window just now, which are the ones whose faces are walked and that the faces of others are walked against (there are at most
    /// four windows, and they go to the grids nearest the camera that hold something that blocks the sun, as of the last picture; the terrain of the level, which has a window of
    /// its own, is not among them).
    pub fn windowed_grids(&self) -> Vec<GridId> {
        self.volume
            .window_keys()
            .into_iter()
            .flatten()
            .filter_map(|key| match key {
                VolumeKey::Grid(grid) => Some(grid),
                VolumeKey::Terrain => None,
            })
            .collect()
    }

    /// Draws faces with this shader pack's `pack_shade` from now on, or with the default one for `None` (see [`ShaderPack`]). The engine still works out what is lit and what
    /// is not, and the fog and the sky are still its own. The pack's shaders are made at once, for the kinds the renderer draws with and the heaviest one: if the graphics card
    /// refuses any of them (the checks of [`ShaderPack::new`] are the shader language's, not the card's) this is an error and the renderer draws as it did.
    ///
    /// The settings are the engine's own ([`crate::engine_settings`]) at their defaults: [`VoxelRenderer::set_shader_pack_with_settings`] takes the ones a player has chosen.
    pub fn set_shader_pack(&mut self, pack: Option<&ShaderPack>) -> Result<(), ShaderPackError> {
        self.set_shader_pack_with_settings(pack, &SettingChoices::new())
    }

    /// As [`VoxelRenderer::set_shader_pack`], with these settings chosen (by name: the rest are their defaults): the shaders are made with their values as constants, and are made
    /// again when any changes (a pause of a moment). A name that is not a setting, or a value that is not one of its setting, is an error that changes nothing.
    pub fn set_shader_pack_with_settings(
        &mut self,
        pack: Option<&ShaderPack>,
        choices: &SettingChoices,
    ) -> Result<(), ShaderPackError> {
        let lighting = pack.map_or(DEFAULT_LIGHTING, ShaderPack::lighting);
        static NO_DEFAULTS: SettingChoices = SettingChoices::new();
        let (defaults, own) = match pack {
            Some(pack) => (pack.engine_defaults(), pack.own_settings()),
            None => (&NO_DEFAULTS, &[][..]),
        };
        // (The window asks every frame: what is the same as last time is told apart without making anything.)
        if lighting == self.shading.lighting
            && *choices == self.shading_choices
            && *defaults == self.shading_declared.0
            && own == self.shading_declared.1.as_slice()
        {
            return Ok(());
        }
        let settings = ShaderSettings::resolve_for(defaults, own, choices)
            .map_err(|message| ShaderPackError::bad_settings(&message))?;
        let shading = Shading {
            lighting: lighting.to_owned(),
            settings,
            engine: self.shading.engine.clone(),
        };
        if shading == self.shading {
            // (Other choices that make the same values, such as a default said in words: nothing to make.)
            self.shading_choices = choices.clone();
            self.shading_declared = (defaults.clone(), own.to_vec());
            return Ok(());
        }
        self.make_shaders_from(shading)
            .map_err(|message| ShaderPackError::refused_by_the_graphics_card(&message))?;
        self.shading_choices = choices.clone();
        self.shading_declared = (defaults.clone(), own.to_vec());
        Ok(())
    }

    /// Draws with the engine's own shaders made from this text (a developer's, read from the source folder: see [`EngineShaderTexts`]) from now on, or from the program's own for
    /// `None`; the shader pack and its settings stay as they are. The shaders are made at once, as for a pack, and if the shader language or the graphics card refuses any of them
    /// this is an error that says why and the renderer draws as it did. The text the program has is the same as `None`. The answer is whether anything was made: `false` when the
    /// text is what the renderer already draws with.
    pub fn set_engine_shaders(
        &mut self,
        texts: Option<EngineShaderTexts>,
    ) -> Result<bool, EngineShaderError> {
        let engine = texts
            .filter(|texts| texts != EngineShaderTexts::built_in())
            .map(Arc::new);
        if engine == self.shading.engine {
            return Ok(false);
        }
        let shading = Shading {
            engine,
            ..self.shading.clone()
        };
        self.make_shaders_from(shading)
            .map_err(EngineShaderError)
            .map(|()| true)
    }

    /// Makes the shaders of every kind in use from this shading, and uses them if the graphics card takes them all; if it does not, nothing is changed and the error is its
    /// message.
    fn make_shaders_from(&mut self, shading: Shading) -> Result<(), String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = voxel_shader(&self.device, false, SunWalk::None, &shading);
        let pipelines = VoxelPipelines::new(
            &self.device,
            &self.pipeline_layout,
            &shader,
            self.color_format,
            false,
            SunWalk::None,
            &shading,
        );
        // (The sky is lifted by the setting `scene_lift` too, so its pipeline is made again from the same text.)
        let sky = sky_pipeline(
            &self.device,
            &self.sky_pipeline_layout,
            &shader,
            self.color_format,
        );
        let pictures = self.pictures_in_use.then(|| {
            let shader = voxel_shader(&self.device, true, SunWalk::None, &shading);
            let pipelines = VoxelPipelines::new(
                &self.device,
                &self.picture_pipeline_layout,
                &shader,
                self.color_format,
                true,
                SunWalk::None,
                &shading,
            );
            (shader, pipelines)
        });
        let mut contact = self.contact.take();
        if let Some(contact) = &mut contact {
            contact.set_shading(&shading);
            // (The heaviest kind: if the card takes this one it takes the others, which have less of the engine's code round the same pack.)
            contact.ensure_pipelines(
                &self.device,
                self.color_format,
                self.pictures_in_use,
                SunWalk::Voxels {
                    shapes: true,
                    other_windows: true,
                    entities: true,
                },
            );
        }
        if let Some(error) = pollster::block_on(scope.pop()) {
            // (The old pack's shaders are made again lazily, from the old text.)
            if let Some(contact) = &mut contact {
                contact.set_shading(&self.shading);
            }
            self.contact = contact;
            return Err(error.to_string());
        }
        self.contact = contact;
        self.shading = shading;
        self.sky_pipeline = sky;
        self.plain_pipelines = pipelines;
        match pictures {
            Some((shader, pipelines)) => {
                self.picture_shader = Some(shader);
                self.picture_pipelines = Some(pipelines);
            }
            None => {
                self.picture_shader = None;
                self.picture_pipelines = None;
            }
        }
        Ok(())
    }

    /// Chooses what is drawn of the walk of the sun's ray: the picture, or its answer alone (see [`ContactDebug`]).
    pub fn set_contact_debug(&mut self, debug: ContactDebug) {
        self.contact_debug = debug;
    }

    /// Chooses whether the picture draws only the faces of each brick that can look at the camera (the default) or all six, as it once did. The pictures are the same to the
    /// pixel, and the first is faster by a fifth to a third of a frame on an integrated GPU; the switch is for the tests that check that, and for whoever measures it.
    pub fn set_skip_faces_looking_away(&mut self, enabled: bool) {
        self.skip_faces_looking_away = enabled;
    }

    /// Chooses whether the sun's ray is tested against the boxes of the nearest entities (avatars and boxes), as a face of a grid meets the shade of an entity from the very foot of it
    /// (the default), or the entities are left to the shadow map alone, which leaves a lit strip a texel or two wide at their feet. The switch is for the tests that check that.
    pub fn set_entities_in_the_sun_walk(&mut self, enabled: bool) {
        self.entities_in_the_sun_walk = enabled;
    }

    /// Tells the renderer the cells of the shapes of the block table (`BlockTable::shape_cells`), which the voxels that block the sun in part
    /// ([`voxel_meshing::BrickOccupancy::Shaped`]) refer to by their places in the list. Without them such a voxel is taken to be clear.
    pub fn set_sun_shapes(&mut self, shapes: &[[u64; 8]]) {
        if self.sun_shapes != shapes {
            self.sun_shapes = shapes.to_vec();
            self.sun_shapes_written = false;
        }
    }

    /// How far each grid that has bricks told of is from the camera, in voxels: to the nearest point of the box that holds the bricks of it that block the sun (0 when the camera
    /// is in it), and infinite for a grid that has none, or that has no pose.
    fn grid_distances(&self, camera: &Camera) -> HashMap<VolumeKey, f64> {
        let mut distances = HashMap::new();
        for key in self.volume.grid_keys() {
            let place = match key {
                VolumeKey::Terrain => Some(camera.position),
                VolumeKey::Grid(grid) => self
                    .ship_poses
                    .get(&grid)
                    .and_then(|pose| pose.world_to_local(camera.position)),
            };
            let distance = match (place, self.volume.solid_bounds(key)) {
                (Some(place), Some([low, high])) => {
                    let (brick, offset) = (place.brick(), place.offset());
                    let at = [brick.x(), brick.y(), brick.z()];
                    let mut squared = 0.0;
                    for axis in 0..3 {
                        let position = at[axis] as f64 * 32.0 + offset[axis];
                        let (lowest, highest) =
                            (low[axis] as f64 * 32.0, (high[axis] + 1) as f64 * 32.0);
                        let outside = (lowest - position).max(position - highest).max(0.0);
                        squared += outside * outside;
                    }
                    squared.sqrt()
                }
                _ => f64::INFINITY,
            };
            distances.insert(key, distance);
        }
        distances
    }

    /// Gives the windows to the nearest grids (see [`Volume::rebalance`]), makes the graphics card's side of the volume when the first voxel that blocks the sun is told of, and
    /// writes what changed since the last picture into it.
    fn prepare_volume(&mut self, camera: &Camera) {
        let distances = self.grid_distances(camera);
        self.volume
            .rebalance(&|key| distances.get(&key).copied().unwrap_or(f64::INFINITY));
        if self.contact.is_none() {
            if !self.volume.is_active() {
                return;
            }
            self.contact = Some(ContactGpu::new(
                &self.shading,
                &self.device,
                &self.frame_layout,
                &self.placement_layout,
                &self.companion_layout,
                self.volume.maximum_slots(),
                self.volume.maximum_partial_slots(),
            ));
            self.sun_shapes_written = false;
        }
        if let Some(contact) = &mut self.contact {
            if !self.sun_shapes_written {
                contact.set_shapes(&self.device, &self.queue, &self.sun_shapes);
                self.sun_shapes_written = true;
            }
            let mut changes = self.volume.drain();
            let partial_slots = std::mem::take(&mut changes.partial_slots);
            contact.write(
                &self.device,
                &self.queue,
                changes,
                self.volume.slots_wanted(),
                self.volume.partial_slots_wanted(),
            );
            contact.write_partial_slots(&self.queue, partial_slots);
        }
    }

    /// Where each window of the volume is for a picture taken from `camera`, and the numbers the placements of their faces carry (the window's number from 1, or 0 for a window
    /// that is not traced: it holds nothing that blocks the sun, or its grid has no pose).
    ///
    /// A window counts its voxels from the lowest corner of the brick the camera is in, in the grid's own coordinates (found in exact arithmetic, as the placements of bricks
    /// are), so that what is drawn is within a few hundred voxels of its origin, where an `f32` is good to a hundred-thousandth of a voxel.
    fn volume_frame(&self, camera: &Camera) -> VolumeFrame {
        let mut frame = VolumeFrame {
            uniform: Zeroable::zeroed(),
            numbers: [0; MAXIMUM_WINDOWS],
        };
        for (index, key) in self.volume.window_keys().into_iter().enumerate() {
            let Some(key) = key else {
                continue;
            };
            if self.volume.window_of(key).is_none() {
                continue;
            }
            let (brick, origin, rotation) = match key {
                VolumeKey::Terrain => {
                    let brick = camera.position.brick();
                    let origin = crate::camera::gpu_vector(
                        WorldPosition::new(brick, [0.0; 3]).relative_to(camera.position),
                    );
                    (brick, origin, NO_TURN.map(|row| row.map(f64::from)))
                }
                VolumeKey::Grid(grid) => {
                    let Some(pose) = self.ship_poses.get(&grid) else {
                        continue;
                    };
                    let Some(local) = pose.world_to_local(camera.position) else {
                        continue;
                    };
                    let brick = local.brick();
                    let rotation = pose.rotation_matrix();
                    let corner = [
                        brick.x() as f64 * 32.0,
                        brick.y() as f64 * 32.0,
                        brick.z() as f64 * 32.0,
                    ];
                    let from_camera = pose.origin_relative_to(camera.position);
                    let origin = crate::camera::gpu_vector(std::array::from_fn(|row| {
                        from_camera[row]
                            + rotation[row][0] * corner[0]
                            + rotation[row][1] * corner[1]
                            + rotation[row][2] * corner[2]
                    }));
                    (brick, origin, rotation)
                }
            };
            let wrapped = |component: i128| component.rem_euclid(WINDOW_BRICKS as i128) as u32;
            // The box of the window's bricks that block the sun, in voxels from the window's origin.
            let bounds = self
                .volume
                .solid_bounds(key)
                .map_or([[0.0; 4]; 2], |[low, high]| {
                    let from_origin = |bricks: [i128; 3], edge: i128| {
                        let place = |axis: usize| {
                            ((bricks[axis] + edge - [brick.x(), brick.y(), brick.z()][axis]) * 32)
                                as f32
                        };
                        [place(0), place(1), place(2), 0.0]
                    };
                    [from_origin(low, 0), from_origin(high, 1)]
                });
            frame.uniform.windows[index] = WindowUniform {
                origin: [origin.x, origin.y, origin.z, 1.0],
                // (The matrix from the world's axes to the grid's is the turn's transpose: its columns are the rows of the turn.)
                to_local: std::array::from_fn(|column| {
                    [
                        rotation[column][0] as f32,
                        rotation[column][1] as f32,
                        rotation[column][2] as f32,
                        0.0,
                    ]
                }),
                brick: [
                    wrapped(brick.x()),
                    wrapped(brick.y()),
                    wrapped(brick.z()),
                    (index * WINDOW_ENTRIES) as u32,
                ],
                bounds_low: bounds[0],
                bounds_high: bounds[1],
            };
            frame.numbers[index] = index as u32 + 1;
        }
        frame
    }

    fn brick_of(&self, key: HeldMesh) -> &GpuBrick {
        match key {
            HeldMesh::Brick(coordinate) => self.bricks.drawn(&coordinate).expect(DRAWN),
            HeldMesh::GridBrick(grid, coordinate) => {
                self.ship_bricks.drawn(&(grid, coordinate)).expect(DRAWN)
            }
            HeldMesh::Node(cube) => self.coarse_nodes.drawn(&cube).expect(DRAWN),
            HeldMesh::GridNode(grid, cube) => {
                self.ship_coarse_nodes.drawn(&(grid, cube)).expect(DRAWN)
            }
        }
    }

    fn mesh(&self, key: MeshKey) -> &GpuBrick {
        match key {
            MeshKey::Held(held) => self.brick_of(held),
            MeshKey::Avatar(color) => &self.avatar_meshes[color],
            MeshKey::Box(key) => &self.box_meshes[&key],
        }
    }

    /// Every thing that may be drawn this frame, placed relative to the camera: the placement of a brick is computed exactly from integers, then it is only a matter of which
    /// of them the camera sees and which a shadow map wants.
    fn gather(&self, camera: &Camera, traced: &[u32; MAXIMUM_WINDOWS]) -> Gathered {
        // (Sized once: thousands are gathered a frame.)
        let mut drawables: Vec<Drawable> = Vec::with_capacity(
            self.bricks.drawn_len()
                + self.coarse_nodes.drawn_len()
                + self.ship_bricks.drawn_len()
                + self.ship_coarse_nodes.drawn_len()
                + self.avatars.len()
                + self.entity_boxes.len(),
        );
        // (The number of the window a grid's faces are traced in: 0 for a grid with none.)
        // (Found once for the frame: there are a few windows, and this is asked for every brick of every ship and planet.)
        let windows: Vec<(VolumeKey, u32)> = self
            .volume
            .window_keys()
            .into_iter()
            .enumerate()
            .filter_map(|(slot, key)| {
                let key = key?;
                self.volume.window_of(key).map(|_| (key, traced[slot]))
            })
            .collect();
        let window_of = |key: VolumeKey| {
            windows
                .iter()
                .find(|(held, _)| *held == key)
                .map_or(0, |&(_, number)| number)
        };
        let terrain_window = window_of(VolumeKey::Terrain);
        for &coordinate in self.bricks.drawn_keys() {
            let corner = WorldPosition::new(coordinate, [0.0; 3]).relative_to(camera.position);
            let corner = crate::camera::gpu_vector(corner);
            drawables.push(Drawable {
                mesh: MeshKey::Held(HeldMesh::Brick(coordinate)),
                placement: Placement {
                    offset: corner,
                    scale: 1.0,
                    rotation: NO_TURN,
                    volume: terrain_window,
                },
                middle: corner + Vec3::splat(BRICK_CENTER_OFFSET),
                radius: BRICK_BOUNDING_RADIUS,
                dynamic: false,
            });
        }
        // Coarse nodes of the terrain: a node of detail level `n` is `2^n` bricks along an edge, drawn from its mesh in cells of `2^n` voxels.
        for &cube in self.coarse_nodes.drawn_keys() {
            let scale = cell_scale(cube.level());
            let corner = crate::camera::gpu_vector(
                WorldPosition::new(cube.origin(), [0.0; 3]).relative_to(camera.position),
            );
            let (middle, radius) = node_sphere(corner, scale);
            drawables.push(Drawable {
                mesh: MeshKey::Held(HeldMesh::Node(cube)),
                placement: Placement {
                    offset: corner,
                    scale,
                    rotation: NO_TURN,
                    // (The cells of a coarse node are not the voxels the volume holds.)
                    volume: 0,
                },
                middle,
                radius,
                dynamic: false,
            });
        }
        // A ship's brick is placed by turning its place in the ship and adding the ship's place, in `f64` so that a brick far along a
        // big ship is as exact as one near its origin.
        let frames: BTreeMap<GridId, ShipFrame> = self
            .ship_poses
            .iter()
            .map(|(&grid, pose)| {
                (
                    grid,
                    ShipFrame {
                        rotation: pose.rotation_matrix(),
                        origin: pose.origin_relative_to(camera.position),
                    },
                )
            })
            .collect();
        for &(grid, coordinate) in self.ship_bricks.drawn_keys() {
            let Some(frame) = frames.get(&grid) else {
                continue;
            };
            let place = |local: [f64; 3]| -> Vec3 {
                Vec3::from_array(std::array::from_fn(|row| {
                    (frame.origin[row]
                        + frame.rotation[row][0] * local[0]
                        + frame.rotation[row][1] * local[1]
                        + frame.rotation[row][2] * local[2]) as f32
                }))
            };
            let local = [
                coordinate.x() as f64 * 32.0,
                coordinate.y() as f64 * 32.0,
                coordinate.z() as f64 * 32.0,
            ];
            drawables.push(Drawable {
                mesh: MeshKey::Held(HeldMesh::GridBrick(grid, coordinate)),
                placement: Placement {
                    offset: place(local),
                    scale: 1.0,
                    rotation: frame.rotation.map(|row| row.map(|entry| entry as f32)),
                    volume: window_of(VolumeKey::Grid(grid)),
                },
                middle: place(local.map(|component| component + f64::from(BRICK_CENTER_OFFSET))),
                radius: BRICK_BOUNDING_RADIUS,
                dynamic: !self.ground_grids.contains(&grid),
            });
        }
        for &(grid, cube) in self.ship_coarse_nodes.drawn_keys() {
            let Some(frame) = frames.get(&grid) else {
                continue;
            };
            let scale = cell_scale(cube.level());
            let place = |local: [f64; 3]| -> Vec3 {
                Vec3::from_array(std::array::from_fn(|row| {
                    (frame.origin[row]
                        + frame.rotation[row][0] * local[0]
                        + frame.rotation[row][1] * local[1]
                        + frame.rotation[row][2] * local[2]) as f32
                }))
            };
            let origin = cube.origin();
            let local = [
                origin.x() as f64 * 32.0,
                origin.y() as f64 * 32.0,
                origin.z() as f64 * 32.0,
            ];
            let half = f64::from(BRICK_CENTER_OFFSET) * f64::from(scale);
            drawables.push(Drawable {
                mesh: MeshKey::Held(HeldMesh::GridNode(grid, cube)),
                placement: Placement {
                    offset: place(local),
                    scale,
                    rotation: frame.rotation.map(|row| row.map(|entry| entry as f32)),
                    volume: 0,
                },
                middle: place(local.map(|component| component + half)),
                radius: BRICK_BOUNDING_RADIUS * scale,
                dynamic: !self.ground_grids.contains(&grid),
            });
        }
        let pieces = drawables.len();
        // Avatars are placed like bricks: by where their model's corner is relative to the camera.
        let eye = Vec3::splat(f32::from(AVATAR_EYE_VOXEL) + 0.5);
        for avatar in &self.avatars {
            let relative = crate::camera::gpu_vector(avatar.position.relative_to(camera.position));
            drawables.push(Drawable {
                mesh: MeshKey::Avatar(avatar.color as usize % AVATAR_COLOR_COUNT),
                placement: Placement {
                    offset: relative - eye,
                    scale: 1.0,
                    rotation: NO_TURN,
                    volume: 0,
                },
                middle: relative,
                radius: AVATAR_BOUNDING_RADIUS,
                dynamic: true,
            });
        }
        let avatars_end = drawables.len();
        for entity_box in &self.entity_boxes {
            let relative =
                crate::camera::gpu_vector(entity_box.position.relative_to(camera.position));
            let (corner, rotation) = entity_box_corner(relative, entity_box.orientation);
            drawables.push(Drawable {
                mesh: MeshKey::Box(entity_box.key()),
                placement: Placement {
                    offset: corner,
                    scale: 1.0,
                    rotation,
                    volume: 0,
                },
                middle: relative,
                radius: ENTITY_BOX_BOUNDING_RADIUS,
                dynamic: true,
            });
        }
        Gathered {
            drawables,
            pieces,
            avatars_end,
        }
    }

    /// The things a cascade's map is drawn from, and how high the highest of them reaches: those the cascade wants (see [`Cascade::wants_caster`]), without the things that move
    /// if the cascade is one that keeps its map for a while.
    fn shadow_casters(
        drawables: &[Drawable],
        kind: MapKind,
        cascade: &Cascade,
        basis: &LightBasis,
    ) -> (Vec<usize>, f32) {
        let with_things_that_move = kind.holds_things_that_move(cascade);
        let mut casters = Vec::new();
        let mut highest = f32::NEG_INFINITY;
        for (index, drawable) in drawables.iter().enumerate() {
            if (with_things_that_move || !drawable.dynamic)
                && cascade.wants_caster(basis, drawable.middle, drawable.radius)
            {
                casters.push(index);
                highest = highest.max(Cascade::top_of(basis, drawable.middle, drawable.radius));
            }
        }
        (casters, highest)
    }

    /// What drawing these casters into a map of this kind from this light takes, as a number of quads: the quads of the faces drawn, and for each caster something for the calls
    /// it takes to draw them (a brick is a few calls and a few hundred quads, and the calls cost about as much as the quads).
    fn shadow_cost(
        &self,
        drawables: &[Drawable],
        kind: MapKind,
        casters: &[usize],
        basis: &LightBasis,
    ) -> usize {
        casters
            .iter()
            .map(|&index| {
                SHADOW_CALL_COST_QUADS
                    + self.mesh(drawables[index].mesh).map_quads(
                        kind,
                        &drawables[index].placement.rotation,
                        basis.toward_sun,
                    )
            })
            .sum()
    }

    /// The shadow maps for this frame, if there are to be any: for each cascade, whether its map is drawn again or kept, and what is drawn into it. `seen` are the drawables the
    /// camera sees. None while shadows are off, while there is no sun or sky to shade, while the ground of a flat level hides the sun from everything, and while nothing is seen.
    /// The sky's maps (the terrain from straight above, for [`Atmosphere::sky_light_under_cover`]) are planned the same way, if the cover is counted and there is a ground or a
    /// planet to say which way is up.
    fn plan_shadows(
        &mut self,
        camera: &Camera,
        aspect_ratio: f32,
        drawables: &[Drawable],
        seen: &[usize],
    ) -> Option<ShadowPlan> {
        let atmosphere = &self.atmosphere;
        // (The night light is the sky's light too, and where the cover of the sky is counted it is counted for that.)
        let lights =
            atmosphere.sun_light != 0 || atmosphere.sky_light != 0 || atmosphere.night_light != 0;
        if !atmosphere.shadows || !lights || seen.is_empty() {
            return None;
        }
        let sun = Vec3::from_array(atmosphere.sun_direction).normalize_or(Vec3::Y);
        let widths = half_widths(atmosphere.fog_end);
        let cover_counted = (atmosphere.sky_light > 0 || atmosphere.night_light > 0)
            && atmosphere.sky_light_under_cover < 255;
        let (balls, flat_ground) = balls_and_ground(&self.sun_occluders, camera.position);
        // A sun below the horizon of a flat ground casts nothing: only the night's sky has anything to be covered from.
        let sun_hidden = flat_ground && sun.y <= -(SUN_DISC_SOFTNESS + TWILIGHT_SOFTNESS);
        if sun_hidden && !(cover_counted && atmosphere.night_light > 0) {
            return None;
        }
        self.shadow_frame += 1;
        // How near the camera and how far from it the things it sees are: a cascade is used only if something seen is looked up in it.
        let mut nearest = f32::INFINITY;
        let mut farthest = 0.0f32;
        for &index in seen {
            let (distance, _) = length_and_direction(drawables[index].middle);
            nearest = nearest.min((distance - drawables[index].radius).max(0.0));
            farthest = farthest.max(distance + drawables[index].radius);
        }
        let seen_box = box_seen(
            camera,
            aspect_ratio,
            seen.iter()
                .map(|&index| (drawables[index].middle, drawables[index].radius)),
        );
        let view = SeenFromTheCamera {
            camera,
            drawables,
            nearest,
            farthest,
            seen_box,
            frame: self.shadow_frame,
        };
        let mut spent = 0usize;
        let cascades = if sun_hidden {
            Vec::new()
        } else {
            self.plan_maps(
                MapKind::Sun,
                &view,
                &LightBasis::new(sun),
                &widths,
                &mut spent,
            )
        };
        // (The sky's maps are squares round the camera looked in by the distance from it, which says nothing of a view with no perspective, whose camera is far from what it
        // sees: in such a view the sky is taken to be open.)
        let sky = match zenith(&balls, flat_ground) {
            Some(up) if cover_counted && seen_box.is_none() => self.plan_maps(
                MapKind::Sky,
                &view,
                &LightBasis::new(up),
                &sky_half_widths(),
                &mut spent,
            ),
            _ => Vec::new(),
        };
        Some(ShadowPlan { cascades, sky })
    }

    /// The cascades of one kind of map, of these half widths, for the light in this frame (`basis`; toward the sun, or up): for each, whether its map is drawn again or kept, and
    /// what is drawn into it. `spent` is how many quads of maps have been drawn again in this frame already.
    ///
    /// A map is drawn again when it is wrong: there is none, or the camera has moved too far from where it was (see [`Cascade::holds_after_moving`]) or the light has turned too
    /// far ([`SUN_DRIFT`] times ten; for the sky it is the camera going round a planet). A map that is a little out of date (the light a little turned, the terrain or the things
    /// that move changed) is drawn again when it has waited long enough and there is room in the frame for it, finest first: the map of terrain that changed waits longer the
    /// coarser the cascade ([`terrain_refresh_age`]) and every map waits for as many frames as it has times the budget in quads to draw.
    fn plan_maps(
        &mut self,
        kind: MapKind,
        view: &SeenFromTheCamera,
        basis: &LightBasis,
        widths: &[f32],
        spent: &mut usize,
    ) -> Vec<PlannedCascade> {
        let SeenFromTheCamera {
            camera,
            drawables,
            nearest,
            farthest,
            seen_box,
            frame,
        } = *view;
        let light = basis.toward_sun;
        let camera_across_the_light = basis.coordinates_of(camera.position);
        let mut previous_reach = 0.0;
        let mut cascades = Vec::new();
        // A view with no perspective has one map of the sun, fitted to the box it sees.
        let fitted = seen_box.map(|corners| {
            (
                Cascade::fitted(basis, camera_across_the_light, &corners),
                corners,
            )
        });
        let widths: Vec<f32> = match &fitted {
            Some((cascade, _)) => vec![cascade.half_width],
            None => widths.to_vec(),
        };
        for (index, &half_width) in widths.iter().enumerate() {
            let slot = kind.first_layer() + index;
            let mut cascade = fitted.map_or_else(
                || kind.cascade(half_width, camera_across_the_light),
                |(cascade, _)| cascade,
            );
            let serves = cascade.serves(previous_reach, nearest, farthest);
            previous_reach = cascade.reach;
            let kept = self.shadow_cache[slot]
                .as_ref()
                .filter(|kept| kept.cascade.stands_for(&cascade));
            // How the map that is kept stands: where the camera is from where it was, how far the light has turned, what has changed.
            let moved = kept.map_or(Vec3::ZERO, |kept| {
                crate::camera::gpu_vector(camera.position.relative_to(kept.camera))
            });
            let standing = kept.map(|kept| Standing {
                holds: match &fitted {
                    Some((_, corners)) => kept.cascade.holds_box(&kept.basis, moved, corners),
                    None => kept.cascade.holds_after_moving(&kept.basis, moved),
                },
                turned: if kept.basis.toward_sun.dot(light) > 0.0 {
                    kept.basis.toward_sun.cross(light).length()
                } else {
                    f32::INFINITY
                },
                terrain_changed: kept.terrain_version != self.terrain_version,
                things_changed: kind.holds_things_that_move(&cascade)
                    && kept.dynamic_version != self.dynamic_version,
                waited: frame - kept.frame,
            });
            let wrong = standing.is_none_or(|standing| standing.is_wrong());
            let mut found = None;
            let redraw = serves
                && draw_again(standing, index, *spent, || {
                    let (casters, highest) = Self::shadow_casters(drawables, kind, &cascade, basis);
                    let cost = self.shadow_cost(drawables, kind, &casters, basis);
                    found = Some((casters, highest));
                    cost
                });
            let (casters, highest) = match found {
                Some(found) => found,
                None if redraw => Self::shadow_casters(drawables, kind, &cascade, basis),
                None => (Vec::new(), f32::NEG_INFINITY),
            };
            if redraw {
                // (A fitted map has a depth range of its box as well as of what casts into it.)
                let of_the_box = cascade.range;
                cascade.fit(highest);
                if fitted.is_some() {
                    cascade.range = cascade.range.max(of_the_box);
                }
                *spent += self.shadow_cost(drawables, kind, &casters, basis);
                self.shadow_cache[slot] = Some(CascadeCache {
                    cascade,
                    basis: *basis,
                    camera: camera.position,
                    terrain_version: self.terrain_version,
                    dynamic_version: self.dynamic_version,
                    frame,
                });
                cascades.push(PlannedCascade {
                    cascade,
                    basis: *basis,
                    moved: Vec3::ZERO,
                    used: true,
                    drawn: true,
                    casters,
                });
            } else if let (false, Some(kept)) = (wrong, kept) {
                cascades.push(PlannedCascade {
                    cascade: kept.cascade,
                    basis: kept.basis,
                    moved,
                    used: true,
                    drawn: false,
                    casters,
                });
            } else {
                // Nothing in the picture is looked up in it, and what it held is wrong for where the camera is: not used.
                cascades.push(PlannedCascade {
                    cascade,
                    basis: *basis,
                    moved: Vec3::ZERO,
                    used: false,
                    drawn: false,
                    casters,
                });
            }
        }
        cascades
    }

    /// Draws every visible brick into `color_view`, which must be `size` pixels in the renderer's
    /// colour format.
    pub fn render(
        &mut self,
        color_view: &wgpu::TextureView,
        size: (u32, u32),
        camera: &Camera,
    ) -> RenderStatistics {
        self.ensure_depth_target(size);
        let aspect_ratio = size.0 as f32 / size.1 as f32;
        let view_projection = camera.view_projection(aspect_ratio);
        let frustum = Frustum::of_camera(camera, aspect_ratio);
        // (An orthographic camera sees along one direction from everywhere: whether a face looks at it is not a matter of where it is, so every face is drawn.)
        let skip_faces_looking_away = self.skip_faces_looking_away;
        // (A camera with perspective sees a face or not by where it is; an orthographic one by the way it looks alone.)
        let along = camera.is_orthographic().then(|| camera.forward());

        self.prepare_volume(camera);
        let volume_frame = self.volume_frame(camera);
        let Gathered {
            drawables,
            pieces,
            avatars_end,
        } = self.gather(camera, &volume_frame.numbers);
        let sees = |index: usize| {
            frustum.intersects_sphere(drawables[index].middle, drawables[index].radius)
        };
        // What the camera sees, nearer bricks first so that they hide farther ones early.
        let mut seen_pieces: Vec<(f32, usize)> = (0..pieces)
            .filter(|&index| sees(index))
            .map(|index| (drawables[index].middle.length_squared(), index))
            .collect();
        seen_pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let visible: Vec<usize> = seen_pieces.into_iter().map(|(_, index)| index).collect();
        let visible_avatars: Vec<usize> = (pieces..avatars_end).filter(|&i| sees(i)).collect();
        let visible_boxes: Vec<usize> = (avatars_end..drawables.len())
            .filter(|&i| sees(i))
            .collect();
        let held = |index: usize| match drawables[index].mesh {
            MeshKey::Held(key) => key,
            _ => unreachable!("only the first drawables are bricks and nodes"),
        };

        let seen: Vec<usize> = visible
            .iter()
            .chain(&visible_avatars)
            .chain(&visible_boxes)
            .copied()
            .collect();
        let shadows = self.plan_shadows(camera, aspect_ratio, &drawables, &seen);
        if shadows.is_some() && !self.shadow_target.full_size {
            self.shadow_target = ShadowTarget::new(&self.device, true);
            self.remake_frame_bind_group();
        }
        // The faces are walked (the shader with the walk of the sun's ray is used) while some window of voxels that block the sun is in view, and there are shadows for the
        // walk to correct, or its answer is asked for. Whenever a window is in view the shader has the voxels, for the shade of the corners of faces (`volume_shade_level`); with no
        // walk it is the shader that has them and nothing more.
        let traced_windows = volume_frame
            .numbers
            .iter()
            .filter(|&&number| number != 0)
            .count();
        let tracing = self.contact.is_some() && traced_windows > 0;
        let walking = tracing && (shadows.is_some() || self.contact_debug != ContactDebug::Off);
        let with_pictures = self.pictures_in_use && self.picture_distance > 0.0;
        // The walk goes through the eighths of voxels that block the sun in part only while some brick has such voxels: the code for it makes the shader slower even where there
        // are none.
        let with_shapes = self.volume.has_partials();
        // And through the windows of the other grids only while there are two or more windows to walk: with one, a face has nothing but its own grid's voxels to meet.
        let with_other_windows = traced_windows >= 2;
        // And against the boxes of entities only while some are set.
        let sun_boxes = if self.entities_in_the_sun_walk {
            nearest_sun_boxes(&self.avatars, &self.entity_boxes, camera.position)
        } else {
            Vec::new()
        };
        let with_entities = !sun_boxes.is_empty();
        let walk = if walking {
            SunWalk::Voxels {
                shapes: with_shapes,
                other_windows: with_other_windows,
                entities: with_entities,
            }
        } else {
            SunWalk::Shade
        };
        if tracing && let Some(contact) = &mut self.contact {
            contact.ensure_pipelines(&self.device, self.color_format, with_pictures, walk);
        }

        // Each thing drawn has a place in the buffer of placements: the pictures' first (bricks, then avatars, then boxes), then what only the shadow maps draw.
        let mut slots = Slots::new(drawables.len());
        for &index in seen.iter() {
            slots.slot(&drawables, index);
        }
        if let Some(plan) = &shadows {
            for planned in plan
                .cascades
                .iter()
                .chain(&plan.sky)
                .filter(|planned| planned.drawn)
            {
                for &index in &planned.casters {
                    slots.slot(&drawables, index);
                }
            }
        }

        let mut statistics = RenderStatistics {
            avatars_drawn: visible_avatars.len(),
            entity_boxes_drawn: visible_boxes.len(),
            bricks_drawn: visible.len(),
            coarse_nodes_drawn: visible
                .iter()
                .filter(|&&index| matches!(held(index), HeldMesh::Node(_) | HeldMesh::GridNode(..)))
                .count(),
            bricks_culled: pieces - visible.len(),
            traced_windows: if walking { traced_windows } else { 0 },
            walked_shapes: walking && with_shapes,
            walked_other_windows: walking && with_other_windows,
            walked_entities: walking && with_entities,
            quads_drawn: visible
                .iter()
                .map(|&index| self.mesh(drawables[index].mesh).quad_total())
                .sum(),
            detailed_quads_drawn: visible
                .iter()
                .map(|&index| self.mesh(drawables[index].mesh).detailed_count as usize)
                .sum(),
            ..RenderStatistics::default()
        };
        if let Some(plan) = &shadows {
            statistics.shadow_cascades_drawn =
                plan.cascades.iter().filter(|planned| planned.drawn).count();
            statistics.shadow_casters_drawn = plan
                .cascades
                .iter()
                .map(|planned| planned.casters.len())
                .sum();
            statistics.sky_cascades_drawn = plan.sky.iter().filter(|planned| planned.drawn).count();
        }

        self.write_placements(&slots.placements);
        self.write_frame_uniform(
            view_projection,
            camera.vertical_field_of_view / size.1 as f32,
            sky_rays_of(camera, view_projection),
            camera.position,
            shadows.as_ref(),
        );
        if tracing && let Some(contact) = &self.contact {
            let mut windows = volume_frame.uniform;
            windows.debug = match self.contact_debug {
                ContactDebug::Off => [0; 4],
                ContactDebug::Answer { cells } => [cells, 1, 0, 0],
            };
            windows.entities = [sun_boxes.len() as u32, 0, 0, 0];
            windows.boxes[..sun_boxes.len()].copy_from_slice(&sun_boxes);
            contact.write_windows(&self.queue, &windows);
        }
        self.crosshair.set_screen_size(&self.queue, size);
        self.overlay.set_screen_size(&self.queue, size);

        let depth_view = &self
            .depth
            .as_ref()
            .expect("depth target was just created")
            .view;
        let [red, green, blue] = lifted_color(
            srgb_to_linear_color(self.atmosphere.sky_color),
            self.shading.settings.scene_lift(),
        );
        let placement_offset =
            |index: usize| (u64::from(slots.get(index)) * self.placement_stride) as u32;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxel frame"),
            });
        // The shadow maps first: the sun's view of what is near the camera, a map for each cascade that something is looked up in; and the terrain seen from straight above.
        if let Some(plan) = &shadows {
            let sun_maps = plan
                .cascades
                .iter()
                .enumerate()
                .map(|(index, planned)| (MapKind::Sun, index, planned));
            let sky_maps = plan
                .sky
                .iter()
                .enumerate()
                .map(|(index, planned)| (MapKind::Sky, index, planned));
            for (kind, index, planned) in sun_maps.chain(sky_maps) {
                if !planned.drawn {
                    continue;
                }
                let layer = kind.first_layer() + index;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadow pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.shadow_target.layer_views[layer],
                        depth_ops: Some(wgpu::Operations {
                            // (Depth grows toward the light: 0 is as far from it as the map goes, where nothing is.)
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint16);
                let frame_offset = ((layer as u64 + 1) * self.frame_stride) as u32;
                // (Blocks that cut holes cast shadows with holes: their pipelines read the pictures, and are used only while such blocks are in the palette and pictures are
                // drawn at all; otherwise the maps are drawn as they always were.)
                let cutout_pipelines = match &self.cutout_shadow_pipelines {
                    Some(pipelines) if self.cutouts_in_use && self.picture_distance > 0.0 => {
                        Some(pipelines)
                    }
                    _ => None,
                };
                pass.set_bind_group(
                    0,
                    if cutout_pipelines.is_some() {
                        &self.shadow_picture_group
                    } else {
                        &self.shadow_frame_group
                    },
                    &[frame_offset],
                );
                // (Only the faces the map keeps, the backs of things for the sun and the fronts for the sky: the others are not kept, and are not worth the vertices.)
                let toward_light = planned.basis.toward_sun;
                let (holes, solid) = match (kind, cutout_pipelines) {
                    (MapKind::Sun, None) => (&self.shadow_pipelines, &self.shadow_pipelines),
                    (MapKind::Sky, None) => (&self.sky_pipelines, &self.sky_pipelines),
                    (MapKind::Sun, Some((sun, _))) => (&sun.holes, &sun.solid),
                    (MapKind::Sky, Some((_, sky))) => (&sky.holes, &sky.solid),
                };
                let mut bound = None;
                for &caster in &planned.casters {
                    let mesh = self.mesh(drawables[caster].mesh);
                    let Some(quads) = &mesh.quads else {
                        continue;
                    };
                    let rotation = &drawables[caster].placement.rotation;
                    let ranges =
                        GpuBrick::map_faces(kind, &mesh.quad_faces, rotation, toward_light);
                    if ranges.is_empty() {
                        continue;
                    }
                    pass.set_bind_group(
                        1,
                        &self.placements.bind_group,
                        &[placement_offset(caster)],
                    );
                    if bound != Some(mesh.cuts_holes) {
                        bound = Some(mesh.cuts_holes);
                        pass.set_pipeline(&if mesh.cuts_holes { holes } else { solid }.quads);
                    }
                    pass.set_vertex_buffer(0, quads.slice(..));
                    for range in ranges {
                        pass.draw_indexed(0..6, 0, range);
                    }
                }
                let mut bound = None;
                for &caster in &planned.casters {
                    let mesh = self.mesh(drawables[caster].mesh);
                    let Some(detailed) = &mesh.detailed else {
                        continue;
                    };
                    let rotation = &drawables[caster].placement.rotation;
                    let ranges =
                        GpuBrick::map_faces(kind, &mesh.detailed_faces, rotation, toward_light);
                    if ranges.is_empty() {
                        continue;
                    }
                    pass.set_bind_group(
                        1,
                        &self.placements.bind_group,
                        &[placement_offset(caster)],
                    );
                    if bound != Some(mesh.cuts_holes) {
                        bound = Some(mesh.cuts_holes);
                        pass.set_pipeline(&if mesh.cuts_holes { holes } else { solid }.detailed);
                    }
                    pass.set_vertex_buffer(0, detailed.slice(..));
                    for range in ranges {
                        pass.draw_indexed(0..6, 0, range);
                    }
                }
            }
        }
        let mut looking_away_skipped = 0usize;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(red),
                            g: f64::from(green),
                            b: f64::from(blue),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        // (Depth is reversed: 0 is as far as can be.)
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint16);
            pass.set_bind_group(0, &self.frame_bind_group, &[]);
            if with_pictures {
                pass.set_bind_group(3, &self.companion_group, &[]);
            }
            // (With no distance, or no picture on any block, the pipelines that read no picture: they are cheaper, by about a tenth of a frame on an integrated GPU. And while
            // nothing is traced, the ones that have no walk of the sun's ray in them.)
            let pipelines = match (&self.contact, tracing) {
                (Some(contact), true) => {
                    pass.set_bind_group(2, contact.bind_group_ref(), &[]);
                    contact.pipelines(with_pictures, walk)
                }
                _ => match &self.picture_pipelines {
                    Some(pictures) if with_pictures => pictures,
                    _ => &self.plain_pipelines,
                },
            };
            // (Each mesh is drawn with the pipelines that suit it, in the order the meshes have all the same: where two faces meet at the same depth, which is drawn first
            // says which is seen.)
            let mut bound = None;
            let mut bind = |pass: &mut wgpu::RenderPass<'_>, detailed: bool, cuts_holes: bool| {
                if bound != Some((detailed, cuts_holes)) {
                    bound = Some((detailed, cuts_holes));
                    let (whole_pipeline, detailed_pipeline) = pipelines.of(cuts_holes);
                    pass.set_pipeline(if detailed {
                        detailed_pipeline
                    } else {
                        whole_pipeline
                    });
                }
            };
            // (Only the faces of a brick that can look at the camera: the others are quads the rasteriser would throw away, after the vertex shader had run on all four of their
            // corners. The avatars and boxes are few and are drawn whole.)
            for &index in &visible {
                let brick = self.mesh(drawables[index].mesh);
                let Some(quads) = &brick.quads else {
                    continue;
                };
                bind(&mut pass, false, brick.cuts_holes);
                pass.set_bind_group(1, &self.placements.bind_group, &[placement_offset(index)]);
                pass.set_vertex_buffer(0, quads.slice(..));
                looking_away_skipped += draw_quads_facing(
                    &mut pass,
                    &brick.quad_faces,
                    seen_from(skip_faces_looking_away, along, &drawables[index].placement),
                );
            }
            // The bricks that have blocks that do not fill their cells, with the other pipeline.
            for &index in &visible {
                let brick = self.mesh(drawables[index].mesh);
                let Some(detailed) = &brick.detailed else {
                    continue;
                };
                bind(&mut pass, true, brick.cuts_holes);
                pass.set_bind_group(1, &self.placements.bind_group, &[placement_offset(index)]);
                pass.set_vertex_buffer(0, detailed.slice(..));
                looking_away_skipped += draw_quads_facing(
                    &mut pass,
                    &brick.detailed_faces,
                    seen_from(skip_faces_looking_away, along, &drawables[index].placement),
                );
            }
            for &index in &visible_avatars {
                let mesh = self.mesh(drawables[index].mesh);
                let Some(quads) = &mesh.quads else {
                    continue;
                };
                bind(&mut pass, false, mesh.cuts_holes);
                pass.set_bind_group(1, &self.placements.bind_group, &[placement_offset(index)]);
                pass.set_vertex_buffer(0, quads.slice(..));
                pass.draw_indexed(0..6, 0, 0..mesh.quad_count);
            }
            // Boxes: the faces that fill a cell, then the ones that do not (a box is all of the second kind unless
            // it is a whole voxel).
            for &index in &visible_boxes {
                let mesh = self.mesh(drawables[index].mesh);
                let Some(quads) = &mesh.quads else {
                    continue;
                };
                bind(&mut pass, false, mesh.cuts_holes);
                pass.set_bind_group(1, &self.placements.bind_group, &[placement_offset(index)]);
                pass.set_vertex_buffer(0, quads.slice(..));
                pass.draw_indexed(0..6, 0, 0..mesh.quad_count);
            }
            for &index in &visible_boxes {
                let mesh = self.mesh(drawables[index].mesh);
                let Some(detailed) = &mesh.detailed else {
                    continue;
                };
                bind(&mut pass, true, mesh.cuts_holes);
                pass.set_bind_group(1, &self.placements.bind_group, &[placement_offset(index)]);
                pass.set_vertex_buffer(0, detailed.slice(..));
                pass.draw_indexed(0..6, 0, 0..mesh.detailed_count);
            }
            // The sky last, over the pixels nothing was drawn at (the depth is still the clear value, 0): what is drawn is a few of the pixels, where drawing it first was all of them.
            if !self.atmosphere.heavens.is_empty() {
                pass.set_bind_group(0, &self.frame_bind_group, &[]);
                pass.set_pipeline(&self.sky_pipeline);
                pass.draw(0..3, 0..1);
            }
            if self.crosshair_enabled {
                self.crosshair.draw(&mut pass);
            }
            self.overlay.draw(&mut pass);
        }
        statistics.quads_looking_away_skipped = looking_away_skipped;
        self.queue.submit([encoder.finish()]);
        statistics
    }

    /// Renders to an internal texture without reading it back. For timing: call
    /// [`VoxelRenderer::wait_for_gpu`] afterwards to include the GPU's work.
    pub fn render_offscreen(
        &mut self,
        camera: &Camera,
        width: u32,
        height: u32,
    ) -> RenderStatistics {
        let size = (width, height);
        if self
            .offscreen
            .as_ref()
            .is_none_or(|target| target.size != size)
        {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("offscreen colour"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.color_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.offscreen = Some(SizedTarget {
                size,
                texture,
                view,
            });
        }
        let view = self.offscreen.as_ref().expect("just created").view.clone();
        self.render(&view, size, camera)
    }

    /// Renders to an internal texture and returns tightly packed RGBA bytes (sRGB encoded), the
    /// way an image file stores them.
    pub fn render_to_rgba(
        &mut self,
        camera: &Camera,
        width: u32,
        height: u32,
    ) -> (Vec<u8>, RenderStatistics) {
        let statistics = self.render_offscreen(camera, width, height);

        let padded_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback"),
            });
        encoder.copy_texture_to_buffer(
            self.offscreen
                .as_ref()
                .expect("just created")
                .texture
                .as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                sender
                    .send(result)
                    .expect("receiver outlives the map callback");
            });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device finishes the readback");
        receiver
            .recv()
            .expect("the map callback runs")
            .expect("mapping the readback buffer succeeds");

        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .expect("the readback buffer is mapped");
        let swap_red_and_blue = matches!(self.color_format, wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height as usize {
            let start = row * padded_row as usize;
            for texel in mapped[start..start + (width * 4) as usize]
                .as_chunks::<4>()
                .0
            {
                if swap_red_and_blue {
                    pixels.extend_from_slice(&[texel[2], texel[1], texel[0], texel[3]]);
                } else {
                    pixels.extend_from_slice(texel);
                }
            }
        }
        drop(mapped);
        readback.unmap();
        (pixels, statistics)
    }

    /// Blocks until everything submitted so far has finished on the GPU. For timing.
    pub fn wait_for_gpu(&self) {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device finishes its work");
    }

    fn ensure_depth_target(&mut self, size: (u32, u32)) {
        if self
            .depth
            .as_ref()
            .is_some_and(|target| target.size == size)
        {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.depth = Some(SizedTarget {
            size,
            texture,
            view,
        });
    }

    fn write_placements(&mut self, placements: &[Placement]) {
        if placements.len() > self.placements.capacity {
            let capacity = placements.len().next_power_of_two();
            self.placements = Self::create_placement_buffer(
                &self.device,
                &self.placement_layout,
                self.placement_stride,
                capacity,
            );
        }
        let stride = self.placement_stride as usize;
        // (What is between two placements is never read, so it need not be cleared again.)
        let bytes = &mut self.placement_bytes;
        bytes.resize(placements.len() * stride, 0);
        for (index, placement) in placements.iter().enumerate() {
            let rotation = placement.rotation;
            // The matrix by columns, each padded to four floats.
            let words: [f32; 16] = [
                placement.offset.x,
                placement.offset.y,
                placement.offset.z,
                placement.scale,
                rotation[0][0],
                rotation[1][0],
                rotation[2][0],
                0.0,
                rotation[0][1],
                rotation[1][1],
                rotation[2][1],
                0.0,
                rotation[0][2],
                rotation[1][2],
                rotation[2][2],
                0.0,
            ];
            let start = index * stride;
            bytes[start..start + 64].copy_from_slice(bytemuck::cast_slice(&words));
            bytes[start + 64..start + PLACEMENT_SIZE as usize]
                .copy_from_slice(bytemuck::cast_slice(&[placement.volume, 0u32, 0, 0]));
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&self.placements.buffer, 0, bytes);
        }
    }

    fn write_frame_uniform(
        &self,
        view_projection: glam::Mat4,
        pixel_angle: f32,
        sky_rays: glam::Mat4,
        camera: WorldPosition,
        shadows: Option<&ShadowPlan>,
    ) {
        let [fog_red, fog_green, fog_blue] = srgb_to_linear_color(self.atmosphere.sky_color);
        let sun = Vec3::from_array(self.atmosphere.sun_direction).normalize_or(Vec3::Y);
        let side = self
            .atmosphere
            .side_direction
            .map_or(sun, |side| Vec3::from_array(side).normalize_or(Vec3::Y));
        let (balls, flat_ground) = balls_and_ground(&self.sun_occluders, camera);
        let mut sun_balls = [[0.0; 4]; MAXIMUM_SUN_BALLS];
        for (slot, ball) in sun_balls.iter_mut().zip(&balls) {
            *slot = [ball.centre.x, ball.centre.y, ball.centre.z, ball.radius];
        }
        let cascade_uniform = |planned: &PlannedCascade| CascadeUniform {
            matrix: planned
                .cascade
                .matrix_after_moving(&planned.basis, planned.moved)
                .to_cols_array_2d(),
            limits: [
                planned.cascade.reach,
                planned.cascade.texel,
                planned.cascade.range,
                planned.cascade.half_width,
            ],
        };
        let uniform = FrameUniform {
            view_projection: view_projection.to_cols_array_2d(),
            fog_color: [fog_red, fog_green, fog_blue, 1.0],
            fog_range: [
                self.atmosphere.fog_start,
                self.atmosphere.fog_end,
                f32::from(self.atmosphere.ambient_light) / 255.0,
                0.0,
            ],
            sun_direction: [sun.x, sun.y, sun.z, 0.0],
            side_direction: [side.x, side.y, side.z, 0.0],
            sun_light: [
                f32::from(self.atmosphere.sun_light) / 255.0,
                f32::from(self.atmosphere.sky_light) / 255.0,
                if flat_ground { 1.0 } else { 0.0 },
                balls.len() as f32,
            ],
            sun_balls,
            shadow: [
                shadows.map_or(0.0, |plan| plan.cascades.len() as f32),
                f32::from(self.atmosphere.sky_light_in_shadow) / 255.0,
                f32::from(self.atmosphere.sky_light_under_cover) / 255.0,
                shadows.map_or(0.0, |plan| plan.sky.len() as f32),
            ],
            cascades: std::array::from_fn(|index| {
                shadows
                    .and_then(|plan| plan.cascades.get(index))
                    .filter(|planned| planned.used)
                    .map_or_else(Zeroable::zeroed, cascade_uniform)
            }),
            sky_cascades: std::array::from_fn(|index| {
                shadows
                    .and_then(|plan| plan.sky.get(index))
                    .filter(|planned| planned.used)
                    .map_or_else(Zeroable::zeroed, cascade_uniform)
            }),
            sky_rays: sky_rays.to_cols_array_2d(),
            star_frame: self
                .atmosphere
                .heavens
                .star_frame
                .map(|[x, y, z]| [x, y, z, 0.0]),
            sun_disc: {
                let [red, green, blue] = self.atmosphere.heavens.sun_color;
                [red, green, blue, SUN_DISC_RADIUS]
            },
            heavens: [
                self.atmosphere.heavens.star_light,
                self.atmosphere.heavens.sun_glow,
                pixel_angle,
                f32::from(self.atmosphere.night_light) / 255.0,
            ],
            avatars: AVATAR_COLORS.map(|color| {
                let [red, green, blue] = srgb_to_linear_color(color);
                [red, green, blue, 1.0]
            }),
            pictures: if self.picture_distance > 0.0 {
                [
                    self.picture_distance,
                    self.picture_distance * (1.0 + PICTURE_FADE_SHARE),
                    f32::from(self.pixelated_shadows),
                    0.0,
                ]
            } else {
                [0.0; 4]
            },
            shade: [self.corner_shade, 0.0, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&uniform));
        // The copies the shadow passes use: the same, with the cascade's matrix where the camera's is.
        if let Some(plan) = shadows {
            let sun_maps = plan
                .cascades
                .iter()
                .enumerate()
                .map(|(index, planned)| (MapKind::Sun.first_layer() + index, planned));
            let sky_maps = plan
                .sky
                .iter()
                .enumerate()
                .map(|(index, planned)| (MapKind::Sky.first_layer() + index, planned));
            for (layer, planned) in sun_maps.chain(sky_maps) {
                if !planned.drawn {
                    continue;
                }
                let copy = FrameUniform {
                    view_projection: planned.cascade.matrix(&planned.basis).to_cols_array_2d(),
                    ..uniform
                };
                self.queue.write_buffer(
                    &self.frame_buffer,
                    (layer as u64 + 1) * self.frame_stride,
                    bytemuck::bytes_of(&copy),
                );
            }
        }
    }
}

/// The voxel shader: `voxel.wgsl` and, for what a face looks like where it may have a picture, either `pictures_on.wgsl` (the pictures are read from their textures) or
/// `pictures_off.wgsl` (they are not, and the shader uses no texture at all); and for the voxels that block the sun, `volume_table.wgsl` (in the buffers of the third bind group: for
/// the shade of the corners of faces) with either `contact_on.wgsl` (the sun's ray is walked through them) or `contact_none.wgsl` (it is not), or `contact_off.wgsl` alone (there are
/// no voxels, and the shader uses no buffer for them).
/// How much of the walk of the sun's ray the fragment shader has: none, or the walk through voxels that block the sun whole, with, as each is wanted, the walk through the eighths
/// of those that block it in part, and the walk through the windows of other grids than the face's own. Each is code the shader is slower for, even where it has nothing to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SunWalk {
    /// The shader has no voxels that block the sun: no walk, and no shade of the corners of a face.
    None,
    /// The shader has the voxels, for the shade of the corners of a face, and no walk of the sun's ray (there are no shadows to correct).
    Shade,
    Voxels {
        shapes: bool,
        other_windows: bool,
        entities: bool,
    },
}

/// The text of the voxel shader of this kind, with the shading's lighting (the shader pack's `pack_shade`: [`crate::shader_pack::DEFAULT_LIGHTING`] or a pack's) after all the
/// rest, so that the lines of a pack's errors are the lines of the pack's file plus the length of what comes before (the source with an empty lighting). The constants of the
/// settings (`crate::shader_settings`) come right after the engine's own shader, which the rest read them in.
pub(crate) fn voxel_source(with_pictures: bool, walk: SunWalk, shading: &Shading) -> String {
    let texts = shading.engine_texts();
    let pictures = if with_pictures {
        // (Both read the picture where `parallax_shift` says; the one with no prisms says nowhere else than where the face is.)
        match shading.relief() {
            Relief::Flat => format!(
                "{}
{}",
                texts.pictures_on, texts.relief_flat
            ),
            Relief::Prisms => format!(
                "{}
{}
{}",
                texts.pictures_on, texts.relief_ray, texts.relief_prisms
            ),
            Relief::ParallaxOcclusion => format!(
                "{}
{}
{}",
                texts.pictures_on, texts.relief_ray, texts.relief_parallax_occlusion
            ),
        }
    } else {
        texts.pictures_off.clone()
    };
    let (contact, shapes, windows, entities) = match walk {
        SunWalk::None => (texts.contact_off.clone(), "", "", ""),
        SunWalk::Shade => (
            format!(
                "{}
{}",
                texts.volume_table, texts.contact_none
            ),
            "",
            "",
            "",
        ),
        SunWalk::Voxels {
            shapes,
            other_windows,
            entities,
        } => (
            format!(
                "{}
{}",
                texts.volume_table, texts.contact_on
            ),
            if shapes {
                texts.shapes_on.as_str()
            } else {
                texts.shapes_off.as_str()
            },
            if other_windows {
                texts.windows_on.as_str()
            } else {
                texts.windows_off.as_str()
            },
            if entities {
                texts.entities_on.as_str()
            } else {
                texts.entities_off.as_str()
            },
        ),
    };
    format!(
        "{}
{}
{pictures}
{contact}
{shapes}
{windows}
{entities}
{}",
        texts.voxel,
        shading.settings.prelude(),
        shading.lighting
    )
}

/// The pipeline that draws the sky (the stars and the sun) over the whole picture, before the terrain, from the sky's entry points of `shader`. The shader says the settings the
/// sky is lifted by, so it is made again with the rest when a setting changes.
fn sky_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sky pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("sky_vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("sky_fragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        // (Drawn after the terrain, where the depth is still the clear value: depth is reversed and the sky is at the far plane, 0, so the sky is at depth 0 and the terrain
        // hides it everywhere it is. It writes no depth.)
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Equal),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn voxel_shader(
    device: &wgpu::Device,
    with_pictures: bool,
    walk: SunWalk,
    shading: &Shading,
) -> wgpu::ShaderModule {
    let label = format!(
        "voxel shader{}{}{}{}{}",
        match (with_pictures, shading.relief()) {
            (false, _) => "",
            (true, Relief::Flat) => " with pictures",
            (true, Relief::Prisms) => " with pictures and prisms",
            (true, Relief::ParallaxOcclusion) => " with pictures and parallax occlusion",
        },
        match walk {
            SunWalk::None => "",
            SunWalk::Shade => " and the shade of faces",
            SunWalk::Voxels { .. } => " and the sun's ray",
        },
        match walk {
            SunWalk::Voxels { shapes: true, .. } => " through shapes",
            _ => "",
        },
        match walk {
            SunWalk::Voxels {
                other_windows: true,
                ..
            } => " and other grids",
            _ => "",
        },
        match walk {
            SunWalk::Voxels { entities: true, .. } => " and entities",
            _ => "",
        }
    );
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(&label),
        source: wgpu::ShaderSource::Wgsl(voxel_source(with_pictures, walk, shading).into()),
    })
}

/// The statement of `voxel.wgsl` that leaves out the pixels of holes, as it is written there.
const HOLE_STATEMENT: &str = "discard; // (Left out of the shader of the meshes with no holes.)";

/// The pipelines of one kind of voxel shader, for whole-cell quads and for detailed ones. A shader that can leave a pixel out keeps a GPU from rejecting what is hidden
/// before it shades it, so meshes with no block that cuts holes are drawn with one that cannot: in a world with leaves and glass among its blocks, 27 percent of a frame
/// on an integrated AMD GPU. A shader that reads no picture cuts no holes (its albedo has no alpha), and has only the pipelines that cannot.
#[derive(Debug)]
pub(crate) struct VoxelPipelines {
    solid: (wgpu::RenderPipeline, wgpu::RenderPipeline),
    holes: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

impl VoxelPipelines {
    /// The pipelines of the kind of shader `with_pictures` and `walk` say, with `shading`; `shader` is its module as [`voxel_shader`] makes it.
    pub(crate) fn new(
        device: &wgpu::Device,
        pipeline_layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        color_format: wgpu::TextureFormat,
        with_pictures: bool,
        walk: SunWalk,
        shading: &Shading,
    ) -> Self {
        // (The same text but for the one statement, and not a line of it moves: a shader pack's errors are told by their lines.)
        let source = voxel_source(with_pictures, walk, shading).replacen(HOLE_STATEMENT, "", 1);
        let without_holes = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel shader without holes"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        Self {
            solid: voxel_pipelines(device, pipeline_layout, &without_holes, color_format),
            holes: with_pictures
                .then(|| voxel_pipelines(device, pipeline_layout, shader, color_format)),
        }
    }

    /// The pipelines (whole-cell, detailed) that draw a mesh with a block that cuts holes, or one with none.
    pub(crate) fn of(&self, cuts_holes: bool) -> &(wgpu::RenderPipeline, wgpu::RenderPipeline) {
        match &self.holes {
            Some(holes) if cuts_holes => holes,
            _ => &self.solid,
        }
    }
}

/// The shadow pipelines of one kind of map in a world with blocks that cut holes: for the meshes with holes, and for those with none.
struct CutoutShadows {
    holes: ShadowPipelines,
    solid: ShadowPipelines,
}

/// The pipeline for the bricks' whole-cell quads and the one for their detailed ones, made with `shader`.
fn voxel_pipelines(
    device: &wgpu::Device,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    color_format: wgpu::TextureFormat,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let make_pipeline =
        |label: &str, entry_point: &str, vertex_buffer: wgpu::VertexBufferLayout<'_>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_buffer)],
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fragment_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
    let whole = make_pipeline(
        "voxel pipeline",
        "vertex_main",
        wgpu::VertexBufferLayout {
            array_stride: size_of::<PackedQuad>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Uint32, 1 => Uint32],
        },
    );
    let detailed = make_pipeline(
        "detailed voxel pipeline",
        "vertex_detailed",
        wgpu::VertexBufferLayout {
            array_stride: size_of::<PackedDetailedQuad>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Uint32, 1 => Uint32, 2 => Uint32, 3 => Uint32],
        },
    );
    (whole, detailed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_box_an_orthographic_camera_sees_is_as_wide_and_high_as_its_picture_and_as_deep_as_the_things_seen_within_its_planes()
     {
        let mut camera = Camera::new(WorldPosition::new(
            voxel_space::BrickCoordinate::new(0, 0, 0),
            [0.0; 3],
        ));
        let spheres = [
            (Vec3::new(5.0, 0.0, -100.0), 10.0),
            (Vec3::new(-9.0, 3.0, -300.0), 20.0),
        ];
        assert_eq!(
            box_seen(&camera, 2.0, spheres.into_iter()),
            None,
            "perspective"
        );
        camera.projection = Projection::Orthographic {
            height: 100.0,
            depth: 1_000.0,
        };
        // (The camera looks along -z: right is x, up is y.) 200 wide, 100 high, from 90 to 320 ahead.
        let corners = box_seen(&camera, 2.0, spheres.into_iter()).unwrap();
        for corner in corners {
            assert!((corner.x.abs() - 100.0).abs() < 1e-3, "{corner}");
            assert!((corner.y.abs() - 50.0).abs() < 1e-3, "{corner}");
            assert!(
                (corner.z + 90.0).abs() < 1e-3 || (corner.z + 320.0).abs() < 1e-3,
                "{corner}"
            );
        }
        // All eight corners, each once.
        for (index, corner) in corners.iter().enumerate() {
            assert!(corners[index + 1..].iter().all(|other| other != corner));
        }
        // Things behind the near plane or past the far one do not stretch the box beyond them.
        let wild = [
            (Vec3::new(0.0, 0.0, 500.0), 10.0),
            (Vec3::new(0.0, 0.0, -9_000.0), 10.0),
        ];
        for corner in box_seen(&camera, 1.0, wild.into_iter()).unwrap() {
            let ahead = -corner.z;
            assert!(
                (ahead - camera.near_plane).abs() < 1e-3
                    || (ahead - camera.near_plane - 1_000.0).abs() < 1e-2,
                "{corner}"
            );
        }
    }

    #[test]
    fn the_scale_of_a_cell_is_two_to_its_level_exactly_at_every_level_there_is() {
        let mut expected = 1.0f32;
        for level in 0..=116u8 {
            assert_eq!(cell_scale(level), expected, "level {level}");
            expected *= 2.0;
        }
        assert!(cell_scale(116).is_finite());
        // (The node is 32 cells wide, and a sphere round it a little more than that: still an `f32`.)
        assert!((cell_scale(116) * 32.0 * 2.0).is_finite());
    }

    #[test]
    fn the_sphere_of_a_node_is_that_of_a_brick_times_its_scale_from_its_corner() {
        let corner = Vec3::new(5.0, -7.0, 100.0);
        let (middle, radius) = node_sphere(corner, 1.0);
        assert_eq!((middle, radius), (corner + Vec3::splat(16.0), 27.72));
        let (middle, radius) = node_sphere(corner, 8.0);
        assert_eq!((middle, radius), (corner + Vec3::splat(128.0), 27.72 * 8.0));
        // The sphere holds the node: the far corner of the cube (32 * scale along each axis) is inside it.
        let far = corner + Vec3::splat(32.0 * 8.0);
        assert!((far - middle).length() <= radius);
    }

    use super::*;

    #[test]
    fn the_starts_of_the_faces_count_what_comes_before_each_and_the_total_after_the_last() {
        assert_eq!(face_starts([].into_iter()), [0; 7]);
        assert_eq!(
            face_starts([0, 0, 2, 5, 5, 5].into_iter()),
            [0, 2, 2, 3, 3, 3, 6]
        );
        assert_eq!(face_starts([1].into_iter()), [0, 0, 1, 1, 1, 1, 1]);
    }

    #[test]
    fn the_quads_of_a_face_are_drawn_nearest_first_for_whoever_sees_it_and_keep_their_order_within_a_plane()
     {
        use voxel_meshing::{DetailedQuad, Quad};
        use voxel_space::FaceDirection;
        // Quads on every face, in planes all along the brick, mixed on purpose; each is told apart by its material, which counts up in the mesh.
        let at = |number: u32, factor: u32, edge: u32| (number * factor % edge) as u8;
        let quads: Vec<PackedQuad> = (0..960)
            .map(|number| {
                Quad {
                    origin: [at(number, 13, 32), at(number, 17, 32), at(number, 19, 32)],
                    width: 1,
                    height: 1,
                    face: FaceDirection::ALL[(number * 7 % 6) as usize],
                    material: number,
                    light: 0,
                }
                .pack()
            })
            .collect();
        let detailed: Vec<PackedDetailedQuad> = (0..600)
            .map(|number| {
                let eighths = |factor: u32| (number * factor % 257) as u16;
                DetailedQuad {
                    origin: [eighths(13), eighths(31), eighths(47)],
                    width: 1,
                    height: 1,
                    face: FaceDirection::ALL[(number * 7 % 6) as usize],
                    material: number,
                    light: 0,
                }
                .pack()
            })
            .collect();
        // What each drawn quad is: its face, where its plane is along the face's axis, and its place in the mesh.
        let drawn_whole = quads_in_drawn_order(&quads).into_iter().map(|quad| {
            let quad = quad.unpack();
            (
                quad.face,
                u32::from(quad.origin[quad.face.axis()]),
                quad.material,
            )
        });
        let drawn_detailed = detailed_in_drawn_order(&detailed).into_iter().map(|quad| {
            let quad = quad.unpack();
            (
                quad.face,
                u32::from(quad.origin[quad.face.axis()]),
                quad.material,
            )
        });
        for (drawn, count) in [
            (drawn_whole.collect::<Vec<_>>(), 960),
            (drawn_detailed.collect::<Vec<_>>(), 600),
        ] {
            let mut places: Vec<u32> = drawn.iter().map(|&(.., place)| place).collect();
            places.sort_unstable();
            assert_eq!(places, (0..count).collect::<Vec<_>>(), "every quad once");
            for pair in drawn.windows(2) {
                let ((face, plane, place), (next_face, next_plane, next_place)) =
                    (pair[0], pair[1]);
                assert!(face.index() <= next_face.index(), "grouped by face");
                if face != next_face {
                    continue;
                }
                // A positive face is seen from past its plane along the axis, so the farther along is the nearer; a negative one the other way.
                if face.is_positive() {
                    assert!(plane >= next_plane, "{face:?}: {plane} before {next_plane}");
                } else {
                    assert!(plane <= next_plane, "{face:?}: {plane} before {next_plane}");
                }
                if plane == next_plane {
                    assert!(
                        place < next_place,
                        "{face:?}: the order within a plane is the mesh's"
                    );
                }
            }
        }
    }

    #[test]
    fn only_the_faces_that_look_away_from_the_sun_are_drawn_into_a_shadow_map_and_a_turn_turns_them()
     {
        // Faces in the order -x, +x, -y, +y, -z, +z, with 1, 2, 3, 4, 5 and 6 quads on them.
        let starts = [0, 1, 3, 6, 10, 15, 21];
        let drawn =
            |rotation: &[[f32; 3]; 3], sun: Vec3| GpuBrick::back_faces(&starts, rotation, sun);
        // A sun straight up: the faces that look down are the backs, and the sides are edge on and not drawn.
        assert_eq!(drawn(&NO_TURN, Vec3::Y), vec![3..6]);
        // A sun over +x and +y (and +z a little): the backs are -x, -y and -z.
        assert_eq!(
            drawn(&NO_TURN, Vec3::new(0.6, 0.8, 0.1)),
            vec![0..1, 3..6, 10..15]
        );
        // A sun over -x and +y: the backs are +x and -y, which are neighbours and make one range.
        assert_eq!(drawn(&NO_TURN, Vec3::new(-0.6, 0.8, 0.0)), vec![1..6]);
        // A brick turned half way round the y axis: its +x face looks to -x and its +z face to -z, so for the first sun the backs are the brick's +x, -y and +z.
        let half_turn = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        assert_eq!(
            drawn(&half_turn, Vec3::new(0.6, 0.8, 0.1)),
            vec![1..6, 15..21]
        );
        // No quads on a face: no range.
        assert_eq!(
            GpuBrick::back_faces(&[0, 0, 0, 0, 5, 5, 5], &NO_TURN, Vec3::Y),
            vec![]
        );
    }

    #[test]
    fn only_the_faces_that_look_toward_the_sky_are_drawn_into_a_sky_map_and_a_turn_turns_them() {
        // The same faces as above. A sky map keeps the highest thing over each column: the faces that look up, and not the ones that look down or sideways.
        let starts = [0, 1, 3, 6, 10, 15, 21];
        let drawn =
            |rotation: &[[f32; 3]; 3], up: Vec3| GpuBrick::front_faces(&starts, rotation, up);
        assert_eq!(drawn(&NO_TURN, Vec3::Y), vec![6..10]);
        // Up tilted over +x and +z: the fronts are +x, +y and +z.
        assert_eq!(
            drawn(&NO_TURN, Vec3::new(0.6, 0.8, 0.1)),
            vec![1..3, 6..10, 15..21]
        );
        // A brick turned half way round the y axis: the fronts are its -x (which looks to +x), +y and -z (which looks to +z), and the last two are neighbours.
        let half_turn = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        assert_eq!(
            drawn(&half_turn, Vec3::new(0.6, 0.8, 0.1)),
            vec![0..1, 6..15]
        );
        // Five quads, all on the +y face: a front of the sky looking up, and not of one looking down; no quads on the faces that do look at it: no range.
        let on_top = [0, 0, 0, 0, 5, 5, 5];
        assert_eq!(
            GpuBrick::front_faces(&on_top, &NO_TURN, Vec3::Y),
            vec![0..5]
        );
        assert_eq!(GpuBrick::front_faces(&on_top, &NO_TURN, -Vec3::Y), vec![]);
        assert_eq!(GpuBrick::front_faces(&on_top, &NO_TURN, Vec3::X), vec![]);
        // Every face that has quads and is not edge on is a front or a back: a sun map and a sky map from the same direction draw the faces that are left of each other.
        let toward = Vec3::new(0.6, 0.8, 0.1);
        let (fronts, backs) = (
            GpuBrick::front_faces(&starts, &NO_TURN, toward),
            GpuBrick::back_faces(&starts, &NO_TURN, toward),
        );
        let quads =
            |ranges: &[std::ops::Range<u32>]| ranges.iter().map(|range| range.len()).sum::<usize>();
        assert_eq!(quads(&fronts) + quads(&backs), 21);
    }

    /// The ranges of quads `each_range_facing_camera` hands out, for a camera at this place in the cells of the brick.
    fn facing(faces: &[u32; 7], camera: Vec3) -> Vec<std::ops::Range<u32>> {
        let mut ranges = Vec::new();
        GpuBrick::each_range_facing_camera(faces, camera, |range| ranges.push(range));
        ranges
    }

    #[test]
    fn only_the_faces_that_can_look_at_the_camera_are_drawn_and_which_depends_on_which_side_of_the_brick_it_is()
     {
        // Faces in the order -x, +x, -y, +y, -z, +z, with 1, 2, 3, 4, 5 and 6 quads on them.
        let starts = [0, 1, 3, 6, 10, 15, 21];
        // In the middle of the brick every face has a place from which it looks at the camera.
        assert_eq!(facing(&starts, Vec3::splat(16.0)), vec![0..21]);
        // Far off along +x: the -x face looks away from every place in the brick; the others (the sides of the brick are seen from there too) can look at it.
        assert_eq!(facing(&starts, Vec3::new(100.0, 16.0, 16.0)), vec![1..21]);
        assert_eq!(
            facing(&starts, Vec3::new(-100.0, 16.0, 16.0)),
            vec![0..1, 3..21]
        );
        // Over a corner, out along +x, +y and +z: the three faces that look that way, and no other.
        assert_eq!(
            facing(&starts, Vec3::splat(100.0)),
            vec![1..3, 6..10, 15..21]
        );
        // Under the opposite corner: -x, -y and -z, which are as far apart as faces get (three ranges is the most there can be).
        assert_eq!(facing(&starts, Vec3::splat(-5.0)), vec![0..1, 3..6, 10..15]);
        // A face with no quads is no range, and the ranges either side of it are one: here +x, +y and +z have none, and -x, -y and -z touch.
        assert_eq!(
            facing(&[0, 1, 1, 3, 3, 5, 5], Vec3::new(-5.0, 16.0, 16.0)),
            vec![0..5]
        );
        // Below the brick the +y face (6..10) is dropped and the faces either side of it stay two ranges.
        assert_eq!(
            facing(&starts, Vec3::new(16.0, -5.0, 16.0)),
            vec![0..6, 10..21]
        );
        assert_eq!(facing(&[0; 7], Vec3::splat(16.0)), vec![]);
    }

    #[test]
    fn a_face_is_kept_up_to_the_edge_of_the_brick_and_dropped_just_past_it() {
        let starts = [0, 1, 3, 6, 10, 15, 21];
        let side = |x: f32| facing(&starts, Vec3::new(x, 16.0, 16.0));
        // A face on the +x side is seen from places beyond the lowest plane a quad of it can be on (x = 0), and a -x face from places short of x = 32.
        assert_eq!(side(-0.01), vec![0..1, 3..21]);
        assert_eq!(side(0.01), vec![0..21]);
        assert_eq!(side(31.99), vec![0..21]);
        assert_eq!(side(32.01), vec![1..21]);
        // On the plane itself the face is edge on, and it is kept: the rounding of a turned brick's place must never be what drops a face that shows.
        assert_eq!(side(0.0), vec![0..21]);
        assert_eq!(side(32.0), vec![0..21]);
    }

    /// A turn by this unit quaternion, as the matrix a placement holds (`rotation[row][column]`).
    fn turn_of(quaternion: glam::Quat) -> [[f32; 3]; 3] {
        let columns = glam::Mat3::from_quat(quaternion).to_cols_array_2d();
        std::array::from_fn(|row| std::array::from_fn(|column| columns[column][row]))
    }

    /// The placement of a brick of cells `scale` voxels wide, turned by `rotation`, for a camera at `camera` in its cells: the corner is where the turn and the camera put it.
    fn placement_seen_from(camera: Vec3, scale: f32, rotation: [[f32; 3]; 3]) -> Placement {
        let in_voxels = camera * scale;
        let offset = -Vec3::new(
            rotation[0][0] * in_voxels.x
                + rotation[0][1] * in_voxels.y
                + rotation[0][2] * in_voxels.z,
            rotation[1][0] * in_voxels.x
                + rotation[1][1] * in_voxels.y
                + rotation[1][2] * in_voxels.z,
            rotation[2][0] * in_voxels.x
                + rotation[2][1] * in_voxels.y
                + rotation[2][2] * in_voxels.z,
        );
        Placement {
            offset,
            scale,
            rotation,
            volume: 0,
        }
    }

    #[test]
    fn the_camera_is_found_in_the_cells_of_a_brick_that_is_turned_and_scaled() {
        let half_turn = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        // A brick at 10, 20, 30 from the camera, not turned: the camera is at -10, -20, -30 from its corner. Four voxels to a cell: a quarter of that in cells.
        let placement = Placement {
            offset: Vec3::new(10.0, 20.0, 30.0),
            scale: 4.0,
            rotation: NO_TURN,
            volume: 0,
        };
        assert_eq!(placement.camera_in_cells(), Vec3::new(-2.5, -5.0, -7.5));
        // Turned half way round the y axis, the brick's +x and +z run the other way in the world.
        let placement = Placement {
            rotation: half_turn,
            ..placement
        };
        assert_eq!(placement.camera_in_cells(), Vec3::new(2.5, -5.0, 7.5));
        // A tumble about the diagonal (the ship's x onto the world's y, y onto z, z onto x): found where the placement was made from.
        let tumble = turn_of(glam::Quat::from_xyzw(0.5, 0.5, 0.5, 0.5));
        let camera = Vec3::new(3.0, 5.0, 7.0);
        let found = placement_seen_from(camera, 2.0, tumble).camera_in_cells();
        assert!((found - camera).abs().max_element() < 1e-5, "{found}");
    }

    /// How far the camera (at the origin) is in front of the plane a quad of `face` is on at `plane` cells along its axis, in cells: positive where a quad on it looks at the camera.
    /// Worked out in the world, from the turned and moved corners and normal, and not from the camera's place in the cells.
    fn in_front_of(placement: &Placement, face: usize, plane: f64) -> f64 {
        let (axis, sign) = (face / 2, if face % 2 == 1 { 1.0 } else { -1.0 });
        let mut point = [16.0f64; 3];
        point[axis] = plane;
        let mut toward_camera = 0.0;
        for row in 0..3 {
            let world: f64 = (0..3)
                .map(|column| f64::from(placement.rotation[row][column]) * point[column])
                .sum::<f64>()
                * f64::from(placement.scale)
                + f64::from(placement.offset[row]);
            let normal = f64::from(placement.rotation[row][axis]) * sign;
            toward_camera -= normal * world;
        }
        toward_camera / f64::from(placement.scale)
    }

    use proptest::prelude::*;

    proptest! {
        /// Whatever the turn, the width of a cell and the place of the camera (inside the brick, beside it, far off, on a plane of it), a face is drawn exactly when a quad on some
        /// plane of the brick would look at the camera, worked out in the world; and the ranges are in order, joined and at most three.
        #[test]
        fn the_faces_drawn_are_those_a_quad_somewhere_in_the_brick_would_show_to_the_camera(
            quaternion in (-1.0f32..1.0, -1.0f32..1.0, -1.0f32..1.0, -1.0f32..1.0)
                .prop_filter("a turn needs a direction", |(x, y, z, w)| x * x + y * y + z * z + w * w > 0.01),
            level in 0u8..7,
            places in proptest::array::uniform3(prop_oneof![
                -60.0f32..100.0,
                Just(0.0f32),
                Just(32.0f32),
                -3000.0f32..3000.0,
            ]),
            counts in proptest::array::uniform6(0u32..4),
        ) {
            let (x, y, z, w) = quaternion;
            let rotation = turn_of(glam::Quat::from_xyzw(x, y, z, w).normalize());
            let camera = Vec3::from(places);
            let placement = placement_seen_from(camera, cell_scale(level), rotation);
            let mut starts = [0u32; 7];
            for face in 0..6 {
                starts[face + 1] = starts[face] + counts[face];
            }
            let found = placement.camera_in_cells();
            let slack = facing_slack(found);
            let ranges = facing(&starts, found);
            let drawn_quads: Vec<u32> = ranges.iter().flat_map(|range| range.clone()).collect();
            let mut quads_of_faces_drawn = 0;
            for face in 0..6 {
                // The most in front of the camera any plane of the brick, at eighths of a cell, puts a quad of this face.
                let most = (0..=256)
                    .map(|step| in_front_of(&placement, face, f64::from(step) / 8.0))
                    .fold(f64::MIN, f64::max);
                let quads = starts[face]..starts[face + 1];
                if quads.is_empty() {
                    continue;
                }
                let in_ranges = quads.clone().filter(|quad| drawn_quads.contains(quad)).count();
                prop_assert!(in_ranges == 0 || in_ranges == quads.len(), "face {face} is drawn in part");
                quads_of_faces_drawn += in_ranges;
                // (Between "shows" and "is a rounding error behind" the face may go either way.)
                if most > 0.0 {
                    prop_assert!(in_ranges > 0, "face {face} shows ({most} cells in front) and is not drawn");
                }
                if most < -2.0 * f64::from(slack) {
                    prop_assert!(in_ranges == 0, "face {face} cannot show ({most} cells behind) and is drawn");
                }
            }
            prop_assert_eq!(quads_of_faces_drawn, drawn_quads.len(), "quads that are on no face are drawn");
            prop_assert!(ranges.len() <= 3);
            for pair in ranges.windows(2) {
                prop_assert!(pair[0].end < pair[1].start, "{ranges:?} are not in order and joined");
            }
        }
    }

    fn standing() -> Standing {
        Standing {
            holds: true,
            turned: 0.0,
            terrain_changed: false,
            things_changed: false,
            waited: 100,
        }
    }

    fn cost_of(quads: usize) -> impl FnOnce() -> usize {
        move || quads
    }

    #[test]
    fn a_map_that_is_wrong_or_missing_is_drawn_again_whatever_it_costs_and_one_that_is_right_is_not()
     {
        let nothing = || panic!("the cost is not asked for when it does not matter");
        assert!(draw_again(None, 6, 9_000_000, nothing));
        for wrong in [
            Standing {
                holds: false,
                ..standing()
            },
            Standing {
                turned: 10.0 * SUN_DRIFT * 1.01,
                ..standing()
            },
            Standing {
                turned: f32::INFINITY,
                ..standing()
            },
        ] {
            assert!(wrong.is_wrong());
            assert!(draw_again(Some(wrong), 6, 9_000_000, nothing), "{wrong:?}");
            assert!(draw_again(
                Some(Standing { waited: 0, ..wrong }),
                6,
                9_000_000,
                nothing
            ));
        }
        assert!(!standing().is_wrong());
        assert!(!draw_again(Some(standing()), 0, 0, nothing));
        // A sun that has turned a little, but not enough to matter, is no reason.
        assert!(!draw_again(
            Some(Standing {
                turned: SUN_DRIFT,
                ..standing()
            }),
            0,
            0,
            nothing
        ));
    }

    #[test]
    fn a_map_that_is_out_of_date_waits_for_its_time_and_for_room_and_the_first_in_a_frame_is_let_in()
     {
        let turned = Standing {
            turned: SUN_DRIFT * 1.5,
            ..standing()
        };
        // A sun that has turned: after a frame, if it is cheap.
        assert!(!draw_again(
            Some(Standing {
                waited: 0,
                ..turned
            }),
            0,
            0,
            cost_of(1)
        ));
        assert!(draw_again(
            Some(Standing {
                waited: 1,
                ..turned
            }),
            0,
            0,
            cost_of(1)
        ));
        // The cost is a number of budgets, and so of frames to wait: 4 million is three of 1.5 million.
        let costly = |waited| Standing { waited, ..turned };
        assert!(!draw_again(Some(costly(2)), 0, 0, cost_of(4_000_000)));
        assert!(draw_again(Some(costly(3)), 0, 0, cost_of(4_000_000)));
        // The first map of a frame is let in over the budget; one after it is not, unless it fits.
        assert!(draw_again(Some(costly(9)), 0, 0, cost_of(7_000_000)));
        assert!(!draw_again(Some(costly(9)), 0, 1, cost_of(7_000_000)));
        assert!(draw_again(Some(costly(9)), 0, 1_000_000, cost_of(400_000)));
        assert!(!draw_again(Some(costly(9)), 0, 1_000_000, cost_of(600_000)));
        // Terrain that has changed waits for its cascade's time: none for the finest three, then 2, 4, 8 frames.
        let changed = |waited| Standing {
            terrain_changed: true,
            waited,
            ..standing()
        };
        for (index, wait) in [(0, 1), (1, 1), (2, 1), (3, 2), (4, 4), (5, 8), (9, 128)] {
            assert!(
                !draw_again(Some(changed(wait - 1)), index, 0, cost_of(1)),
                "{index}"
            );
            assert!(
                draw_again(Some(changed(wait)), index, 0, cost_of(1)),
                "{index}"
            );
        }
        // Things that move are a reason in the same way, and so is each of the reasons alone.
        let things = Standing {
            things_changed: true,
            waited: 1,
            ..standing()
        };
        assert!(draw_again(Some(things), 0, 0, cost_of(1)));
        assert!(!draw_again(
            Some(Standing {
                waited: 0,
                ..things
            }),
            0,
            0,
            cost_of(1)
        ));
    }

    #[test]
    fn the_wait_of_terrain_that_changed_doubles_for_each_cascade_after_the_third() {
        let waits: Vec<u64> = (0..MAXIMUM_CASCADES).map(terrain_refresh_age).collect();
        assert_eq!(waits, [1, 1, 1, 2, 4, 8, 16, 32, 64, 128, 256]);
    }

    #[test]
    fn the_palette_the_shader_reads_is_linear_and_never_empty() {
        assert_eq!(linear_palette(&[], &[]), [[1.0, 0.0, 1.0, 1.0]]);
        let [black, middle, white] = linear_palette(&[[0.0; 3], [0.5; 3], [1.0; 3]], &[])[..]
        else {
            panic!("three colours");
        };
        assert_eq!(black, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(white, [1.0, 1.0, 1.0, 1.0]);
        // Half in sRGB is about a fifth in linear light.
        assert!((middle[0] - 0.2140).abs() < 0.001, "{middle:?}");
        assert_eq!(middle[0], middle[2]);
    }

    #[test]
    fn the_shader_and_the_rule_agree_on_how_soft_a_shadow_is_and_how_many_balls_there_are() {
        let shader = include_str!("voxel.wgsl");
        for declaration in [
            format!(
                "const SUN_DISC_SOFTNESS: f32 = {:?};",
                crate::sun::SUN_DISC_SOFTNESS
            ),
            format!(
                "const TWILIGHT_SOFTNESS: f32 = {:?};",
                crate::sun::TWILIGHT_SOFTNESS
            ),
            format!(
                "const MOST_OF_A_BALL: f32 = {:?};",
                crate::sun::MOST_OF_A_BALL
            ),
            format!("const TURNED_UP_TO: f32 = {:?};", crate::sun::TURNED_UP_TO),
            format!(
                "const TURNED_NO_MORE_FROM: f32 = {:?};",
                crate::sun::TURNED_NO_MORE_FROM
            ),
            format!(
                "const NEAR_UNTURNED_TO: f32 = {:?};",
                crate::sun::NEAR_UNTURNED_TO
            ),
            format!(
                "const FAR_TURNED_FROM: f32 = {:?};",
                crate::sun::FAR_TURNED_FROM
            ),
            format!("sun_balls: array<vec4<f32>, {MAXIMUM_SUN_BALLS}>,"),
            format!("const BLEND_FROM: f32 = {:?};", crate::shadow::BLEND_FROM),
            format!(
                "const DEPTH_BIAS_TEXELS: f32 = {:?};",
                crate::shadow::DEPTH_BIAS_TEXELS
            ),
            format!(
                "const FACING_FULL_FROM: f32 = {:?};",
                crate::shadow::FACING_FULL_FROM
            ),
            format!(
                "const STAR_CELLS_ACROSS: f32 = {:?};",
                crate::sky::STAR_CELLS_ACROSS as f32
            ),
            format!("const STAR_CHANCE: u32 = {}u;", crate::sky::STAR_CHANCE),
            format!(
                "const STAR_CELL_ANGLE: f32 = {:.9};",
                crate::sky::STAR_CELL_ANGLE
            ),
            format!("cascades: array<Cascade, {MAXIMUM_CASCADES}>,"),
            format!("sky_cascades: array<Cascade, {SKY_CASCADES}>,"),
            format!("const SKY_FIRST_LAYER: u32 = {MAXIMUM_CASCADES}u;"),
            format!(
                "const SKY_WALL_PUSH: f32 = {:?};",
                crate::shadow::SKY_WALL_PUSH
            ),
            format!(
                "const SKY_TAPS = array<vec2<f32>, {}>({});",
                crate::shadow::SKY_TAPS.len(),
                crate::shadow::SKY_TAPS
                    .map(|[x, y]| format!("vec2<f32>({x:?}, {y:?})"))
                    .join(", ")
            ),
        ] {
            assert!(shader.contains(&declaration), "{declaration}");
        }
    }

    #[test]
    fn the_walk_of_the_suns_ray_and_the_books_of_the_volume_agree_on_sizes_and_on_what_an_entry_says()
     {
        use crate::occupancy_volume::{ENTRY_EMPTY, ENTRY_FULL, ENTRY_UNKNOWN, FIRST_SLOT_ENTRY};
        let walk = include_str!("volume_table.wgsl");
        let walk_alone = include_str!("contact_on.wgsl");
        for declaration in [
            format!("const WINDOW_BRICKS: u32 = {WINDOW_BRICKS}u;"),
            format!("const ENTRY_UNKNOWN: u32 = {ENTRY_UNKNOWN}u;"),
            format!("const ENTRY_EMPTY: u32 = {ENTRY_EMPTY}u;"),
            format!("const ENTRY_FULL: u32 = {ENTRY_FULL}u;"),
            format!("const FIRST_SLOT_ENTRY: u32 = {FIRST_SLOT_ENTRY}u;"),
            format!(
                "const SLOT_WORDS: u32 = {}u;",
                voxel_meshing::OCCUPANCY_WORDS
            ),
            format!("windows: array<Window, {MAXIMUM_WINDOWS}>,"),
            format!(
                "const BITS_ENTRY_MASK: u32 = {:#X}u;",
                crate::occupancy_volume::BITS_ENTRY_MASK
            ),
            format!(
                "const PARTIAL_ENTRY_SHIFT: u32 = {}u;",
                crate::occupancy_volume::PARTIAL_ENTRY_SHIFT
            ),
        ] {
            assert!(walk.contains(&declaration), "{declaration}");
        }
        let declaration = format!(
            "const CASTER_SLOPE_BIAS: f32 = {:?};",
            crate::shadow::CASTER_SLOPE_BIAS
        );
        assert!(walk_alone.contains(&declaration), "{declaration}");
        // And the pool's slots are the words the shader reads, four bytes each.
        assert_eq!(SLOT_BYTES, voxel_meshing::OCCUPANCY_WORDS * 4);
    }

    #[test]
    fn the_shader_and_the_renderer_agree_where_the_avatar_materials_start() {
        let shader = include_str!("voxel.wgsl");
        let declaration = format!("const AVATAR_BASE: u32 = 0x{AVATAR_MATERIAL_BASE:X}u;");
        assert!(shader.contains(&declaration), "{declaration}");
        assert_eq!(
            AVATAR_MATERIAL_BASE as usize + AVATAR_COLOR_COUNT - 1,
            voxel_meshing::MAXIMUM_MATERIAL as usize,
            "the avatar colours are the last values a quad can carry"
        );
        assert!(
            (MAXIMUM_GAME_MATERIALS as u32) <= AVATAR_MATERIAL_BASE,
            "no game material is an avatar colour"
        );
    }
}

#[cfg(test)]
mod ball_tests {
    use super::*;

    /// The eighths of the cell that boxes fill.
    fn filled(boxes: &[ShapeBox]) -> std::collections::BTreeSet<[u8; 3]> {
        let mut cells = std::collections::BTreeSet::new();
        for shape_box in boxes {
            for x in shape_box.min[0]..shape_box.max[0] {
                for y in shape_box.min[1]..shape_box.max[1] {
                    for z in shape_box.min[2]..shape_box.max[2] {
                        cells.insert([x, y, z]);
                    }
                }
            }
        }
        cells
    }

    #[test]
    fn the_ball_is_half_a_voxel_across_and_the_same_from_every_side_with_no_corners() {
        let cells = filled(&ball_boxes());
        // Centred in the cell of eight: from 2 to 6 along each axis, and each of the six ways it is turned (swapping two axes) is the same.
        for axis in 0..3 {
            assert_eq!(cells.iter().map(|cell| cell[axis]).min(), Some(2));
            assert_eq!(cells.iter().map(|cell| cell[axis]).max(), Some(5));
        }
        for (first, second) in [(0, 1), (0, 2), (1, 2)] {
            let swapped: std::collections::BTreeSet<[u8; 3]> = cells
                .iter()
                .map(|cell| {
                    let mut cell = *cell;
                    cell.swap(first, second);
                    cell
                })
                .collect();
            assert_eq!(swapped, cells, "axes {first} and {second}");
        }
        // And as to mirror images: each axis is the same about the middle (2..6 is mirrored by 7 - n).
        for axis in 0..3 {
            let mirrored: std::collections::BTreeSet<[u8; 3]> = cells
                .iter()
                .map(|cell| {
                    let mut cell = *cell;
                    cell[axis] = 7 - cell[axis];
                    cell
                })
                .collect();
            assert_eq!(mirrored, cells, "axis {axis}");
        }
        // No corner of the four-by-four-by-four is in it (it is round, to the eighth), and it is the volume of a sphere of two eighths' radius to a cell or two: the plus is 16 + 16 - 8 where its
        // two boxes meet, the caps 4 + 4, so 32 of the 64 (a sphere of that radius is 33.5).
        for corner in [[2, 2, 2], [5, 5, 5], [2, 2, 5], [5, 2, 5], [2, 5, 2]] {
            assert!(!cells.contains(&corner), "{corner:?}");
        }
        assert_eq!(cells.len(), 32);
    }

    #[test]
    fn the_cylinder_is_half_a_voxel_across_and_long_along_x_and_round_from_its_end_and_whole_from_its_side()
     {
        let cells = filled(&cylinder_boxes());
        // From 2 to 6 along each axis, as the ball is; 48 of the 64 (a plus of 12 of the 16 across, four long).
        for axis in 0..3 {
            assert_eq!(cells.iter().map(|cell| cell[axis]).min(), Some(2));
            assert_eq!(cells.iter().map(|cell| cell[axis]).max(), Some(5));
        }
        assert_eq!(cells.len(), 48);
        // The same about its length whichever way it is turned a quarter, and the same from each end.
        let swapped: std::collections::BTreeSet<[u8; 3]> = cells
            .iter()
            .map(|cell| [cell[0], cell[2], cell[1]])
            .collect();
        assert_eq!(swapped, cells, "y and z");
        for axis in 0..3 {
            let mirrored: std::collections::BTreeSet<[u8; 3]> = cells
                .iter()
                .map(|cell| {
                    let mut cell = *cell;
                    cell[axis] = 7 - cell[axis];
                    cell
                })
                .collect();
            assert_eq!(mirrored, cells, "axis {axis}");
        }
        // No corner of the square across it: it is round, to the eighth, as the ball is.
        for x in 2..6 {
            for (y, z) in [(2, 2), (5, 5), (2, 5), (5, 2)] {
                assert!(!cells.contains(&[x, y, z]), "{x} {y} {z}");
            }
        }
        // The ball's plus is the same plus.
        let ball_cells = filled(&ball_boxes());
        for y in 2..6 {
            for z in 2..6 {
                let ball_has_it = ball_cells.contains(&[4, y, z]);
                assert_eq!(cells.contains(&[3, y, z]), ball_has_it, "{y} {z}");
            }
        }
    }

    #[test]
    fn a_cylinder_is_of_one_size_and_a_mesh_of_its_own_and_a_box_is_turned_about_its_middle() {
        let cylinder = |size| EntityBox {
            position: WorldPosition::from_voxels([0.0; 3]),
            size,
            material: 3,
            shape: EntityShape::Cylinder,
            orientation: Orientation::IDENTITY,
        };
        assert_eq!(cylinder([8, 8, 8]).key(), cylinder([2, 2, 2]).key());
        assert_eq!(
            cylinder([8, 2, 6]).key(),
            (3, [4, 4, 4], EntityShape::Cylinder)
        );
        let ball = EntityBox {
            shape: EntityShape::Ball,
            ..cylinder([4, 4, 4])
        };
        assert_ne!(ball.key(), cylinder([4, 4, 4]).key());
        // (How it is turned is not in the mesh: the mesh is turned when it is placed, so one mesh serves every turn.)
        let turned = EntityBox {
            orientation: Orientation::from_components([
                0.0,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
                std::f64::consts::FRAC_1_SQRT_2,
            ])
            .unwrap(),
            ..cylinder([4, 4, 4])
        };
        assert_eq!(turned.key(), cylinder([4, 4, 4]).key());
    }

    #[test]
    fn a_box_with_no_turn_is_placed_as_it_always_was_and_one_with_a_turn_has_the_middle_of_its_voxel_where_it_is_asked()
     {
        let relative = Vec3::new(3.0, -2.0, 7.5);
        let eye = Vec3::splat(16.5);
        assert_eq!(
            entity_box_corner(relative, Orientation::IDENTITY),
            (relative - eye, NO_TURN)
        );
        // A quarter turn about y carries x to -z and z to x: the corner is where the turned middle of the voxel is `relative`.
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let quarter = Orientation::from_components([0.0, half, 0.0, half]).unwrap();
        let (corner, turn) = entity_box_corner(relative, quarter);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(near(turn[0][2], 1.0) && near(turn[2][0], -1.0), "{turn:?}");
        let middle = Vec3::new(
            corner.x + turn[0][0] * eye.x + turn[0][1] * eye.y + turn[0][2] * eye.z,
            corner.y + turn[1][0] * eye.x + turn[1][1] * eye.y + turn[1][2] * eye.z,
            corner.z + turn[2][0] * eye.x + turn[2][1] * eye.y + turn[2][2] * eye.z,
        );
        assert!(
            near(middle.x, relative.x) && near(middle.y, relative.y) && near(middle.z, relative.z),
            "{middle:?} for {relative:?}"
        );
    }

    #[test]
    fn a_ball_is_of_one_size_whatever_size_is_asked_and_has_a_mesh_of_its_own() {
        let ball = |size| EntityBox {
            position: WorldPosition::from_voxels([0.0; 3]),
            size,
            material: 3,
            shape: EntityShape::Ball,
            orientation: Orientation::IDENTITY,
        };
        assert_eq!(ball([8, 8, 8]).key(), ball([2, 2, 2]).key());
        assert_eq!(ball([8, 2, 6]).key(), (3, [4, 4, 4], EntityShape::Ball));
        let plain = EntityBox {
            shape: EntityShape::Box,
            ..ball([4, 4, 4])
        };
        assert_ne!(
            plain.key(),
            ball([4, 4, 4]).key(),
            "a box of the size of a ball is not its mesh"
        );
    }
}
