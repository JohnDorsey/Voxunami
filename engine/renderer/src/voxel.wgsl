// Draws packed voxel quads. Each instance is one quad; the vertex shader expands it into two
// triangles, so there are no vertex or index buffers. Two kinds of quad share the fragment shader:
//
//  * whole-voxel quads (two u32s, see voxel_meshing::PackedQuad): a rectangle of whole voxel faces
//    on a voxel boundary;
//  * detailed quads (four u32s, see voxel_meshing::PackedDetailedQuad): a rectangle at any eighth of
//    a voxel, for blocks that do not fill their cell.
//
// Both carry the block (an index into the palette) and a brightness from 0 to 255.

// One cascade of the shadow map: a picture of the terrain from the sun, of a square across the light round the camera.
struct Cascade {
    // From a place relative to the camera to the map: x and y across it (-1 to 1), z the depth (0 to 1, the sun's side deeper).
    matrix: mat4x4<f32>,
    // x: how far from the camera a place may be to be looked up in this cascade, y: the width of a texel in voxels, z: the distance in voxels from depth 0 to depth 1, w: half the
    // width of the map in voxels.
    limits: vec4<f32>,
}

// A body too far off for its ground to be drawn (`DistantBody` in `sky.rs`).
struct DistantBody {
    // xyz: the unit direction to it, w: its angular radius in radians, as it really is.
    place: vec4<f32>,
    // rgb: its linear colour, w: 1 if it shines by itself.
    color: vec4<f32>,
    // xyz: the unit direction from it to what lights it.
    light: vec4<f32>,
}

struct Frame {
    view_projection: mat4x4<f32>,
    fog_color: vec4<f32>,
    // x: distance where fog starts, y: distance where terrain is fully fogged, z: ambient light
    // (0 to 1), the brightness of a face that no light reaches.
    fog_range: vec4<f32>,
    // Unit vector pointing towards the sun.
    sun_direction: vec4<f32>,
    // Unit vector the sides of faces are shaded by: the sun's, unless the atmosphere says otherwise.
    side_direction: vec4<f32>,
    // x: how bright the sun lights a face that looks straight at it (0 to 1), y: how bright the sky lights every face the sun can reach (0 to 1), z: 1 if the level's
    // ground is flat (the sun is hidden whenever it is below the horizon, y being up), w: how many of the balls below are used.
    sun_light: vec4<f32>,
    // The balls (planets, moons) that can hide the sun: the middle relative to the camera, in voxels (xyz), and the radius (w).
    sun_balls: array<vec4<f32>, 8>,
    // x: how many cascades of shadow map there are (0: the terrain casts no shadows), y: the share of the sky's light that reaches a place the terrain puts in shadow (0 to 1),
    // z: the share of it that reaches a place with the terrain over it, w: how many cascades of the sky there are (0: what is over a place is not counted).
    shadow: vec4<f32>,
    // The cascades of the shadow map, finest first.
    cascades: array<Cascade, 11>,
    // The cascades of the sky: the terrain seen from straight above, finest first, in the layers of the same texture that follow the sun's.
    sky_cascades: array<Cascade, 4>,
    // From a point of the near plane in clip space to the direction it looks along, relative to the camera: the sky is drawn from it.
    sky_rays: mat4x4<f32>,
    // The rows of the frame of the field of stars: a direction of the world, in the field.
    star_frame: array<vec4<f32>, 3>,
    // The sun's disc: its linear colour (xyz; black is none) and its angular radius in radians (w).
    sun_disc: vec4<f32>,
    // x: how brightly the stars shine (0 to 1), y: how bright the glow round the sun is (0 to 1), z: how many radians a pixel is across, w: the night light (0 to 1).
    heavens: vec4<f32>,
    // Linear RGB of each avatar colour.
    avatars: array<vec4<f32>, 16>,
    // x: how far from the camera, in voxels, a picture on a face begins to fade into the face's flat colour, y: how far it is gone (0: pictures are not drawn).
    pictures: vec4<f32>,
    // x: how much one level of the shade of the corners of a face darkens it: the colour is multiplied by one minus this times the level (the default, a fifth, leaves the darkest
    // corner, level 3, with two fifths of what it was).
    shade: vec4<f32>,
    // The bodies painted on the sky, farthest first, and in x of `body_count` how many there are; y is the least angular radius of one, in pixels, and z how many times as
    // big as it is a small one is drawn.
    bodies: array<DistantBody, 16>,
    body_count: vec4<f32>,
}

// What a shader pack is told of a face at a pixel (`docs/specs/shader-pack-spec.md`): the engine works out what is lit and what is not, and the pack's `pack_shade` makes a colour
// of it. The pack has no way to ask the map, the voxels or the pictures anything itself, so it cannot bring back a gap the engine closed.
struct Surface {
    // The colour of the face at this pixel, linear: its picture where it has one, else its own.
    albedo: vec3<f32>,
    // The face's normal in the world's axes, turned toward the way out of the planet the face is on, as far as the planet turns it (far from the camera): what the sun's light
    // is the cosine of.
    normal: vec3<f32>,
    // Where the point is relative to the camera, in voxels, and how far from it.
    relative: vec3<f32>,
    distance: f32,
    // The light of the lamps and the ambient light (0 to 1), and how bright the side of the face makes it (0.4 to 1).
    lamp: f32,
    side: f32,
    // The share of the sun that is above the horizon of the planet the place is on, not hidden by a planet or a moon (0 to 1; 1 where the level has no balls).
    above_horizon: f32,
    // The share of the sun's light that reaches the place: the above, and the terrain's shadow (the map and the exact walk of the ray) on top of it (0 to 1).
    sun_visible: f32,
    // The share of the sky's light that reaches the place past the terrain's shadow (0 to 1), and the share of it that reaches the place past what is over it (0 to 1).
    sky_visible: f32,
    uncovered: f32,
    // How much of the pixel shines by itself, whatever light reaches it (0 to 1; from the alpha of the picture's specular companion, 0 where it has none).
    emission: f32,
    // How smooth the pixel is and how much light it throws back straight on (0 to 1; the red and green bytes of the picture's specular companion, 0 where it has none), and
    // whether it is a metal (1 from a green byte of 230: it throws back its own colour; 0 otherwise). A pack that does not look has no glints.
    smoothness: f32,
    reflectance: f32,
    metal: f32,
    // `normal` tilted by the picture's normal companion (a unit vector in the world's axes; the same as `normal` where the picture has none, or none is drawn). The light of the
    // sun is the cosine of this one, where it is the cosine of `normal` for a pack that does not look: the tilt is for the sun's light alone (it has a direction; the lamps'
    // light and the sky's have none), and the shadow is the face's own.
    shading_normal: vec3<f32>,
    // The share of the ambient light that reaches the pixel, past the picture's ambient occlusion (0 to 1; 1 where the picture has none, or none is drawn): the light of the lamps
    // and the ambient light, and the sky's, are cut to it in a pack that looks; the sun's is not (it has a direction, and the shadow is the engine's).
    ambient_occlusion: f32,
    // How much of the sun's light the pixel lets through from the far side of its block (0 to 1; from the blue byte of the picture's specular companion, 0 where it has none), and
    // the share of the sun's light that reaches the far side of the block: the horizon and the terrain's shadow, looked up past the block, for a face that looks away from the
    // sun (0 for one that looks at it, and wherever `subsurface` is 0). A pack that does not look has no scattered light.
    subsurface: f32,
    sun_behind: f32,
    // The share of the sun's light that gets past the picture's own relief (0 to 1; from the alpha of the picture's normal companion, its height, where it has one; 1 where it has
    // none, or none is drawn): a pixel that a higher one toward the sun stands over is in its shade. It is the picture's alone: the terrain's shadow is `sun_visible`, and a pack
    // that wants the shade of the relief multiplies the sun's light by this one too.
    relief_sun: f32,
}

// What the picture's normal companion says of a pixel (`picture_bump`, in `pictures_on.wgsl` and `pictures_off.wgsl`), faded out with the picture: how much it tilts the face's
// normal (the tilted normal minus the face's own, in the world's axes), how much of the ambient light gets to it, and how much of the sun's light gets past the relief.
struct PictureBump {
    tilt: vec3<f32>,
    open: f32,
    sun: f32,
}

// What the picture's specular companion says of a pixel (`picture_material`, in `pictures_on.wgsl` and `pictures_off.wgsl`), each 0 to 1 and faded out with the picture.
struct PictureMaterial {
    smoothness: f32,
    reflectance: f32,
    metal: f32,
    emission: f32,
    subsurface: f32,
}

// The most a block's thickness along the sun's ray is taken to be (voxels): a face the sun grazes scatters next to nothing, by the cosine, however far the ray goes.
const SCATTER_MOST_THICKNESS: f32 = 4.0;

// The material value of the first avatar colour: the last 16 values a quad can carry (see AVATAR_MATERIAL_BASE in the renderer).
const AVATAR_BASE: u32 = 0xFFFFF0u;

struct Placement {
    // Position of the brick's lowest corner relative to the camera, in voxels (xyz), and how many voxels a unit of the mesh is (w: 1 for a brick, 2^n for
    // a coarse node of detail level n, whose mesh is in cells).
    offset: vec4<f32>,
    // How the grid the brick is in is turned (the identity for terrain): a position in the brick, turned, plus the offset, is where
    // it is relative to the camera.
    rotation: mat3x3<f32>,
    // x: the number of the window of voxels that block the sun that the brick's faces are traced in (see `contact_on.wgsl`): 1 and up, 0 for none. The rest is not used.
    volume: vec4<u32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
// Linear RGB per game material value; values beyond the palette draw magenta.
@group(0) @binding(1) var<storage, read> palette: array<vec4<f32>>;
// The cascades of the shadow map, a layer each, and the sampler that compares a depth with what a layer holds.
@group(0) @binding(2) var shadow_maps: texture_depth_2d_array;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> placement: Placement;

struct Instance {
    @location(0) geometry: u32,
    // Bits 0-23: the block. Bits 24-31: the light.
    @location(1) material: u32,
}

struct DetailedInstance {
    // Origin x (bits 0-15) and y (16-31), in eighths of a voxel.
    @location(0) first: u32,
    // Origin z and width.
    @location(1) second: u32,
    // Height (0-15), face (16-23), light (24-31).
    @location(2) third: u32,
    @location(3) material: u32,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // The colour of the block.
    @location(0) @interpolate(flat) albedo: vec3<f32>,
    @location(1) distance: f32,
    // The face's normal, turned to the world's.
    @location(2) @interpolate(flat) normal: vec3<f32>,
    // Where the point is relative to the camera, in voxels.
    @location(3) relative: vec3<f32>,
    // x: the light of the lamps and the ambient light (0 to 1), y: how bright the side of the face makes it (0.4 to 1).
    @location(4) @interpolate(flat) lamp_and_side: vec2<f32>,
    // Where the point is on the face's picture, in voxels: across, and (downward in the picture) up. Only meant for a face with a picture.
    @location(5) uv: vec2<f32>,
    // The picture on the face (bits of `FacePicture::word`), 0 for none.
    @location(6) @interpolate(flat) picture: u32,
    // The window of voxels that block the sun that the face is traced in (`Placement::volume`).
    @location(7) @interpolate(flat) volume: u32,
    // Whether the face is a whole voxel's, whose corners are shaded by the cubes beside it (`volume_shade_level`): 1 for a whole quad, 0 for a detailed one.
    @location(8) @interpolate(flat) shaded: u32,
}

// How wide, in radians, the soft edge of a shadow is: the sun's disc, and the twilight of the air for a place at the ground of a ball. The same numbers as `sun.rs`.
const SUN_DISC_SOFTNESS: f32 = 0.005;
const TWILIGHT_SOFTNESS: f32 = 0.1;
// The most `asin` is asked about: its answer at exactly 1 is not a number on some GPUs (the integrated AMD one, in DX12). A place on or in the ball is as near the surface as this.
const MOST_OF_A_BALL: f32 = 0.999999;

// How far over the surface of a ball, in its radii, a face is still turned all the way to the way out of the ball, and how far it is no longer turned (see `Sunlight` in
// `sun.rs`).
const TURNED_UP_TO: f32 = 0.01;
const TURNED_NO_MORE_FROM: f32 = 0.03;
// How far from the camera, in voxels, a face is still lit by its own normal whatever a planet under it does, and how far it is turned as far as the planet turns it (see
// `Sunlight` in `sun.rs`): a block near the camera is lit as a block is.
const NEAR_UNTURNED_TO: f32 = 256.0;
const FAR_TURNED_FROM: f32 = 1024.0;

// How the shadow of the terrain is looked up. The same numbers as `shadow.rs`.
const BLEND_FROM: f32 = 0.85;
const DEPTH_BIAS_TEXELS: f32 = 1.0;
const FACING_FULL_FROM: f32 = 0.15;

// How the terrain over a place is looked up: the layer of the texture where the sky's cascades begin, and where, in voxels across the map, the columns are that are looked at
// for a place (the same as `SKY_TAPS` in `shadow.rs`).
const SKY_FIRST_LAYER: u32 = 11u;
// How far a place on a face that looks sideways is moved out along it before the sky over it is looked up (the same as `SKY_WALL_PUSH` in `shadow.rs`).
const SKY_WALL_PUSH: f32 = 9.0;
const SKY_TAPS = array<vec2<f32>, 13>(vec2<f32>(0.0, 0.0), vec2<f32>(3.0, 0.0), vec2<f32>(1.5, 2.5980763), vec2<f32>(-1.5, 2.5980763), vec2<f32>(-3.0, 0.0), vec2<f32>(-1.5, -2.5980763), vec2<f32>(1.5, -2.5980763), vec2<f32>(6.928203, 4.0), vec2<f32>(0.0, 8.0), vec2<f32>(-6.928203, 4.0), vec2<f32>(-6.928203, -4.0), vec2<f32>(0.0, -8.0), vec2<f32>(6.928203, -4.0));

struct Sunlight {
    // How much of the sun reaches a place: 1 for all of it, 0 for none.
    visible: f32,
    // The normal the cosine of the light is taken of.
    normal: vec3<f32>,
}

// What the sun does at a place (relative to the camera, `distance` from it) for a face that looks along `normal`. The same arithmetic as `sunlight` in `sun.rs`.
fn sunlight(position: vec3<f32>, normal: vec3<f32>, distance: f32) -> Sunlight {
    let sun = frame.sun_direction.xyz;
    var visible = 1.0;
    var nearest_over = 1.0e30;
    var way_out = vec3<f32>(0.0);
    if (frame.sun_light.z > 0.5) {
        let softness = SUN_DISC_SOFTNESS + TWILIGHT_SOFTNESS;
        visible = smoothstep(-softness, softness, sun.y);
    }
    let count = u32(frame.sun_light.w);
    for (var index = 0u; index < count; index = index + 1u) {
        let ball = frame.sun_balls[index];
        let to_ball = ball.xyz - position;
        // The length from the vector scaled by its largest part: the square of a part of 10^20 or more does not fit an `f32`.
        let largest = max(abs(to_ball.x), max(abs(to_ball.y), abs(to_ball.z)));
        if (largest == 0.0) {
            return Sunlight(0.0, normal);
        }
        let scaled = to_ball / largest;
        let scaled_length = length(scaled);
        let true_distance = largest * scaled_length;
        let over = (true_distance - ball.w) / ball.w;
        if (over < nearest_over) {
            nearest_over = over;
            way_out = -(scaled / scaled_length);
        }
        // A place inside the ball is taken to be on its surface, in its direction: a face of a far node of a planet may be a little below the ground, inside the core, and
        // it is lit by the terminator of the planet like the ground over it.
        let ball_distance = max(true_distance, ball.w);
        let share = ball.w / ball_distance;
        let reach = asin(min(share, MOST_OF_A_BALL));
        let separation = acos(clamp(dot(scaled / scaled_length, sun), -1.0, 1.0));
        let share_squared = share * share;
        let softness = SUN_DISC_SOFTNESS + TWILIGHT_SOFTNESS * share_squared * share_squared * share_squared * share_squared;
        // A ball that takes up less of the sky than the soft edge is wide hides only part of the sun's disc, by the share of the area.
        let coverage = min(reach / softness, 1.0);
        visible = visible * (1.0 - coverage * coverage * (1.0 - smoothstep(reach - softness, reach + softness, separation)));
    }
    var lit_normal = normal;
    if (nearest_over < 1.0e29) {
        // (Only what is far from the camera is turned: the patches the turn mends are a sight of the planet from far.)
        let turn = (1.0 - smoothstep(TURNED_UP_TO, TURNED_NO_MORE_FROM, nearest_over)) * smoothstep(NEAR_UNTURNED_TO, FAR_TURNED_FROM, distance);
        let turned = normal + way_out * turn;
        let turned_length = length(turned);
        if (turned_length > 1.0e-3) {
            lit_normal = turned / turned_length;
        }
    }
    return Sunlight(visible, lit_normal);
}

fn axis_unit(axis: u32) -> vec3<f32> {
    return vec3<f32>(f32(axis == 0u), f32(axis == 1u), f32(axis == 2u));
}

// Which corner of the quad (0 to 3, counter-clockwise seen from outside for positive faces) each of
// the six vertices of its two triangles is; negative faces list them the other way round so they
// also wind counter-clockwise.
fn corner_of(vertex_index: u32, positive: bool) -> u32 {
    var order = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    if (!positive) {
        order = array<u32, 6>(0u, 2u, 1u, 0u, 3u, 2u);
    }
    return order[vertex_index];
}

// The position of a corner of a quad whose lowest corner is `origin` (in voxels) on the plane of
// its face, `width` along the first axis it spans and `height` along the second. A quad on axis a
// spans axes (a + 1) % 3 and (a + 2) % 3. Built from unit vectors rather than by writing to a
// dynamically indexed component, which some shader compilers reject.
fn corner_position(vertex_index: u32, face: u32, origin: vec3<f32>, width: f32, height: f32) -> vec3<f32> {
    let axis = face / 2u;
    let corner = corner_of(vertex_index, (face & 1u) == 1u);
    var u_extent = 0.0;
    if (corner == 1u || corner == 2u) {
        u_extent = width;
    }
    var v_extent = 0.0;
    if (corner == 2u || corner == 3u) {
        v_extent = height;
    }
    return origin + axis_unit((axis + 1u) % 3u) * u_extent + axis_unit((axis + 2u) % 3u) * v_extent;
}

// The coordinate of a point of a brick along the direction `face_index` names (a face index: 2 * axis, plus 1 for the positive way): how far it is along that way.
fn along(local: vec3<f32>, face_index: u32) -> f32 {
    return select(-1.0, 1.0, (face_index & 1u) == 1u) * dot(local, axis_unit(face_index / 2u));
}

fn finish(relative: vec3<f32>, local: vec3<f32>, face: u32, material: u32, light: u32, shaded: u32) -> VertexOutput {
    // The face's normal in the grid's own axes, turned to the world's, where the sun is.
    let normal = placement.rotation * (axis_unit(face / 2u) * select(-1.0, 1.0, (face & 1u) == 1u));
    // The light of the face and the ambient light combine like a screen blend: each is the share of
    // full brightness, and what is missing from both is what is missing from the result. (The sun's light and
    // the sky's are added to it for each pixel, in `fragment_main`.)
    let lit = 1.0 - (1.0 - frame.fog_range.z) * (1.0 - f32(light) / 255.0);
    let side = 0.4 + 0.6 * max(dot(normal, frame.side_direction.xyz), 0.0);

    var base = vec3<f32>(1.0, 0.0, 1.0);
    var picture = 0u;
    if (material >= AVATAR_BASE) {
        base = frame.avatars[material - AVATAR_BASE].rgb;
    } else if (material < arrayLength(&palette)) {
        let entry = palette[material];
        base = entry.rgb;
        // (The picture is in the bits of `w`, which are those of 1.0 when there is none.)
        picture = bitcast<u32>(entry.w) & 0x7FFFFFu;
    }

    var out: VertexOutput;
    out.picture = picture;
    out.volume = placement.volume.x;
    out.shaded = shaded;
    out.uv = vec2<f32>(0.0);
    if (picture != 0u) {
        // The picture runs across the face along `across` and up it along `up`; the image's own rows go downward.
        out.uv = vec2<f32>(along(local, (picture >> 11u) & 7u), -along(local, (picture >> 14u) & 7u));
    }
    out.position = frame.view_projection * vec4<f32>(relative, 1.0);
    out.albedo = base;
    out.normal = normal;
    out.relative = relative;
    out.lamp_and_side = vec2<f32>(lit, side);
    // The distance, which for what is 10^20 voxels away or more is a square that does not fit an `f32` (and `length` may overflow, as the standard allows): the vector is
    // scaled by its largest part first.
    let largest = max(abs(relative.x), max(abs(relative.y), abs(relative.z)));
    out.distance = select(0.0, largest * length(relative / largest), largest > 0.0);
    return out;
}

struct Corner {
    // Where the corner is relative to the camera, in voxels.
    relative: vec3<f32>,
    // Where it is in the brick, in the brick's own axes (in voxels, for the bricks that have pictures).
    local: vec3<f32>,
    face: u32,
}

fn whole_corner(vertex_index: u32, instance: Instance) -> Corner {
    let origin = vec3<f32>(
        f32(instance.geometry & 31u),
        f32((instance.geometry >> 5u) & 31u),
        f32((instance.geometry >> 10u) & 31u),
    );
    let width = f32(((instance.geometry >> 15u) & 31u) + 1u);
    let height = f32(((instance.geometry >> 20u) & 31u) + 1u);
    let face = (instance.geometry >> 25u) & 7u;
    // The voxel owns its face; a positive face is on the voxel's far side.
    let plane = origin + axis_unit(face / 2u) * select(0.0, 1.0, (face & 1u) == 1u);
    let local = corner_position(vertex_index, face, plane, width, height);
    return Corner(placement.rotation * (local * placement.offset.w) + placement.offset.xyz, local, face);
}

fn detailed_corner(vertex_index: u32, instance: DetailedInstance) -> Corner {
    let origin = vec3<f32>(
        f32(instance.first & 0xFFFFu),
        f32(instance.first >> 16u),
        f32(instance.second & 0xFFFFu),
    ) / 8.0;
    let width = f32(instance.second >> 16u) / 8.0;
    let height = f32(instance.third & 0xFFFFu) / 8.0;
    let face = (instance.third >> 16u) & 7u;
    let local = corner_position(vertex_index, face, origin, width, height);
    return Corner(placement.rotation * (local * placement.offset.w) + placement.offset.xyz, local, face);
}

@vertex
fn vertex_main(@builtin(vertex_index) vertex_index: u32, instance: Instance) -> VertexOutput {
    let corner = whole_corner(vertex_index, instance);
    return finish(corner.relative, corner.local, corner.face, instance.material & 0xFFFFFFu, instance.material >> 24u, 1u);
}

@vertex
fn vertex_detailed(@builtin(vertex_index) vertex_index: u32, instance: DetailedInstance) -> VertexOutput {
    let corner = detailed_corner(vertex_index, instance);
    return finish(corner.relative, corner.local, corner.face, instance.material & 0xFFFFFFu, instance.third >> 24u, 0u);
}

// The same quads for the shadow map: where they are in the cascade (the frame's matrix is the cascade's) and nothing else.
@vertex
fn shadow_vertex_main(@builtin(vertex_index) vertex_index: u32, instance: Instance) -> @builtin(position) vec4<f32> {
    return frame.view_projection * vec4<f32>(whole_corner(vertex_index, instance).relative, 1.0);
}

@vertex
fn shadow_vertex_detailed(@builtin(vertex_index) vertex_index: u32, instance: DetailedInstance) -> @builtin(position) vec4<f32> {
    return frame.view_projection * vec4<f32>(detailed_corner(vertex_index, instance).relative, 1.0);
}

// The share of the sun that the terrain lets through to a place, in one cascade of the map: 1 if nothing is nearer the sun than the place in its texel, 0 if something is
// (between them for a texel that is part one, part the other). The same arithmetic as `Cascade::lookup` in `shadow.rs`.
fn shadow_in_cascade(index: u32, position: vec3<f32>) -> f32 {
    let cascade = frame.cascades[index];
    let texel = cascade.limits.y;
    let clip = cascade.matrix * vec4<f32>(position, 1.0);
    let reference = clip.z + DEPTH_BIAS_TEXELS * texel / cascade.limits.z;
    let coordinates = vec2<f32>(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    return textureSampleCompareLevel(shadow_maps, shadow_sampler, coordinates, index, reference);
}

// The share of the sun the terrain lets through to a place `distance` from the camera. The finest cascade that holds the place is looked in, mixed with the next over the last of its reach (and a place beyond the last cascade is not in shadow). The
// same as `cascade_for` in `shadow.rs`.
fn terrain_light(position: vec3<f32>, distance: f32) -> f32 {
    let count = u32(frame.shadow.x);
    var chosen = count;
    var blend = 0.0;
    for (var index = 0u; index < count; index = index + 1u) {
        // (A cascade that is not used has a reach of 0.)
        let reach = frame.cascades[index].limits.x;
        if (distance < reach) {
            chosen = index;
            blend = smoothstep(BLEND_FROM * reach, reach, distance);
            break;
        }
    }
    if (chosen == count) {
        return 1.0;
    }
    var light = shadow_in_cascade(chosen, position);
    if (blend > 0.0) {
        var next = 1.0;
        if (chosen + 1u < count && frame.cascades[chosen + 1u].limits.x > 0.0) {
            next = shadow_in_cascade(chosen + 1u, position);
        }
        light = mix(light, next, blend);
    }
    return light;
}

// The share of the columns round a place, in one cascade of the sky, that the terrain is not over: 1 if nothing in any of the thirteen is higher than the place, 0 if something
// is in all of them. The place is first moved out along its face if that looks sideways (the sky over a wall is the sky in front of it). The same arithmetic as `sky_place` and
// `Cascade::lookup_tap` in `shadow.rs`.
fn open_in_sky_cascade(index: u32, position: vec3<f32>, normal: vec3<f32>) -> f32 {
    let cascade = frame.sky_cascades[index];
    let texel = cascade.limits.y;
    // The way up is the depth axis of the map: the third row of its matrix, which is that axis over the depth range.
    let up = normalize(vec3<f32>(cascade.matrix[0][2], cascade.matrix[1][2], cascade.matrix[2][2]));
    let place = position + (normal - up * dot(normal, up)) * SKY_WALL_PUSH;
    let clip = cascade.matrix * vec4<f32>(place, 1.0);
    let reference = clip.z + DEPTH_BIAS_TEXELS * texel / cascade.limits.z;
    let centre = vec2<f32>(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    let step = 0.5 / cascade.limits.w;
    var taps = SKY_TAPS;
    var open = 0.0;
    for (var tap = 0u; tap < 13u; tap = tap + 1u) {
        let offset = taps[tap];
        open = open + textureSampleCompareLevel(
            shadow_maps,
            shadow_sampler,
            centre + vec2<f32>(offset.x, -offset.y) * step,
            SKY_FIRST_LAYER + index,
            reference,
        );
    }
    return open / 13.0;
}

// How open the sky is over a place `distance` from the camera: the finest cascade of the sky that holds the place, mixed with the next over the last of its reach, and a place
// beyond the last has an open sky.
fn sky_openness(position: vec3<f32>, normal: vec3<f32>, distance: f32) -> f32 {
    let count = u32(frame.shadow.w);
    var chosen = count;
    var blend = 0.0;
    for (var index = 0u; index < count; index = index + 1u) {
        // (A cascade that is not used has a reach of 0.)
        let reach = frame.sky_cascades[index].limits.x;
        if (distance < reach) {
            chosen = index;
            blend = smoothstep(BLEND_FROM * reach, reach, distance);
            break;
        }
    }
    if (chosen == count) {
        return 1.0;
    }
    var open = open_in_sky_cascade(chosen, position, normal);
    if (blend > 0.0) {
        var next = 1.0;
        if (chosen + 1u < count && frame.sky_cascades[chosen + 1u].limits.x > 0.0) {
            next = open_in_sky_cascade(chosen + 1u, position, normal);
        }
        open = mix(open, next, blend);
    }
    return open;
}

// The normal with the picture's bump added, a unit vector (the normal itself where there is no bump, or where the sum would have no direction).
fn tilted_normal(normal: vec3<f32>, bump: vec3<f32>) -> vec3<f32> {
    let sum = normal + bump;
    let length_squared = dot(sum, sum);
    if (length_squared < 1.0e-8) {
        return normal;
    }
    return sum * inverseSqrt(length_squared);
}

@fragment
fn fragment_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // SPIKE: where the eye's ray meets the relief of the picture, which the functions that read the picture then read at (`picture_prepare`, in the same two files; it takes
    // derivatives, so it is first).
    picture_prepare(in);
    // The colour of the face: its own, or where it has a picture the picture's (`picture_albedo` is in `pictures_off.wgsl` or `pictures_on.wgsl`, whichever the
    // renderer's pipeline is made with).
    let picture = picture_albedo(in);
    // Where the terrain's shadow is looked up for this pixel: where it is, or with pixelated shadows the middle of its picture's pixel (`pixelated_place` is in
    // `pictures_off.wgsl` or `pictures_on.wgsl`; it takes derivatives, so it is here before anything branches).
    var shadow_face = in;
    shadow_face.relative = pixelated_place(in);
    // What the specular picture says of the pixel: how smooth, how reflective, whether a metal, and how much it shines by itself (`picture_material` is in the same two files;
    // it takes derivatives too).
    let material = picture_material(in);
    let emission = material.emission;
    // How much the picture's bumps tilt the normal, how much of the ambient light its occlusion lets through, and how much of the sun's light its relief lets through
    // (`picture_bump`, in the same two files; it takes derivatives too).
    let relief = picture_bump(in);
    let bump = relief.tilt;
    // A pixel where the picture of a block that cuts holes is clear (a hole in leaves, in a pane of glass) is not drawn: what is behind it shows. (The shadow maps
    // leave the same pixels out: `shadow_cutout_fragment` in `pictures_on.wgsl`.)
    if (picture.a < 0.5) {
        discard;
    }
    // What the walk of the sun's ray finds, alone, when it is asked to be shown (`contact_debug` is in `contact_off.wgsl` or `contact_on.wgsl`, whichever the pipeline is made with).
    let debug = contact_debug(in);
    if (debug.a > 0.5) {
        return vec4<f32>(debug.rgb, 1.0);
    }
    // What the engine knows of the face, for the shader pack (`pack_shade`, in `lighting_default.wgsl` or the pack the renderer is given): where there is no light of the sun's or
    // the sky's the visibilities are all 1 and mean nothing.
    var surface: Surface;
    surface.albedo = picture.rgb;
    surface.normal = in.normal;
    surface.relative = in.relative;
    surface.distance = in.distance;
    surface.lamp = in.lamp_and_side.x;
    surface.side = in.lamp_and_side.y;
    surface.above_horizon = 1.0;
    surface.sun_visible = 1.0;
    surface.sky_visible = 1.0;
    surface.uncovered = 1.0;
    surface.emission = emission;
    surface.smoothness = material.smoothness;
    surface.reflectance = material.reflectance;
    surface.metal = material.metal;
    surface.shading_normal = tilted_normal(in.normal, bump);
    // The picture's ambient occlusion, and the shade of the corners of the voxel the face is (worked out from the voxels that block the sun, blended across the voxel; a detailed
    // quad has none): both cut the ambient light, so they are one share. It is the pack's to use (the default one cuts the lamps', the ambient and the sky's light by it, and not
    // the sun's).
    var shade_level = 0.0;
    if (in.shaded != 0u) {
        shade_level = volume_shade_level(in);
    }
    surface.ambient_occlusion = relief.open * (1.0 - frame.shade.x * shade_level);
    surface.subsurface = material.subsurface;
    surface.sun_behind = 0.0;
    surface.relief_sun = relief.sun;
    if (frame.sun_light.x > 0.0 || frame.sun_light.y > 0.0 || frame.heavens.w > 0.0) {
        // The sky lights every face the sun can reach, as much as its side allows, like another lamp; the sun lights the faces that look at it, by the cosine of the
        // angle; and the sun's light and what there was combine like a screen blend too.
        // (The distance of this pixel, not the one the vertices interpolate: that is wrong across the big quads of coarse nodes, where it chooses a cascade too coarse.)
        let largest = max(abs(in.relative.x), max(abs(in.relative.y), abs(in.relative.z)));
        let distance = largest * length(in.relative / max(largest, 1.0e-30));
        let light = sunlight(in.relative, in.normal, distance);
        var sun_visible = light.visible;
        var sky_visible = light.visible;
        // The share of the sky's light that reaches the place past what is over it (all of it where that is not counted).
        var uncovered = 1.0;
        if (frame.shadow.x > 0.5) {
            // The terrain's shadow: on the sun's light as it is; on the sky's light only in part (a place in a shadow has the sky's light still, and the more the less of the sky
            // is hidden, which this does not know), and a face turned from the sun is in the shade of its own body, which fades in as the sun crosses its plane.
            let cosine = dot(light.normal, frame.sun_direction.xyz);
            var terrain = 0.0;
            if (cosine > 0.0) {
                // The map's answer, and the walk of the sun's ray through the voxels for the first few cells, where the map is not exact (`contact_light` is 1 unless the
                // renderer holds the voxels that block the sun: it is in `contact_off.wgsl` or `contact_on.wgsl`).
                terrain = terrain_light(shadow_face.relative, distance);
                if (terrain > 0.0) {
                    terrain = terrain * contact_light(shadow_face, distance);
                }
            }
            sun_visible = sun_visible * terrain;
            sky_visible = sky_visible * mix(frame.shadow.y, 1.0, terrain * smoothstep(0.0, FACING_FULL_FROM, cosine));
        }
        if (frame.shadow.w > 0.5) {
            // The terrain over the place hides the sky from it, whatever the sun does: a cave under a hill is dark by day (and at night, when the sun's shadows are not drawn).
            uncovered = mix(frame.shadow.z, 1.0, sky_openness(in.relative, in.normal, distance));
            sky_visible = sky_visible * uncovered;
        }
        // A face that looks away from the sun, on a pixel that lets light through: the sun's light that reaches the far side of the block (where the ray leaves its slab, one
        // voxel thick along the face's normal), by the horizon and the terrain's shadow as for any place. The place is on the far face, not past it: the sun's maps keep the
        // backs of things, so a place on the face of a block against that side (stone over leaves) is behind that block's back and in its shadow, where one inside it would not
        // be. (Only the pixels that scatter and look away pay for the second lookup, and it is the shadow map's alone: the walk of the sun's ray, which closes the map's gap at a
        // contact, is not run for it, since the place is in the open on the far face, and it cost +1.0 ms on the integrated GPU in a view full of leaves for no change in any test.)
        var sun_behind = 0.0;
        let looks_away = -dot(light.normal, frame.sun_direction.xyz);
        if (material.subsurface > 0.0 && looks_away > 0.0) {
            sun_behind = light.visible;
            if (frame.shadow.x > 0.5) {
                let far_side = shadow_face.relative + frame.sun_direction.xyz * min(1.0 / looks_away, SCATTER_MOST_THICKNESS);
                sun_behind = sun_behind * terrain_light(far_side, distance);
            }
        }
        surface.sun_behind = sun_behind;
        surface.normal = light.normal;
        surface.shading_normal = tilted_normal(light.normal, bump);
        surface.above_horizon = light.visible;
        surface.sun_visible = sun_visible;
        surface.sky_visible = sky_visible;
        surface.uncovered = uncovered;
    }
    // The pack makes the colour of it; the fog and the lift of the whole scene (`lifted`) are the engine's.
    let color = pack_shade(surface);
    let fog = smoothstep(frame.fog_range.x, frame.fog_range.y, in.distance);
    return vec4<f32>(lifted(mix(color, frame.fog_color.rgb, fog)), 1.0);
}

// The whole scene a little brighter than the light says, black still black and full brightness still full: the colour raised to the power of one over `SCENE_LIFT` (the setting
// `scene_lift`, 1.2 unless it is changed: the renderer writes it above), which lifts the darks most (0.1 becomes 0.147, 0.5 becomes 0.561) and leaves 0 and 1 where they are. The
// terrain, the entities and the sky go through it after the fog, so that they still agree where the fog meets the sky.

fn lifted(colour: vec3<f32>) -> vec3<f32> {
    let positive = max(colour, vec3<f32>(0.0));
    // (pow of 0 is 0 and of 1 is 1 on every adapter, but not by the standard's word: the two ends are kept by hand.)
    let raised = pow(positive, vec3<f32>(1.0 / SCENE_LIFT));
    return select(raised, positive, positive <= vec3<f32>(0.0));
}

// The sky: one triangle that covers the picture, drawn before the terrain, from the direction each pixel looks in.
struct SkyVertex {
    @builtin(position) position: vec4<f32>,
    // Where the pixel is on the picture, -1 to 1.
    @location(0) clip: vec2<f32>,
}

@vertex
fn sky_vertex(@builtin(vertex_index) vertex_index: u32) -> SkyVertex {
    let corner = vec2<f32>(f32(vertex_index == 1u) * 4.0 - 1.0, f32(vertex_index == 2u) * 4.0 - 1.0);
    return SkyVertex(vec4<f32>(corner, 0.0, 1.0), corner);
}

// A hash of 32 bits (`lowbias32`), the same as `star_hash` in `sky.rs`.
fn star_hash(input: u32) -> u32 {
    var value = input;
    value = value ^ (value >> 16u);
    value = value * 0x7feb352du;
    value = value ^ (value >> 15u);
    value = value * 0x846ca68bu;
    return value ^ (value >> 16u);
}

// The cells of the field of stars along an edge of a face of the cube it is laid on, and how wide a cell is in the cube's own units (-1 to 1 across a face: a quarter turn).
const STAR_CELLS_ACROSS: f32 = 128.0;
const STAR_CHANCE: u32 = 14u;
const STAR_CELL_ANGLE: f32 = 0.012271847;
const QUARTER: f32 = 0.7853982;

// The light of the stars in a direction of the field (a unit vector), for pixels `pixel_angle` radians across: the cell it is in has a star or not, and the dot is drawn round
// where the star is in the cell. The same rule as `star_cell_of` and `star_in_cell` in `sky.rs`.
fn star_colour(direction: vec3<f32>, pixel_angle: f32) -> vec3<f32> {
    let magnitude = abs(direction);
    var axis = 2u;
    if (magnitude.x >= magnitude.y && magnitude.x >= magnitude.z) {
        axis = 0u;
    } else if (magnitude.y >= magnitude.z) {
        axis = 1u;
    }
    // The two axes the cells are laid along are the ones after the face's, round; the face's own is the larger of the three parts.
    var major = magnitude.z;
    var first = direction.x;
    var second = direction.y;
    var positive = direction.z > 0.0;
    if (axis == 0u) {
        major = magnitude.x;
        first = direction.y;
        second = direction.z;
        positive = direction.x > 0.0;
    } else if (axis == 1u) {
        major = magnitude.y;
        first = direction.z;
        second = direction.x;
        positive = direction.y > 0.0;
    }
    let face = 2u * axis + select(0u, 1u, positive);
    // The warp that makes the cells equal in angle.
    let places = clamp(vec2<f32>(atan(first / major), atan(second / major)) / QUARTER * 0.5 + 0.5, vec2<f32>(0.0), vec2<f32>(0.999999)) * STAR_CELLS_ACROSS;
    let cell = vec2<u32>(places);
    let within = places - vec2<f32>(cell);
    let seed = star_hash(star_hash(cell.x + u32(STAR_CELLS_ACROSS) * cell.y) ^ (face * 0x9e3779b9u));
    if ((seed & 0xFFu) >= STAR_CHANCE) {
        return vec3<f32>(0.0);
    }
    let other = star_hash(seed);
    let byte_of = vec4<f32>(f32((seed >> 8u) & 0xFFu), f32((seed >> 16u) & 0xFFu), f32((seed >> 24u) & 0xFFu), f32(other & 0xFFu)) / 255.0;
    let brightness = 0.2 + 0.8 * byte_of.x * byte_of.x * byte_of.x;
    let centre = vec2<f32>(0.2 + 0.6 * byte_of.y, 0.2 + 0.6 * byte_of.z);
    let tint = byte_of.w;
    let colour = vec3<f32>(0.7 + 0.3 * tint, 0.8 + 0.05 * tint, 1.0 - 0.35 * tint);
    // The dot: a pixel or so across, a little more for the bright ones, soft at the edge. (A pixel in cells.)
    let pixel_in_cells = pixel_angle / STAR_CELL_ANGLE;
    let radius = pixel_in_cells * (0.7 + 0.9 * brightness);
    let nearness = 1.0 - smoothstep(0.0, radius, distance(within, centre));
    return colour * brightness * nearness * nearness;
}

// How much of the light that does not come from where a body is lit from its night side still shows.
const BODY_NIGHT: f32 = 0.02;

// The sky `behind` with a body painted over it where the ray `ray` meets it, for pixels `pixel_angle` radians across.
fn with_body(behind: vec3<f32>, ray: vec3<f32>, body: DistantBody, pixel_angle: f32) -> vec3<f32> {
    let direction = body.place.xyz;
    // (The angle from the cross product, as for the sun: exact for small angles.)
    let across = length(cross(ray, direction));
    let along = dot(ray, direction);
    let angle = atan2(across, along);
    let shines = body.color.w > 0.5;
    // A small one is drawn bigger than it is, up to the size of the sun's disc, and none smaller than a point of a few pixels.
    let least = frame.body_count.y * pixel_angle;
    let enlarged = max(body.place.w, min(body.place.w * frame.body_count.z, frame.sun_disc.w));
    let radius = max(enlarged, least);
    var colour = behind;
    if (shines) {
        // The glow round it is the air's, as the sun's is.
        colour = colour + body.color.rgb * frame.heavens.y * 0.5 / (1.0 + (angle / 0.15) * (angle / 0.15));
    }
    let cover = 1.0 - smoothstep(radius - pixel_angle, radius + pixel_angle, angle);
    if (cover <= 0.0) {
        return colour;
    }
    var surface = body.color.rgb;
    if (!shines) {
        // Where on the ball the pixel looks: the middle is one away along its direction, and the radius is the sine of the angle it takes up.
        let size = sin(radius);
        let depth = sqrt(max(size * size - across * across, 0.0));
        let normal = normalize(ray * (along - depth) - direction);
        let lit = BODY_NIGHT + (1.0 - BODY_NIGHT) * max(dot(normal, body.light.xyz), 0.0);
        // A point has no phase: the shading comes in as the body grows into a disc.
        let disc = smoothstep(least, 2.0 * least, enlarged);
        surface = surface * mix(1.0, lit, disc);
        // The air is in front of it: in a blue sky its night side is blue.
        surface = frame.fog_color.rgb + surface * (vec3<f32>(1.0) - frame.fog_color.rgb);
    }
    return mix(colour, surface, cover);
}

@fragment
fn sky_fragment(in: SkyVertex) -> @location(0) vec4<f32> {
    let near = frame.sky_rays * vec4<f32>(in.clip, 1.0, 1.0);
    let ray = normalize(near.xyz / near.w);
    var colour = frame.fog_color.rgb;
    let pixel_angle = frame.heavens.z;
    let sun = frame.sun_direction.xyz;
    // The angle to the sun: from the cross product, which is exact for small angles where an arccosine is not.
    let angle = atan2(length(cross(ray, sun)), dot(ray, sun));
    let glow = frame.sun_disc.rgb * frame.heavens.y * 0.5 / (1.0 + (angle / 0.15) * (angle / 0.15));
    colour = colour + glow;
    if (frame.heavens.x > 0.0) {
        let field = vec3<f32>(dot(frame.star_frame[0].xyz, ray), dot(frame.star_frame[1].xyz, ray), dot(frame.star_frame[2].xyz, ray));
        colour = colour + star_colour(field, pixel_angle) * frame.heavens.x;
    }
    let radius = frame.sun_disc.w;
    // (A sun of no colour is no sun: the disc is not drawn black.)
    let has_sun = step(0.0, max(frame.sun_disc.r, max(frame.sun_disc.g, frame.sun_disc.b)) - 1.0e-6);
    let disc = has_sun * (1.0 - smoothstep(radius - pixel_angle, radius + pixel_angle, angle));
    colour = mix(colour, frame.sun_disc.rgb, disc);
    for (var index = 0u; index < u32(frame.body_count.x); index++) {
        colour = with_body(colour, ray, frame.bodies[index], pixel_angle);
    }
    return vec4<f32>(lifted(colour), 1.0);
}
