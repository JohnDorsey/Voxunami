//! The coarse cells of terrain: what a density field looks like from far away (`docs/specs/lod-spec.md`, 38e).
//!
//! A node of detail level `n` is 32 x 32 x 32 cells of `2^n` voxels each. The field is asked about each cell at footprint `n` (so the features finer than a
//! cell are not in it, as for all coarse sampling): whether the cell is all air or all ground from the bounds over it, and for a cell that is neither
//! how full it is from the field at the middle of its column. The block of a cell and the surface it shows are worked out from the fill of the cells
//! around it, with the layering of [`crate::FieldTerrainGenerator`] (the surface layer under open air, then the subsurface, then the deep) at the resolution of a cell.
//!
//! **This is an approximation.** The cell is not the summary of the fine voxels under it, which would take generating all of them; how far it is from
//! that is measured in `world_view/tests/coarse_agreement.rs`.

use std::cell::RefCell;
use std::collections::HashMap;

use coarse_cells::{CELLS_PER_NODE, CoarseCell, CoarseNode, DRAWN_FILL, NODE_EDGE};
use region_octree::BrickCube;
use voxel_space::{BRICK_EDGE_LENGTH, LevelOfDetail, VoxelBox, VoxelCoordinate};

use crate::density::DensityField;
use crate::generator::{SURFACE_LAYER_DEPTH, SurfaceLayers};

/// Points along an edge of a cell that the field is asked at when the bounds cannot say whether the cell is air or ground.
const SAMPLES_PER_EDGE: i128 = 4;

/// Whether a cube of bricks of a field could show anything (see `TerrainGenerator::may_show`): not if the field is air through the cube at its level of detail and
/// at every finer one, nor if it is ground through the cube and the cube's neighbours, which are as many cubes all round it.
pub fn cube_may_show(field: &dyn DensityField, cube: BrickCube) -> bool {
    let Some(detail) = LevelOfDetail::new(cube.level()) else {
        return true;
    };
    let edge = (cube.edge_length() * BRICK_EDGE_LENGTH as u128) as i128;
    let origin = cube.origin().origin();
    let Some(region) = origin
        .checked_offset(edge - 1, edge - 1, edge - 1)
        .and_then(|high| VoxelBox::new(origin, high))
    else {
        return true;
    };
    if field.bounds_through_finer(&region, detail).upper() <= 0.0 {
        return false;
    }
    let Some(around) = origin
        .checked_offset(-edge, -edge, -edge)
        .zip(origin.checked_offset(2 * edge - 1, 2 * edge - 1, 2 * edge - 1))
        .and_then(|(low, high)| VoxelBox::new(low, high))
    else {
        return true;
    };
    field.bounds_through_finer(&around, detail).lower() <= 0.0
}

/// Whether every voxel of every brick of a cube is air in a field: the bounds of the field over the cube, at full detail, are nowhere above the surface. The same
/// bounds say that a brick is all air when it is generated (`FieldTerrainGenerator::generate_brick`), so a brick of a cube that is air here is made all air, whatever
/// the sampling would say; and `false` when unsure, as for a cube that does not fit in the world.
pub fn cube_is_air(field: &dyn DensityField, cube: BrickCube) -> bool {
    let edge = (cube.edge_length() * BRICK_EDGE_LENGTH as u128) as i128;
    let origin = cube.origin().origin();
    let Some(region) = origin
        .checked_offset(edge - 1, edge - 1, edge - 1)
        .and_then(|high| VoxelBox::new(origin, high))
    else {
        return false;
    };
    field.bounds(&region, LevelOfDetail::FULL_DETAIL).upper() <= 0.0
}

/// The coarse node of a cube of bricks of a field, or `None` for detail level 0 (a node of level 0 is a brick, and a brick is generated).
pub fn coarse_node_of_field(
    field: &dyn DensityField,
    materials: SurfaceLayers,
    cube: BrickCube,
    unlit: u8,
) -> Option<CoarseNode> {
    let sampler = sampler_of(field, cube)?;
    // Ground that the bounds say has ground all round it and over it is the same everywhere, without asking about each of 32,768 cells: the half of the
    // world that is under the other half.
    if sampler.is_sealed_ground() {
        return Some(CoarseNode::uniform(CoarseCell {
            block: materials.deep,
            fill: 255,
            light: unlit,
            exposure: 0,
        }));
    }
    Some(coarse_node_by_cells(&sampler, materials, unlit))
}

/// The same as [`coarse_node_of_field`], asking about every cell (what it was before the shortcut for sealed ground; the tests check them against each other).
#[cfg(any(test, feature = "test-support"))]
pub fn coarse_node_of_field_cell_by_cell(
    field: &dyn DensityField,
    materials: SurfaceLayers,
    cube: BrickCube,
    unlit: u8,
) -> Option<CoarseNode> {
    let sampler = sampler_of(field, cube)?;
    Some(coarse_node_by_cells(&sampler, materials, unlit))
}

/// The fill of every cell of the node of `cube`, found by asking the field about each cell (what coarse nodes are made from; for tests that compare another
/// way of finding the fills with it).
#[cfg(any(test, feature = "test-support"))]
pub fn fills_of_field_cell_by_cell(field: &dyn DensityField, cube: BrickCube) -> Option<Vec<u8>> {
    let sampler = sampler_of(field, cube)?;
    let mut fills = vec![0u8; CELLS_PER_NODE];
    sampler.fill_block([0, 0, 0], NODE_EDGE as i128, &mut fills);
    Some(fills)
}

/// The coarse node of a cube of a field that is the height of a surface ([`DensityField::surface_height`]), found a column of cells at a time: the height at the middle of each
/// of the 32 x 32 columns (and of the ring of columns round them, which the cells beside the node are asked about), and from it how full each cell is, as the share of its
/// voxels that are ground. That is one sample for each column, where asking about every cell takes up to 64 for each cell (`docs/specs/lod-spec.md` 9a: 0.3 ms a node against
/// 18 to 43). The block of a cell and the surface it shows are worked out from the fills as for every node ([`coarse_node_from_fills`]).
///
/// `None` for a brick, for a field that has no height of its own, and for a cube so far out that the middle of a column cannot be told.
pub fn coarse_node_of_surface(
    field: &dyn DensityField,
    materials: SurfaceLayers,
    cube: BrickCube,
    unlit: u8,
) -> Option<CoarseNode> {
    node_of_surface(field, materials, cube, unlit, true)
}

/// The same without the shortcuts for a node that is air all through and one that is ground all through with ground all round it (the tests check them against each other).
#[cfg(any(test, feature = "test-support"))]
pub fn coarse_node_of_surface_without_shortcuts(
    field: &dyn DensityField,
    materials: SurfaceLayers,
    cube: BrickCube,
    unlit: u8,
) -> Option<CoarseNode> {
    node_of_surface(field, materials, cube, unlit, false)
}

fn node_of_surface(
    field: &dyn DensityField,
    materials: SurfaceLayers,
    cube: BrickCube,
    unlit: u8,
    shortcuts: bool,
) -> Option<CoarseNode> {
    let level = cube.level();
    if level == 0 {
        return None;
    }
    let detail = LevelOfDetail::new(level)?;
    let edge = 1i128 << level;
    let origin = cube.origin().origin();
    let node_edge = NODE_EDGE as i128;
    let side = node_edge + 2;
    let middle_of = |origin: i128, column: i128| {
        origin
            .checked_add(column.checked_mul(edge)?)?
            .checked_add(edge / 2)
    };
    let height_of_column = |column_x: i128, column_z: i128| {
        field.surface_height(
            middle_of(origin.x(), column_x)?,
            middle_of(origin.z(), column_z)?,
            detail,
        )
    };

    // The height of the surface in each column of the node and in the ring of columns round it.
    let mut heights = vec![0.0f64; (side * side) as usize];
    let (mut lowest, mut highest) = (f64::INFINITY, f64::NEG_INFINITY);
    for column_z in -1..=node_edge {
        for column_x in -1..=node_edge {
            let height = height_of_column(column_x, column_z)?;
            heights[((column_z + 1) * side + column_x + 1) as usize] = height;
            lowest = lowest.min(height);
            highest = highest.max(height);
        }
    }

    // How full the cell `layer` cells up from the bottom of the node is where the surface is `height` high: the share of its voxels whose middle is under the surface.
    let fill_of = |height: f64, layer: i128| -> u8 {
        let Some(bottom) = layer
            .checked_mul(edge)
            .and_then(|up| origin.y().checked_add(up))
        else {
            return 0;
        };
        let (low, size) = (bottom as f64, edge as f64);
        if height <= low {
            0
        } else if height >= low + size {
            255
        } else {
            (((height - low) / size * 255.0 + 0.5) as u8).clamp(1, 254)
        }
    };

    if shortcuts {
        // Ground that is under the surface all through, all round and over (as far as the layers of the surface look) is the same everywhere; so is air all through.
        let above = (SURFACE_LAYER_DEPTH as i128 + edge - 1) / edge;
        let top_looked_at = (node_edge + above)
            .checked_mul(edge)
            .and_then(|up| origin.y().checked_add(up));
        if top_looked_at.is_some_and(|top| lowest >= top as f64) {
            return Some(CoarseNode::uniform(CoarseCell {
                block: materials.deep,
                fill: 255,
                light: unlit,
                exposure: 0,
            }));
        }
        if highest <= origin.y() as f64 {
            return Some(CoarseNode::uniform(CoarseCell::empty(materials.air, unlit)));
        }
    }

    let mut fills = vec![0u8; CELLS_PER_NODE];
    for column_z in 0..node_edge {
        for column_x in 0..node_edge {
            let height = heights[((column_z + 1) * side + column_x + 1) as usize];
            for layer in 0..node_edge {
                fills[(column_x + 32 * layer + 1024 * column_z) as usize] = fill_of(height, layer);
            }
        }
    }
    if fills.iter().all(|&fill| fill == 0) {
        return Some(CoarseNode::uniform(CoarseCell::empty(materials.air, unlit)));
    }
    let fill_outside = |cell: [i128; 3]| {
        let inside_ring =
            (-1..=node_edge).contains(&cell[0]) && (-1..=node_edge).contains(&cell[2]);
        let height = if inside_ring {
            Some(heights[((cell[2] + 1) * side + cell[0] + 1) as usize])
        } else {
            height_of_column(cell[0], cell[2])
        };
        height.map_or(0, |height| fill_of(height, cell[1]))
    };
    Some(coarse_node_from_fills(
        &fills,
        &fill_outside,
        [0, 1, 0],
        edge,
        materials,
        unlit,
    ))
}

fn sampler_of(field: &dyn DensityField, cube: BrickCube) -> Option<Sampler<'_>> {
    let level = cube.level();
    if level == 0 {
        return None;
    }
    Some(Sampler {
        field,
        detail: LevelOfDetail::new(level)?,
        edge: 1i128 << level,
        origin: cube.origin().origin(),
        halo: RefCell::new(HashMap::new()),
    })
}

fn coarse_node_by_cells(sampler: &Sampler<'_>, materials: SurfaceLayers, unlit: u8) -> CoarseNode {
    let air = materials.air;

    // The fill of every cell of the node, found a block at a time where the bounds say the whole block is air or ground.
    let mut fills = vec![0u8; CELLS_PER_NODE];
    sampler.fill_block([0, 0, 0], NODE_EDGE as i128, &mut fills);
    if fills.iter().all(|&fill| fill == 0) {
        return CoarseNode::uniform(CoarseCell::empty(air, unlit));
    }
    coarse_node_from_fills(
        &fills,
        &|cell| sampler.fill_outside(cell),
        [0, 1, 0],
        sampler.edge,
        materials,
        unlit,
    )
}

/// The cells of a node from how full each of its cells is (`fills`, x fastest, 0 to 255) and how full the cells beside it are (`fill_outside`, by their
/// numbers counted from the node's), for cells `edge` voxels across: the block of a cell (the surface layer with open air over it, the subsurface with less than the depth of the
/// surface layers of ground over it, the deep layer otherwise) and the surface it shows. `up` is the step to the cell over a cell: the layers look along it, outward.
pub fn coarse_node_from_fills(
    fills: &[u8],
    fill_outside: &dyn Fn([i128; 3]) -> u8,
    up: [i128; 3],
    edge: i128,
    materials: SurfaceLayers,
    unlit: u8,
) -> CoarseNode {
    let air = materials.air;
    // Cells are numbered within a few of the node's 32 along each axis, so `i32` arithmetic does; what lies beyond the node is asked in `i128`, as the caller numbers it.
    let up = up.map(|component| component as i32);
    let index =
        |[x, y, z]: [i32; 3]| x as usize + NODE_EDGE * (y as usize + NODE_EDGE * z as usize);
    // What a cell is, inside the node or beside it.
    let fill_at = |cell: [i32; 3]| {
        if cell
            .iter()
            .all(|&component| (0..NODE_EDGE as i32).contains(&component))
        {
            fills[index(cell)]
        } else {
            fill_outside(cell.map(i128::from))
        }
    };
    // A cell is up to 2^116 voxels across. What a cell covers is only compared with the depth of the surface layer, a few voxels of full cells, so a cell wider than 2^48 voxels
    // counts as that wide: the comparisons come out the same.
    let width_counted = u64::try_from(edge).map_or(u64::MAX >> 16, |edge| edge.min(u64::MAX >> 16));
    let layers_deep = SURFACE_LAYER_DEPTH as u64 * 255;

    let mut cells = Vec::with_capacity(CELLS_PER_NODE);
    for z in 0..NODE_EDGE as i32 {
        for y in 0..NODE_EDGE as i32 {
            for x in 0..NODE_EDGE as i32 {
                let cell = [x, y, z];
                let at = index(cell);
                let fill = fills[at];
                if fill == 0 {
                    cells.push(CoarseCell::empty(air, unlit));
                    continue;
                }
                // The surface: a cell with air in it as well as ground has the ground's surface inside it (one face, as for flat ground), and a face
                // for each side that has air (a cell that is not drawn) against it is surface too; the most of the two.
                let mixed = fill < 254;
                let exposure = {
                    // (A cell away from the node's faces has all six beside it in the node: read straight from the fills, without asking of each whether it is.)
                    let within = |component: i32| (1..NODE_EDGE as i32 - 1).contains(&component);
                    let open_sides = if within(x) && within(y) && within(z) {
                        let row = NODE_EDGE;
                        let layer = NODE_EDGE * NODE_EDGE;
                        [at - 1, at + 1, at - row, at + row, at - layer, at + layer]
                            .iter()
                            .filter(|&&beside| fills[beside] < DRAWN_FILL)
                            .count() as u32
                    } else {
                        [
                            [-1, 0, 0],
                            [1, 0, 0],
                            [0, -1, 0],
                            [0, 1, 0],
                            [0, 0, -1],
                            [0, 0, 1],
                        ]
                        .iter()
                        .filter(|step| {
                            fill_at([x + step[0], y + step[1], z + step[2]]) < DRAWN_FILL
                        })
                        .count() as u32
                    };
                    let inside = if mixed { 1 } else { 0 };
                    open_sides.max(inside) * CoarseCell::EXPOSURE_ONE
                };
                // The layers: the surface layer if there is open air over the cell, the subsurface if the ground over it is less than the depth of the surface layer,
                // else the deep layer. (The ground over it is counted in voxels, from the fill of the cells above.)
                let mut covered = 0u64;
                let over_the_cell = [x + up[0], y + up[1], z + up[2]];
                let mut above = over_the_cell;
                while covered < layers_deep {
                    let over = fill_at(above);
                    if over < DRAWN_FILL {
                        break;
                    }
                    covered += width_counted * u64::from(over);
                    above = [above[0] + up[0], above[1] + up[1], above[2] + up[2]];
                }
                // A cell with air in it that has air over it, or a cell the ground goes through, is the top of the ground: the surface layer.
                let block = if covered == 0 || (mixed && fill_at(over_the_cell) < 254) {
                    materials.surface
                } else if covered < layers_deep {
                    materials.subsurface
                } else {
                    materials.deep
                };
                cells.push(CoarseCell {
                    block,
                    fill,
                    light: unlit,
                    exposure,
                });
            }
        }
    }
    CoarseNode::from_cells(cells)
}

struct Sampler<'a> {
    field: &'a dyn DensityField,
    detail: LevelOfDetail,
    /// Voxels along an edge of a cell.
    edge: i128,
    /// The lowest corner of the node.
    origin: VoxelCoordinate,
    /// Cells beside the node that were asked about.
    halo: RefCell<HashMap<[i128; 3], u8>>,
}

impl Sampler<'_> {
    /// The box of `size` cells along an edge whose lowest cell is `cell` (numbered from the node's), if the world has the room for it.
    fn region(&self, cell: [i128; 3], size: i128) -> Option<VoxelBox> {
        let low = self.origin.checked_offset(
            cell[0] * self.edge,
            cell[1] * self.edge,
            cell[2] * self.edge,
        )?;
        let high = low.checked_offset(
            size * self.edge - 1,
            size * self.edge - 1,
            size * self.edge - 1,
        )?;
        VoxelBox::new(low, high)
    }

    /// Whether the bounds say that all of the node, the cells round it, and the cells over it that the layers of the surface look at, are ground: then every
    /// cell of the node is the deep layer, whole and with no surface.
    fn is_sealed_ground(&self) -> bool {
        // The layers look up until the ground over a cell is as deep as the surface layer.
        let above = (SURFACE_LAYER_DEPTH as i128 + self.edge - 1) / self.edge;
        let low = self
            .origin
            .checked_offset(-self.edge, -self.edge, -self.edge);
        let high = self.origin.checked_offset(
            (NODE_EDGE as i128 + 1) * self.edge - 1,
            (NODE_EDGE as i128 + above) * self.edge - 1,
            (NODE_EDGE as i128 + 1) * self.edge - 1,
        );
        let Some(region) = low
            .zip(high)
            .and_then(|(low, high)| VoxelBox::new(low, high))
        else {
            return false;
        };
        self.field.bounds(&region, self.detail).lower() > 0.0
    }

    /// Fills `out` (the fills of the node, x fastest) for the block of `size` cells along an edge from `base`: all of it at once where the bounds say
    /// the whole block is air or ground, and a cell at a time otherwise.
    fn fill_block(&self, base: [i128; 3], size: i128, out: &mut [u8]) {
        let set = |value: u8, out: &mut [u8]| {
            for z in base[2]..base[2] + size {
                for y in base[1]..base[1] + size {
                    let row = (base[0] + 32 * y + 1024 * z) as usize;
                    out[row..row + size as usize].fill(value);
                }
            }
        };
        if size == 1 {
            let value = self.fill_of_cell(base);
            set(value, out);
            return;
        }
        let Some(region) = self.region(base, size) else {
            set(0, out);
            return;
        };
        let bounds = self.field.bounds(&region, self.detail);
        if bounds.upper() <= 0.0 {
            set(0, out);
        } else if bounds.lower() > 0.0 {
            set(255, out);
        } else {
            let half = size / 2;
            for z in 0..2 {
                for y in 0..2 {
                    for x in 0..2 {
                        self.fill_block(
                            [base[0] + x * half, base[1] + y * half, base[2] + z * half],
                            half,
                            out,
                        );
                    }
                }
            }
        }
    }

    /// The fill of a cell beside the node, remembered.
    fn fill_outside(&self, cell: [i128; 3]) -> u8 {
        if let Some(&fill) = self.halo.borrow().get(&cell) {
            return fill;
        }
        let fill = self.fill_of_cell(cell);
        self.halo.borrow_mut().insert(cell, fill);
        fill
    }

    /// How full one cell is, 0 to 255: 0 if the bounds say it is all air and 255 if they say it is all ground; for a cell that is neither, the share of a
    /// lattice of points in it where the field says ground (1 to 254 if some are and some are not).
    fn fill_of_cell(&self, cell: [i128; 3]) -> u8 {
        let Some(region) = self.region(cell, 1) else {
            return 0;
        };
        let bounds = self.field.bounds(&region, self.detail);
        if bounds.upper() <= 0.0 {
            return 0;
        }
        if bounds.lower() > 0.0 {
            return 255;
        }
        // The bounds could not say: ask the field at a lattice of points in the cell, SAMPLES_PER_EDGE along each edge, each in the voxel that holds the
        // middle of its share of the cell. The share of them that are ground is the fill (so a surface that crosses the cell at a slant is a fill
        // between the extremes, which the middle of the cell alone would not give).
        let mut ground = 0u32;
        for z in 0..SAMPLES_PER_EDGE {
            for y in 0..SAMPLES_PER_EDGE {
                for x in 0..SAMPLES_PER_EDGE {
                    let at = |sample: i128, origin: i128| {
                        origin + (2 * sample + 1) * self.edge / (2 * SAMPLES_PER_EDGE)
                    };
                    let position = VoxelCoordinate::try_new(
                        at(x, region.min().x()),
                        at(y, region.min().y()),
                        at(z, region.min().z()),
                    );
                    if position.is_ok_and(|position| self.field.sample(position, self.detail) > 0.0)
                    {
                        ground += 1;
                    }
                }
            }
        }
        let total = (SAMPLES_PER_EDGE * SAMPLES_PER_EDGE * SAMPLES_PER_EDGE) as u32;
        match ground {
            0 => 0,
            count if count == total => 255,
            count => (((count * 255 + total / 2) / total) as u8).clamp(1, 254),
        }
    }
}

/// A digest of the cells of a node (FNV-1a over each cell's block, fill, light and exposure, in order), for tests that pin the nodes of a generator.
#[cfg(any(test, feature = "test-support"))]
pub fn node_digest(node: &CoarseNode) -> u64 {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for cell in node.cells() {
        for value in [
            cell.block,
            u32::from(cell.fill),
            u32::from(cell.light),
            cell.exposure,
        ] {
            for byte in value.to_le_bytes() {
                state ^= u64::from(byte);
                state = state.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use voxel_space::{BRICK_COORDINATE_MINIMUM, BrickCoordinate, VoxelBox};

    use super::*;
    use crate::interval::Interval;

    const AIR: u32 = 0;
    const STONE: u32 = 1;
    const DIRT: u32 = 2;
    const GRASS: u32 = 3;
    const UNLIT: u8 = 9;

    fn materials() -> SurfaceLayers {
        SurfaceLayers {
            air: AIR,
            deep: STONE,
            subsurface: DIRT,
            surface: GRASS,
        }
    }

    /// Flat ground: solid below `height` (a voxel is ground when its middle is below it). The field changes by 1 for each voxel of height.
    #[derive(Debug)]
    struct Flat(f64);

    impl DensityField for Flat {
        fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
            self.0 - (position.y() as f64 + 0.5)
        }

        fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
            Interval::new(
                self.0 - (region.max().y() as f64 + 0.5),
                self.0 - (region.min().y() as f64 + 0.5),
            )
        }

        fn bounds_through_finer(&self, region: &VoxelBox, footprint: LevelOfDetail) -> Interval {
            self.bounds(region, footprint)
        }
    }

    fn node(field: &dyn DensityField, brick: [i128; 3], level: u8) -> Option<CoarseNode> {
        let cube =
            BrickCube::new(BrickCoordinate::new(brick[0], brick[1], brick[2]), level).unwrap();
        coarse_node_of_field(field, materials(), cube, UNLIT)
    }

    fn cell(node: &CoarseNode, x: u8, y: u8, z: u8) -> CoarseCell {
        node.cell(voxel_space::LocalVoxelIndex::new(x, y, z))
    }

    /// Every node of this field that is wholly ground or wholly air or not, at levels 1 to 6 over a stretch of bricks: the shortcut for sealed ground gives
    /// what asking about every cell gives.
    fn assert_the_shortcut_changes_nothing(
        field: &dyn DensityField,
        bricks: std::ops::Range<i128>,
        at_least_solid: usize,
    ) {
        let mut sealed = 0;
        for level in 1..=6u8 {
            let edge = 1i128 << level;
            let aligned = |range: &std::ops::Range<i128>| {
                (range.start.div_euclid(edge)..=(range.end.div_euclid(edge))).map(move |n| n * edge)
            };
            for x in aligned(&bricks) {
                for y in aligned(&bricks) {
                    for z in aligned(&bricks) {
                        let cube = BrickCube::new(BrickCoordinate::new(x, y, z), level).unwrap();
                        let quick = coarse_node_of_field(field, materials(), cube, UNLIT);
                        let slow =
                            coarse_node_of_field_cell_by_cell(field, materials(), cube, UNLIT);
                        assert_eq!(quick, slow, "{cube:?}");
                        sealed += usize::from(
                            quick
                                .as_ref()
                                .and_then(CoarseNode::uniform_cell)
                                .is_some_and(|cell| cell.fill == 255),
                        );
                    }
                }
            }
        }
        assert!(
            sealed >= at_least_solid,
            "only {sealed} nodes were solid to the end"
        );
    }

    #[test]
    fn the_shortcut_for_ground_with_ground_all_round_it_changes_nothing_on_flat_ground_a_step_and_a_bubble()
     {
        assert_the_shortcut_changes_nothing(&Flat(50.0), -6..6, 10);
        assert_the_shortcut_changes_nothing(&Flat(77.3), -6..6, 10);
        // The ground reaching to just over the top of a node: the layers of the surface are in the node.
        for height in [64.5, 66.0, 67.5, 130.0] {
            assert_the_shortcut_changes_nothing(&Flat(height), -6..6, 10);
        }
        #[derive(Debug)]
        struct Step;
        impl DensityField for Step {
            fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
                let height = if position.x() < 0 { 100.0 } else { 40.0 };
                height - (position.y() as f64 + 0.5)
            }
            fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
                let (low, high): (f64, f64) = (
                    if region.min().x() < 0 { 100.0 } else { 40.0 },
                    if region.max().x() < 0 { 100.0 } else { 40.0 },
                );
                Interval::new(
                    low.min(high) - (region.max().y() as f64 + 0.5),
                    low.max(high) - (region.min().y() as f64 + 0.5),
                )
            }
        }
        assert_the_shortcut_changes_nothing(&Step, -6..6, 10);
        // A slab of ground in the air: the cells under and over it are air.
        #[derive(Debug)]
        struct Slab {
            low: f64,
            high: f64,
        }
        impl DensityField for Slab {
            fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
                let y = position.y() as f64 + 0.5;
                (y - self.low).min(self.high - y)
            }
            fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
                let (bottom, top) = (region.min().y() as f64 + 0.5, region.max().y() as f64 + 0.5);
                let value = |y: f64| (y - self.low).min(self.high - y);
                let middle = (self.low + self.high) / 2.0;
                let upper = if (bottom..=top).contains(&middle) {
                    (self.high - self.low) / 2.0
                } else {
                    value(bottom).max(value(top))
                };
                Interval::new(value(bottom).min(value(top)), upper)
            }
        }
        assert_the_shortcut_changes_nothing(
            &Slab {
                low: 64.0,
                high: 300.0,
            },
            -6..6,
            0,
        );
        assert_the_shortcut_changes_nothing(
            &Slab {
                low: 63.0,
                high: 129.0,
            },
            -6..6,
            0,
        );
        assert_the_shortcut_changes_nothing(
            &Bubble {
                centre: [1000.0, 1000.0, 1000.0],
                radius: 300.0,
            },
            -6..6,
            10,
        );
    }

    #[test]
    fn a_node_the_bubble_comes_up_to_is_not_taken_for_sealed_ground() {
        // Ground but for a ball of air that reaches into the cell beside the node: the cell that has air beside it has a surface.
        let field = Bubble {
            centre: [-10.0, 16.0, 16.0],
            radius: 10.0,
        };
        let cube = BrickCube::new(BrickCoordinate::new(0, 0, 0), 1).unwrap();
        let found = coarse_node_of_field(&field, materials(), cube, UNLIT).unwrap();
        assert!(found.uniform_cell().is_none(), "the node is not uniform");
        assert_eq!(
            Some(found),
            coarse_node_of_field_cell_by_cell(&field, materials(), cube, UNLIT)
        );
    }

    fn cube_at(origin: [i128; 3], level: u8) -> BrickCube {
        BrickCube::new(BrickCoordinate::new(origin[0], origin[1], origin[2]), level).unwrap()
    }

    /// Ground between two planes across one axis: a voxel is ground where the middle of it is between `low` and `high` along the axis, and air above and below.
    #[derive(Debug)]
    struct Plate {
        axis: usize,
        low: f64,
        high: f64,
    }

    impl Plate {
        fn at(&self, middle: f64) -> f64 {
            (middle - self.low).min(self.high - middle)
        }
    }

    impl DensityField for Plate {
        fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
            let along = [position.x(), position.y(), position.z()][self.axis];
            self.at(along as f64 + 0.5)
        }

        fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
            let (low, high) = (region.min(), region.max());
            let first = [low.x(), low.y(), low.z()][self.axis] as f64 + 0.5;
            let last = [high.x(), high.y(), high.z()][self.axis] as f64 + 0.5;
            let middle = (self.low + self.high) / 2.0;
            let upper = if (first..=last).contains(&middle) {
                (self.high - self.low) / 2.0
            } else {
                self.at(first).max(self.at(last))
            };
            Interval::new(self.at(first).min(self.at(last)), upper)
        }

        fn bounds_through_finer(&self, region: &VoxelBox, footprint: LevelOfDetail) -> Interval {
            self.bounds(region, footprint)
        }
    }

    #[test]
    fn a_cube_is_judged_by_every_voxel_of_it_and_by_all_the_room_round_it_on_every_axis_and_both_sides()
     {
        for axis in 0..3 {
            let along = |count: i128| {
                let mut origin = [0i128; 3];
                origin[axis] = count;
                origin
            };
            let plate = |low, high| Plate { axis, low, high };
            // The only ground is the last row of voxels of the brick at the origin: that is something to show.
            assert!(
                cube_may_show(&plate(31.0, 32.0), cube_at(along(0), 0)),
                "axis {axis}"
            );
            // Ground through the brick above it, and through the ones beyond, with air under it: its underside is seen.
            assert!(
                cube_may_show(&plate(32.0, 200.0), cube_at(along(1), 0)),
                "axis {axis}"
            );
            // The same with the air over it.
            assert!(
                cube_may_show(&plate(-200.0, 64.0), cube_at(along(1), 0)),
                "axis {axis}"
            );
            // Ground all through the room, and not a thing to show.
            assert!(
                !cube_may_show(&plate(-200.0, 200.0), cube_at(along(1), 0)),
                "axis {axis}"
            );
        }
    }

    #[test]
    fn a_cliff_that_faces_either_way_is_seen_from_the_cubes_of_the_high_side_whichever_side_that_is()
     {
        // Ground 300 high on one side of a plane across x or z and 40 high on the other: a cube of the high side from height 0 to 127 is ground all through, with ground
        // above and below it, and has air beside it across the plane (over 40).
        #[derive(Debug)]
        struct Cliff {
            axis: usize,
            high_side_is_positive: bool,
        }
        impl Cliff {
            fn height(&self, along: i128) -> f64 {
                if (along >= 0) == self.high_side_is_positive {
                    300.0
                } else {
                    40.0
                }
            }
        }
        impl DensityField for Cliff {
            fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
                let along = [position.x(), position.y(), position.z()][self.axis];
                self.height(along) - (position.y() as f64 + 0.5)
            }
            fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
                let (low, high) = (region.min(), region.max());
                let first = self.height([low.x(), low.y(), low.z()][self.axis]);
                let last = self.height([high.x(), high.y(), high.z()][self.axis]);
                Interval::new(
                    first.min(last) - (high.y() as f64 + 0.5),
                    first.max(last) - (low.y() as f64 + 0.5),
                )
            }
            fn bounds_through_finer(
                &self,
                region: &VoxelBox,
                footprint: LevelOfDetail,
            ) -> Interval {
                self.bounds(region, footprint)
            }
        }
        for axis in [0usize, 2] {
            for high_side_is_positive in [false, true] {
                let cliff = Cliff {
                    axis,
                    high_side_is_positive,
                };
                // A level 2 cube is 128 voxels: the one from 0 to 127 along the axis is on the positive side, the one from -128 to -1 on the negative.
                let high_side = if high_side_is_positive { 0 } else { -4 };
                let mut origin = [0i128; 3];
                origin[axis] = high_side;
                // Heights 0 to 127 (the cube is ground all through, as are the cubes over and under it), against the plane: across it the ground is only 40 high.
                origin[1] = 0;
                assert!(
                    cube_may_show(&cliff, cube_at(origin, 2)),
                    "axis {axis}, high side positive {high_side_is_positive}"
                );
                // Two cubes further from the plane on the high side, there is ground all round it.
                origin[axis] = if high_side_is_positive { 8 } else { -12 };
                assert!(
                    !cube_may_show(&cliff, cube_at(origin, 2)),
                    "axis {axis}, high side positive {high_side_is_positive}"
                );
            }
        }
    }

    #[test]
    fn a_cube_is_judged_at_its_own_level_of_detail_and_every_finer_one() {
        // A field whose ground is at 20 from detail level 4 up (a coarse octave that is there when the finer ones are dropped), and at 0 below that: a cube of
        // 512 voxels at level 4 has ground in it at its own level, which the finest level does not show.
        #[derive(Debug)]
        struct Raised;
        impl Raised {
            fn height(footprint: LevelOfDetail) -> f64 {
                if footprint.level() >= 4 { 20.0 } else { 0.0 }
            }
        }
        impl DensityField for Raised {
            fn sample(&self, position: VoxelCoordinate, footprint: LevelOfDetail) -> f64 {
                Self::height(footprint) - (position.y() as f64 + 0.5)
            }
            fn bounds(&self, region: &VoxelBox, footprint: LevelOfDetail) -> Interval {
                let height = Self::height(footprint);
                Interval::new(
                    height - (region.max().y() as f64 + 0.5),
                    height - (region.min().y() as f64 + 0.5),
                )
            }
            fn bounds_through_finer(
                &self,
                region: &VoxelBox,
                footprint: LevelOfDetail,
            ) -> Interval {
                (0..=footprint.level())
                    .map(|level| self.bounds(region, LevelOfDetail::new(level).unwrap()))
                    .reduce(Interval::hull)
                    .unwrap()
            }
        }
        assert!(cube_may_show(&Raised, cube_at([0, 0, 0], 4)));
        // At the finest levels it is air, as bounds at level 0 say.
        assert!(!cube_may_show(&Raised, cube_at([0, 0, 0], 3)));
    }

    #[test]
    fn a_cube_of_flat_ground_may_show_something_only_if_the_surface_or_the_air_is_in_it_or_beside_it()
     {
        let field = Flat(100.0);
        // Level 2: cubes of 4 bricks, 128 voxels. The ground reaches 100, so the cube from voxel 0 to 127 holds the surface, the one above it (128 to 255) is all air.
        assert!(cube_may_show(&field, cube_at([0, 0, 0], 2)));
        assert!(!cube_may_show(&field, cube_at([0, 4, 0], 2)), "air");
        assert!(!cube_may_show(&field, cube_at([0, 40, 0], 2)), "air");
        // The cube from -128 to -1 has the surface in the cube above it: ground that has air one cube away is not buried.
        assert!(cube_may_show(&field, cube_at([0, -4, 0], 2)));
        // The one from -256 to -129 has ground all round it (the cube above is -128 to -1, below the surface).
        assert!(!cube_may_show(&field, cube_at([0, -8, 0], 2)), "buried");
        assert!(!cube_may_show(&field, cube_at([-12, -80, 40], 2)), "buried");
        // Sideways it is the same all along.
        assert!(cube_may_show(&field, cube_at([36, 0, -20], 2)));
        // A brick is a cube too.
        assert!(cube_may_show(&field, cube_at([3, 2, 3], 0)));
        assert!(!cube_may_show(&field, cube_at([3, 20, 3], 0)));
        assert!(!cube_may_show(&field, cube_at([3, -20, 3], 0)));
        // At the edges: a voxel is air when the middle of it is at the surface or over it. With the surface at the middle of the lowest voxels of a brick, all of it is air.
        assert!(!cube_may_show(&Flat(32.5), cube_at([0, 1, 0], 0)));
        assert!(cube_may_show(&Flat(33.5), cube_at([0, 1, 0], 0)));
        // And a brick is buried when the whole cube round it is ground: not when the middle of the top voxel of that is at the surface, which is air.
        assert!(cube_may_show(&Flat(-0.5), cube_at([0, -2, 0], 0)));
        assert!(!cube_may_show(&Flat(0.5), cube_at([0, -2, 0], 0)));
        // A cube so far off that the room round it is not in the world may show something (the same cube a long way in from the end is buried).
        let buried = |x: i128| BrickCube::containing(BrickCoordinate::new(x, -(1 << 41), 0), 40);
        assert!(!cube_may_show(&field, buried(0)));
        assert!(cube_may_show(
            &field,
            buried(voxel_space::BRICK_COORDINATE_MAXIMUM)
        ));
    }

    #[test]
    fn a_cube_of_any_level_up_to_the_coarsest_is_judged_like_one_of_the_levels_below() {
        let field = Flat(100.0);
        for level in [41u8, 63, 64, 65, 80, 100, 113] {
            let edge = 1i128 << level;
            // The surface is in the cube that has the origin in its lowest corner; the cube over it is air, the cube under it is buried (the room round it is
            // ground), and the one two under it is buried too.
            assert!(cube_may_show(&field, cube_at([0, 0, 0], level)), "{level}");
            assert!(
                !cube_may_show(&field, cube_at([0, edge, 0], level)),
                "{level} air"
            );
            assert!(
                cube_may_show(&field, cube_at([0, -edge, 0], level)),
                "{level} next to the surface"
            );
            assert!(
                !cube_may_show(&field, cube_at([0, -2 * edge, 0], level)),
                "{level} buried"
            );
        }
    }

    /// The node of flat ground at height 0 for the cube of `level` right under it (ground all through, air over it): the cells under the surface and the top row.
    fn node_just_under_flat_ground(level: u8) -> CoarseNode {
        node(&Flat(0.0), [0, -(1i128 << level), 0], level).unwrap()
    }

    #[test]
    fn the_layers_of_ground_are_as_deep_as_they_are_at_every_level_from_2_to_115() {
        // Grass on the top row (open air over it), stone under (a cell is deeper than the 4 voxels of the surface layer from level 2 up): the same node at every
        // level, including those where a cell is wider than a `u64` can count (the depth of ground over a cell was once counted in one).
        let expected = node_digest(&node_just_under_flat_ground(2));
        for level in 2..=115u8 {
            let found = node_just_under_flat_ground(level);
            for (x, z) in [(0, 0), (13, 31), (31, 5)] {
                for y in 0..31 {
                    let below = cell(&found, x, y, z);
                    assert_eq!(
                        (below.block, below.fill),
                        (STONE, 255),
                        "level {level} row {y}"
                    );
                }
                let top = cell(&found, x, 31, z);
                assert_eq!((top.block, top.fill), (GRASS, 255), "level {level} top row");
            }
            // (At level 115 the node reaches the end of the world on the x and z axes, where the cells beside it are not there: air, and so more surface at the
            // edge of the node; the layers above are the same.)
            if level < 115 {
                assert_eq!(node_digest(&found), expected, "level {level}");
            }
        }
    }

    #[test]
    fn a_cell_the_surface_goes_through_is_half_full_at_every_level_up_to_the_coarsest_that_has_room()
     {
        // The surface at the middle of the fourth row of cells (from the bottom of the node at the origin): three rows of ground, a row half full with grass on it,
        // then air. Cells scale with the level and the answer must not.
        let expected = node_digest(&node(&Flat(3.5 * 32.0), [0, 0, 0], 5).unwrap());
        for level in 5..=115u8 {
            let height = 3.5 * (1u128 << level) as f64;
            let found = node(&Flat(height), [0, 0, 0], level).unwrap();
            for y in 0..3 {
                let below = cell(&found, 7, y, 9);
                assert_eq!(
                    (below.block, below.fill),
                    (STONE, 255),
                    "level {level} row {y}"
                );
            }
            let through = cell(&found, 7, 3, 9);
            assert_eq!((through.block, through.fill), (GRASS, 128), "level {level}");
            assert_eq!(cell(&found, 7, 4, 9).fill, 0, "level {level} row 4");
            assert_eq!(cell(&found, 7, 31, 9).fill, 0, "level {level} top");
            // (Not at level 115, where the node reaches the end of the world and the cells beyond it are air.)
            if level < 115 {
                assert_eq!(node_digest(&found), expected, "level {level}");
            }
        }
    }

    #[test]
    fn the_node_of_the_whole_world_is_flat_ground_with_the_surface_in_its_middle() {
        // The root cube: 32 cells of 2^116 voxels. The surface (height 100) is in the cell row just over the middle, so the lower half of the node is ground
        // and the upper half air, and no cell is mixed more than the one the surface is in.
        let found = node(&Flat(100.0), [BRICK_COORDINATE_MINIMUM; 3], 116).unwrap();
        assert_eq!(cell(&found, 3, 15, 3).fill, 255);
        assert_eq!(cell(&found, 3, 16, 3).fill, 0);
        assert_eq!(
            node(&Flat(100.0), [BRICK_COORDINATE_MINIMUM; 3], 116),
            coarse_node_of_field_cell_by_cell(
                &Flat(100.0),
                materials(),
                cube_at([BRICK_COORDINATE_MINIMUM; 3], 116),
                UNLIT
            )
        );
    }

    #[test]
    fn what_a_cube_that_is_air_holds_nothing_but_air_in_every_brick_at_every_level() {
        use crate::generator::TerrainGenerator;
        use crate::test_support::{RollingHillsSettings, rolling_hills};
        use voxel_grid::test_support::StandardTestLayout;
        let fixture = StandardTestLayout::default();
        let is_air_brick = |generator: &dyn TerrainGenerator, brick: BrickCoordinate| {
            generator
                .generate_brick(&fixture.layout, brick)
                .channel(fixture.material)
                .uniform_value()
                == Some(AIR)
        };
        let (mut said_air, mut not_said_air) = (0, 0);
        let (mut air_bricks, mut air_bricks_said) = (0, 0);
        for caves in [false, true] {
            let settings = RollingHillsSettings {
                cave_half_thickness: if caves { 0.08 } else { 0.0 },
                ..RollingHillsSettings::for_one_metre_voxels(2024)
            };
            let generator = rolling_hills(settings, fixture.material, materials());
            for level in 0..=3u8 {
                let width = 1i128 << level;
                // Cubes from well under the surface (near 64 voxels, hills 100 either way) to well over it, in 9 by 9 columns. Only the cubes that say they are air have their
                // bricks made, which is cheap (a brick of air is made without sampling), so a cube that says it is air and has ground in it is found wherever the surface is.
                for x in 0..9 {
                    for z in 0..9 {
                        for y in -12..14 {
                            let cube = cube_at([x * width * 3, y * width, z * width * 5], level);
                            if !generator.is_air(cube) {
                                not_said_air += 1;
                                continue;
                            }
                            said_air += 1;
                            let edge = cube.edge_length() as i128;
                            let origin = cube.origin();
                            for bx in 0..edge {
                                for by in 0..edge {
                                    for bz in 0..edge {
                                        let brick = BrickCoordinate::new(
                                            origin.x() + bx,
                                            origin.y() + by,
                                            origin.z() + bz,
                                        );
                                        assert!(
                                            is_air_brick(&generator, brick),
                                            "{cube:?} is air and {brick:?} is not"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                // How much of the air it says: of the bricks that are air (a few columns of them, as making the bricks of ground costs), most are said to be. It says air only
                // when sure, so one that is not said is no mistake; the bounds are tight enough to say it of nearly all of them.
                if level == 0 {
                    for x in 0..3 {
                        for z in 0..3 {
                            for y in -12..14 {
                                let cube = cube_at([x * 2, y, z * 2], 0);
                                if is_air_brick(&generator, cube.origin()) {
                                    air_bricks += 1;
                                    air_bricks_said += usize::from(generator.is_air(cube));
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            said_air > 1000 && not_said_air > 1000,
            "{said_air} cubes of air and {not_said_air} others"
        );
        assert!(
            air_bricks > 100 && air_bricks_said * 10 >= air_bricks * 9,
            "{air_bricks_said} of {air_bricks} bricks of air were said to be"
        );
    }

    #[test]
    fn what_a_cube_that_may_show_nothing_holds_is_air_or_stone_all_through_at_every_level() {
        use crate::generator::TerrainGenerator;
        use crate::test_support::{RollingHillsSettings, rolling_hills};
        use voxel_grid::test_support::StandardTestLayout;
        let fixture = StandardTestLayout::default();
        let mut pruned = 0;
        let mut kept = 0;
        for caves in [false, true] {
            let settings = RollingHillsSettings {
                cave_half_thickness: if caves { 0.08 } else { 0.0 },
                ..RollingHillsSettings::for_one_metre_voxels(2024)
            };
            let generator = rolling_hills(settings, fixture.material, materials());
            for level in 0..=3u8 {
                let width = 1i128 << level;
                // Cubes from well under the surface (near 64 voxels, hills 100 either way) to well over it.
                for x in 0..3 {
                    for z in 0..3 {
                        for y in -12..14 {
                            let cube = cube_at([x * width * 2, y * width, z * width * 2], level);
                            if generator.may_show(cube) {
                                kept += 1;
                                continue;
                            }
                            pruned += 1;
                            let edge = cube.edge_length() as i128;
                            let origin = cube.origin();
                            for bx in 0..edge {
                                for by in 0..edge {
                                    for bz in 0..edge {
                                        let brick = generator.generate_brick(
                                            &fixture.layout,
                                            BrickCoordinate::new(
                                                origin.x() + bx,
                                                origin.y() + by,
                                                origin.z() + bz,
                                            ),
                                        );
                                        let value = brick.channel(fixture.material).uniform_value();
                                        assert!(
                                            value == Some(AIR) || value == Some(STONE),
                                            "{cube:?} may show nothing and has {value:?} in a brick"
                                        );
                                    }
                                }
                            }
                            if level > 0 {
                                let node = generator.coarse_node(cube, UNLIT).unwrap();
                                let cell = node.uniform_cell();
                                assert!(
                                    cell.is_some_and(|cell| cell.fill == 0
                                        || (cell.fill == 255 && cell.exposure == 0)),
                                    "{cube:?} may show nothing and its node is {node:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(
            pruned > 100 && kept > 100,
            "{pruned} pruned and {kept} kept"
        );
    }

    #[test]
    fn a_brick_is_generated_and_not_summarised_so_detail_level_0_has_no_coarse_node() {
        assert_eq!(node(&Flat(50.0), [0, 0, 0], 0), None);
    }

    #[test]
    fn a_node_wholly_in_the_air_is_one_empty_cell_with_the_light_given() {
        // Level 2: cells of 4 voxels, the node 128 voxels, from y = 128 up (brick y = 4).
        let sky = node(&Flat(50.0), [0, 4, 0], 2).unwrap();
        assert_eq!(sky, CoarseNode::uniform(CoarseCell::empty(AIR, UNLIT)));
    }

    #[test]
    fn a_node_wholly_in_the_ground_is_stone_all_through_and_its_edges_show_surface_only_where_air_is_beside_it()
     {
        // Level 2 node from y = -128 to 0, under ground at 50: deep ground, and nothing but ground above it within the node's own.
        let deep = node(&Flat(50.0), [0, -4, 0], 2).unwrap();
        assert!(
            deep.cells()
                .all(|cell| cell.block == STONE && cell.fill == 255)
        );
        assert_eq!(cell(&deep, 5, 5, 5).exposure, 0);
        // Ground reaching up to 50, over the node's top at 0: the ground is above it too, so it has no surface.
        assert_eq!(cell(&deep, 5, 31, 5).exposure, 0);
    }

    #[test]
    fn flat_ground_is_grass_on_the_cells_the_surface_goes_through_dirt_under_them_to_the_depth_of_the_surface_layer_and_stone_below()
     {
        // Level 1: cells of 2 voxels. Ground up to 65: voxel 64 is the top voxel (its middle, 64.5, is under 65). Brick y = 2 holds voxels 64 to 95;
        // cell y = 0 is voxels 64 and 65: half ground.
        let found = node(&Flat(65.0), [0, 2, 0], 1).unwrap();
        // The node is 64 voxels from y = 64 up (level 1, brick 0..2): cells of 2 voxels, the lowest holding voxels 64 and 65.
        let surface = cell(&found, 8, 0, 8);
        assert_eq!(surface.block, GRASS);
        assert!((100..=160).contains(&surface.fill), "fill {}", surface.fill);
        assert_eq!(surface.exposure, CoarseCell::EXPOSURE_ONE);
        assert_eq!(cell(&found, 8, 1, 8), CoarseCell::empty(AIR, UNLIT));
    }

    #[test]
    fn the_layers_under_the_surface_go_grass_dirt_stone_at_the_resolution_of_the_cells() {
        // Level 1, the node from y = 64 (brick 2): cells of 2 voxels, cell 0 is voxels 64 and 65. Ground to 71: the top ground voxel is 70, in cell 3
        // (voxels 70 and 71), which is half ground.
        let found = node(&Flat(71.0), [0, 2, 0], 1).unwrap();
        assert_eq!(cell(&found, 3, 3, 3).block, GRASS);
        assert_eq!(cell(&found, 3, 4, 3).fill, 0);
        // Under it the ground over a cell is counted: over cell 2 (voxels 68, 69) one voxel of cell 3; over cell 1 (66, 67) two cells and a half
        // more, three voxels in all: still less than the surface layer (4), so dirt. Over cell 0 (64, 65) there are five voxels over it: stone.
        assert_eq!(cell(&found, 3, 2, 3).block, DIRT);
        assert_eq!(cell(&found, 3, 1, 3).block, DIRT);
        assert_eq!(cell(&found, 3, 0, 3).block, STONE);
    }

    #[test]
    fn a_cell_that_has_ground_in_the_first_voxel_of_its_column_and_none_after_is_a_quarter_full_at_level_2()
     {
        // Level 2: cells of 4 voxels. Ground to 65: in the cell of voxels 64 to 67 the first voxel is ground: a quarter.
        let found = node(&Flat(65.0), [0, 0, 0], 2).unwrap();
        // The node from y = 0: cell 16 is voxels 64 to 67.
        let surface = cell(&found, 4, 16, 4);
        assert!((60..=68).contains(&surface.fill), "fill {}", surface.fill);
        assert_eq!(surface.block, GRASS);
    }

    #[test]
    fn the_surface_of_a_slope_and_a_cliff_shows_the_faces_of_the_cells_that_have_air_beside_them() {
        // A step: ground at 100 for x below 0 and at 40 for x from 0 (the field is the larger of the two cut at x = 0; its bounds are wide but sound).
        #[derive(Debug)]
        struct Step;
        impl DensityField for Step {
            fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
                let height = if position.x() < 0 { 100.0 } else { 40.0 };
                height - (position.y() as f64 + 0.5)
            }
            fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
                let (low, high): (f64, f64) = (
                    if region.min().x() < 0 { 100.0 } else { 40.0 },
                    if region.max().x() < 0 { 100.0 } else { 40.0 },
                );
                let top = low.max(high);
                let bottom = low.min(high);
                Interval::new(
                    bottom - (region.max().y() as f64 + 0.5),
                    top - (region.min().y() as f64 + 0.5),
                )
            }
        }
        // Level 1, the node of bricks -2 and -1 along x (voxels -64 to -1, cells of 2) and from y = 0: all of it ground to 100, and the column of cells
        // beside it at x = 32 (voxels 0 and 1) ground to 40. The cell at x = 31, y = 25 (voxels 50 and 51) has air beside it.
        let found = node(&Step, [-2, 0, 0], 1).unwrap();
        let wall = cell(&found, 31, 25, 8);
        assert_eq!(wall.fill, 255);
        // One side of it is air (the cell beside it at x = 16): a face of surface, and the ground above and below it is ground.
        assert_eq!(wall.exposure, CoarseCell::EXPOSURE_ONE);
        // Beside the air, in the open, it is not grass (the ground is over it): dirt or stone.
        assert_ne!(wall.block, GRASS);
    }

    /// Ground everywhere but for a ball of air of this radius (in voxels) round a point: the field is the distance from the point, less the radius.
    #[derive(Debug)]
    struct Bubble {
        centre: [f64; 3],
        radius: f64,
    }

    impl DensityField for Bubble {
        fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
            let at = [position.x(), position.y(), position.z()];
            let distance_squared: f64 = (0..3)
                .map(|axis| {
                    let offset = at[axis] as f64 + 0.5 - self.centre[axis];
                    offset * offset
                })
                .sum();
            distance_squared.sqrt() - self.radius
        }

        fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
            let (low, high) = (region.min(), region.max());
            let (mut nearest_squared, mut farthest_squared) = (0.0f64, 0.0f64);
            for axis in 0..3 {
                let (a, b) = (
                    [low.x(), low.y(), low.z()][axis] as f64 + 0.5 - self.centre[axis],
                    [high.x(), high.y(), high.z()][axis] as f64 + 0.5 - self.centre[axis],
                );
                let near = if a <= 0.0 && b >= 0.0 {
                    0.0
                } else {
                    a.abs().min(b.abs())
                };
                nearest_squared += near * near;
                let far = a.abs().max(b.abs());
                farthest_squared += far * far;
            }
            Interval::new(
                nearest_squared.sqrt() - self.radius,
                farthest_squared.sqrt() - self.radius,
            )
        }
    }

    #[test]
    fn a_cell_with_a_pocket_of_air_in_it_has_a_surface_of_its_own_though_every_cell_beside_it_is_ground()
     {
        // A ball of air a voxel and a half in radius in the middle of the cell at (8, 8, 8) of a node of level 2 (cells of 4 voxels, from voxel 32).
        let bubble = Bubble {
            centre: [
                32.0 * 4.0 + 8.0 * 4.0 + 2.0,
                32.0 * 4.0 + 8.0 * 4.0 + 2.0,
                32.0 * 4.0 + 8.0 * 4.0 + 2.0,
            ],
            radius: 1.5,
        };
        let found = node(&bubble, [4, 4, 4], 2).unwrap();
        let pocket = cell(&found, 8, 8, 8);
        assert!((100..254).contains(&pocket.fill), "fill {}", pocket.fill);
        assert_eq!(pocket.exposure, CoarseCell::EXPOSURE_ONE);
        // The ground round it is ground all through, with no surface.
        assert_eq!(cell(&found, 8, 9, 8).exposure, 0);
        assert_eq!(cell(&found, 7, 8, 8).fill, 255);
    }

    /// Ground below a steep slope: the field falls by 1 for each voxel up and 4 for each voxel along x.
    #[derive(Debug)]
    struct Steep;

    impl DensityField for Steep {
        fn sample(&self, position: VoxelCoordinate, _: LevelOfDetail) -> f64 {
            200.0 - (position.y() as f64 + 0.5) - 4.0 * (position.x() as f64 + 0.5)
        }

        fn bounds(&self, region: &VoxelBox, _: LevelOfDetail) -> Interval {
            Interval::new(
                200.0 - (region.max().y() as f64 + 0.5) - 4.0 * (region.max().x() as f64 + 0.5),
                200.0 - (region.min().y() as f64 + 0.5) - 4.0 * (region.min().x() as f64 + 0.5),
            )
        }
    }

    #[test]
    fn where_the_surface_goes_through_a_cell_and_the_cell_over_it_the_lower_is_still_the_top_of_the_ground_and_is_grass()
     {
        let found = node(&Steep, [0, 0, 0], 2).unwrap();
        let mut seen = 0;
        for x in 0..32u8 {
            for y in 0..31u8 {
                let (below, above) = (cell(&found, x, y, 4), cell(&found, x, y + 1, 4));
                if (128..254).contains(&below.fill) && (128..254).contains(&above.fill) {
                    seen += 1;
                    assert_eq!(below.block, GRASS, "({x}, {y})");
                }
            }
        }
        assert!(
            seen > 0,
            "the slope never went through two cells over each other"
        );
    }

    // ---- The nodes of a field that is the height of a surface, found a column of cells at a time ----

    use crate::density::Heightfield;
    use crate::noise::{Dimensionality, FractalNoise};

    fn hills() -> Heightfield {
        Heightfield::new(
            64.0,
            FractalNoise::standard(2024, Dimensionality::Planar, 7, 6, 40.0, 0.5),
        )
    }

    fn cube_of(brick: [i128; 3], level: u8) -> BrickCube {
        BrickCube::new(BrickCoordinate::new(brick[0], brick[1], brick[2]), level).unwrap()
    }

    fn drawn(cell: &CoarseCell) -> bool {
        cell.fill >= DRAWN_FILL
    }

    #[test]
    fn the_height_a_heightfield_says_is_where_its_samples_turn_from_ground_to_air_and_no_other_field_says_one()
     {
        let field = hills();
        for (x, z) in [(0, 0), (-5, 17), (1_000, -2_000), (123_456, 7)] {
            for level in [0u8, 3, 6] {
                let detail = LevelOfDetail::new(level).unwrap();
                let height = field.surface_height(x, z, detail).unwrap();
                // A voxel is ground when its middle is below the surface.
                let top = (height - 0.5).ceil() as i128;
                for (y, ground) in [
                    (top - 2, true),
                    (top - 1, true),
                    (top, false),
                    (top + 3, false),
                ] {
                    let position = VoxelCoordinate::try_new(x, y, z).unwrap();
                    assert_eq!(
                        field.sample(position, detail) > 0.0,
                        ground,
                        "({x}, {y}, {z}) at level {level}, surface at {height}"
                    );
                }
            }
        }
        assert_eq!(
            Flat(50.0).surface_height(0, 0, LevelOfDetail::FULL_DETAIL),
            None
        );
        // Hills that depend on height are not the height of a surface.
        let caves = Heightfield::new(
            64.0,
            FractalNoise::standard(1, Dimensionality::Volumetric, 5, 2, 1.0, 0.5),
        );
        assert_eq!(caves.surface_height(3, 4, LevelOfDetail::FULL_DETAIL), None);
        assert!(
            coarse_node_of_surface(&Flat(50.0), materials(), cube_of([0, 0, 0], 2), UNLIT)
                .is_none()
        );
    }

    #[test]
    fn a_brick_has_no_node_by_columns_either() {
        assert!(
            coarse_node_of_surface(&hills(), materials(), cube_of([0, 0, 0], 0), UNLIT).is_none()
        );
    }

    #[test]
    fn a_cell_of_flat_ground_is_filled_by_columns_with_the_share_of_its_voxels_that_are_ground_to_within_half_a_voxel()
     {
        for height in [50.0, 77.3, 130.0, 64.0] {
            let field = Heightfield::new(height, FractalNoise::none());
            for level in 1..=5u8 {
                let edge = 1i128 << level;
                for brick_y in (-2..8).map(|n| n * edge) {
                    let cube = cube_of([0, brick_y, 0], level);
                    let node = coarse_node_of_surface(&field, materials(), cube, UNLIT).unwrap();
                    for (index, found) in node.cells().enumerate() {
                        let layer = (index / 32 % 32) as i128;
                        let bottom = brick_y * 32 + layer * edge;
                        // The voxels of the cell that are ground: those whose middle is below the surface.
                        let ground = (((height - 0.5).ceil() as i128) - bottom).clamp(0, edge);
                        let share = ground as f64 / edge as f64 * 255.0;
                        let allowed = 255.0 * 0.5 / edge as f64 + 1.0;
                        assert!(
                            (f64::from(found.fill) - share).abs() <= allowed,
                            "height {height}, level {level}, brick y {brick_y}, cell {index}: {} for {ground} of {edge} voxels",
                            found.fill
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hills_are_drawn_by_columns_in_nearly_every_cell_as_asking_about_every_cell_draws_them() {
        let field = hills();
        let (mut cells_seen, mut cells_differ, mut exposures_differ) = (0usize, 0usize, 0usize);
        let mut nodes = 0;
        for level in 1..=4u8 {
            let edge = 1i128 << level;
            for x in [-2, 0, 3] {
                for z in [-1, 0, 2] {
                    // The bricks from the ground to over the hills: the surface is between 24 and 104 voxels up.
                    for y in (0..=(8 / edge + 1)).map(|n| n * edge) {
                        let cube = cube_of([x * edge, y, z * edge], level);
                        let columns =
                            coarse_node_of_surface(&field, materials(), cube, UNLIT).unwrap();
                        let asked =
                            coarse_node_of_field_cell_by_cell(&field, materials(), cube, UNLIT)
                                .unwrap();
                        if columns.uniform_cell().is_some() && asked.uniform_cell().is_some() {
                            continue;
                        }
                        nodes += 1;
                        for (found, wanted) in columns.cells().zip(asked.cells()) {
                            cells_seen += 1;
                            cells_differ += usize::from(drawn(&found) != drawn(&wanted));
                            exposures_differ +=
                                usize::from((found.exposure > 0) != (wanted.exposure > 0));
                        }
                    }
                }
            }
        }
        println!(
            "{cells_differ} of {cells_seen} cells in {nodes} nodes are drawn differently by columns, {exposures_differ} are exposed differently"
        );
        assert!(nodes > 20, "{nodes} nodes were not uniform");
        // (The spike of lod-spec 9a: 99.3 percent of the cells drawn alike.)
        assert!(
            cells_differ * 200 <= cells_seen,
            "{cells_differ} of {cells_seen} cells in {nodes} nodes are drawn differently"
        );
        // (The surface of the cells at the edges of a node is told by the columns beside the node: left out, a cell of ground at the edge of a node is taken to have air beside it.)
        assert!(
            exposures_differ * 50 <= cells_seen,
            "{exposures_differ} of {cells_seen} cells in {nodes} nodes are exposed differently"
        );
    }

    #[test]
    fn the_shortcuts_for_ground_and_air_all_through_change_nothing_by_columns() {
        let field = hills();
        let (mut solid, mut empty) = (0, 0);
        for level in 1..=6u8 {
            let edge = 1i128 << level;
            for x in [-1, 0, 1] {
                for z in [0, 1] {
                    for y in (-6..=6).map(|n| n * edge) {
                        let cube = cube_of([x * edge, y, z * edge], level);
                        let quick =
                            coarse_node_of_surface(&field, materials(), cube, UNLIT).unwrap();
                        let slow = coarse_node_of_surface_without_shortcuts(
                            &field,
                            materials(),
                            cube,
                            UNLIT,
                        )
                        .unwrap();
                        assert_eq!(quick, slow, "{cube:?}");
                        match quick.uniform_cell() {
                            Some(cell) if cell.fill == 255 => solid += 1,
                            Some(_) => empty += 1,
                            None => {}
                        }
                    }
                }
            }
        }
        assert!(
            solid >= 10 && empty >= 10,
            "{solid} solid and {empty} empty nodes"
        );
    }

    #[test]
    fn the_surface_of_a_hill_is_grass_on_top_with_dirt_under_it_by_columns_and_exposed_where_the_ground_ends()
     {
        let field = hills();
        // A node of level 2 (cells of 4 voxels) over the hills: every column has a top cell that is grass and exposed.
        let node =
            coarse_node_of_surface(&field, materials(), cube_of([0, 0, 0], 2), UNLIT).unwrap();
        let mut tops = 0;
        for z in 0..32u8 {
            for x in 0..32u8 {
                let top = (0..32u8).rev().find(|&y| drawn(&cell(&node, x, y, z)));
                if let Some(top) = top.filter(|&top| top < 31) {
                    tops += 1;
                    let found = cell(&node, x, top, z);
                    assert_eq!(found.block, GRASS, "({x}, {top}, {z})");
                    assert!(found.exposure > 0, "({x}, {top}, {z})");
                    if top > 0 {
                        assert_ne!(cell(&node, x, top - 1, z).block, AIR);
                    }
                }
            }
        }
        assert!(tops > 500, "{tops} columns had a top inside the node");
    }

    use super::node_digest as digest;

    #[test]
    fn the_coarse_nodes_of_rolling_hills_are_pinned() {
        // Like the bricks of a generator, its coarse nodes are not to change once there is a recording of them (a replay must draw the same
        // picture). These two are the fingerprint: if this fails, add a new generator version instead of changing the output. Windows and Linux agree.
        let fixture = voxel_grid::test_support::StandardTestLayout::default();
        let generator = crate::test_support::rolling_hills(
            crate::test_support::RollingHillsSettings::for_one_metre_voxels(2024),
            fixture.material,
            materials(),
        );
        let digests: Vec<u64> = [([8, 0, -8], 3u8), ([64, 0, 64], 6)]
            .into_iter()
            .map(|(origin, level)| {
                let cube =
                    BrickCube::new(BrickCoordinate::new(origin[0], origin[1], origin[2]), level)
                        .unwrap();
                let node = crate::TerrainGenerator::coarse_node(&generator, cube, UNLIT).unwrap();
                digest(&node)
            })
            .collect();
        assert_eq!(digests, PINNED_DIGESTS);
    }

    const PINNED_DIGESTS: [u64; 2] = [12_276_066_251_273_190_578, 727_442_832_022_872_305];

    #[test]
    fn the_same_cube_gives_the_same_node_every_time() {
        let first = node(&Flat(65.0), [8, 8, -8], 3).unwrap();
        let second = node(&Flat(65.0), [8, 8, -8], 3).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn a_node_of_the_coarsest_detail_there_is_works_and_is_ground_with_grass_on_the_cells_next_to_the_air_above()
     {
        // Detail level 40: cells of 2^40 voxels, a node of 2^45, which must be aligned to 2^40 bricks. This one is the one under the ground, up to y = 0, with
        // ground to 50 above its top: the ground all through, and the layer of cells at the top is under cells that are almost all air (their ground is 50
        // voxels of a million million), so it is the top of the ground there.
        let cube = BrickCube::new(BrickCoordinate::new(0, -(1 << 40), 0), 40).unwrap();
        let found = coarse_node_of_field(&Flat(50.0), materials(), cube, UNLIT).unwrap();
        let cells = |height: u8| cell(&found, 3, height, 3);
        assert_eq!(cells(0).block, STONE);
        assert_eq!(cells(0).exposure, 0);
        assert_eq!(cells(31).fill, 255);
        assert_eq!(
            (cells(31).block, cells(31).exposure),
            (GRASS, CoarseCell::EXPOSURE_ONE)
        );
    }
}
