//! The brick mesher as it was before it was made faster: what the faster one is checked against, brick by brick (`mesher.rs`).

use block_models::{BlockTable, ModelId, SUBDIVISIONS};
use voxel_space::{FaceDirection, LocalVoxelIndex};

use crate::mesher::{BrickChannels, BrickNeighbourhood, EDGE, merge_slice, uniform_model};
use crate::quad::{BrickMesh, DetailedQuad, FULL_LIGHT, Quad, quad_axes};

/// As `mesh_brick` was.
pub(crate) fn mesh_brick_reference(
    input: &BrickNeighbourhood<'_>,
    table: &BlockTable,
) -> BrickMesh {
    // Fast paths for the commonest bricks: sky, and solid ground with solid ground all around.
    if let Some(center) = uniform_model(&input.center, table) {
        if !table.is_solid(center) {
            return BrickMesh::default();
        }
        let fully_buried = table.is_opaque_cube(center)
            && FaceDirection::ALL.iter().all(|&face| {
                input.neighbours[usize::from(face.index())]
                    .as_ref()
                    .and_then(|neighbour| uniform_model(neighbour, table))
                    .is_some_and(|model| table.hides_fully(model, face.opposite()))
            });
        if fully_buried {
            return BrickMesh::default();
        }
    }

    let brick = MeshedBrick::new(input, table);
    let mut mesh = BrickMesh::default();
    for face in FaceDirection::ALL {
        brick.mesh_whole_faces(face, &mut mesh.quads);
    }
    brick.mesh_partial_blocks(&mut mesh.detailed);
    mesh
}

fn local(p: [usize; 3]) -> LocalVoxelIndex {
    LocalVoxelIndex::new(p[0] as u8, p[1] as u8, p[2] as u8)
}

/// What the touching layer of a neighbouring brick holds, indexed `v * 32 + u` in the quad axes of
/// the face it touches. `None` is no brick at all.
struct Layer {
    models: Vec<Option<ModelId>>,
    light: Vec<u8>,
}

impl Layer {
    fn of(neighbour: Option<&BrickChannels<'_>>, face: FaceDirection, table: &BlockTable) -> Self {
        let Some(neighbour) = neighbour else {
            return Self {
                models: vec![None; EDGE * EDGE],
                light: vec![FULL_LIGHT; EDGE * EDGE],
            };
        };
        let (u_axis, v_axis) = quad_axes(face);
        let touching_slice = if face.is_positive() { 0 } else { EDGE - 1 };
        let mut models = Vec::with_capacity(EDGE * EDGE);
        let mut light = Vec::with_capacity(EDGE * EDGE);
        for v in 0..EDGE {
            for u in 0..EDGE {
                let mut p = [0usize; 3];
                p[face.axis()] = touching_slice;
                p[u_axis] = u;
                p[v_axis] = v;
                let voxel = local(p);
                models.push(Some(table.model_of(
                    neighbour.blocks.get(voxel),
                    neighbour.state_at(voxel),
                    neighbour.orientation_at(voxel),
                )));
                light.push(neighbour.light_at(voxel));
            }
        }
        Self { models, light }
    }
}

/// A brick's voxels, looked at the way meshing needs.
struct MeshedBrick<'a> {
    table: &'a BlockTable,
    /// What each voxel is drawn as: its block, or for a block with colours for its states, the
    /// colour of its state (see [`BlockTable::material_of`]).
    materials: Vec<u32>,
    /// For a voxel whose block gives faces colours of their own, what each face is drawn as (see [`BlockTable::face_materials`]).
    face_materials: Vec<Option<[u32; 6]>>,
    models: Vec<ModelId>,
    light: Vec<u8>,
    /// Indexed by [`FaceDirection::index`].
    layers: [Layer; 6],
}

impl<'a> MeshedBrick<'a> {
    fn new(input: &BrickNeighbourhood<'_>, table: &'a BlockTable) -> Self {
        let blocks: Vec<u32> = input.center.blocks.iter().collect();
        let states: Option<Vec<u32>> = input.center.states.map(|states| states.iter().collect());
        let state_of = |index: usize| states.as_ref().map_or(0, |states| states[index]);
        let orientations: Option<Vec<u32>> = input
            .center
            .orientations
            .map(|orientations| orientations.iter().collect());
        let orientation_of = |index: usize| {
            orientations
                .as_ref()
                .map_or(0, |orientations| orientations[index])
        };
        let models = blocks
            .iter()
            .enumerate()
            .map(|(index, &block)| table.model_of(block, state_of(index), orientation_of(index)))
            .collect();
        let materials = blocks
            .iter()
            .enumerate()
            .map(|(index, &block)| table.material_of(block, state_of(index)))
            .collect();
        let face_materials = blocks
            .iter()
            .enumerate()
            .map(|(index, &block)| {
                table.face_materials(block, state_of(index), orientation_of(index))
            })
            .collect();
        let light = match input.center.light {
            Some(light) => light.iter().map(|value| value.min(255) as u8).collect(),
            None => vec![FULL_LIGHT; blocks.len()],
        };
        Self {
            table,
            materials,
            face_materials,
            models,
            light,
            layers: std::array::from_fn(|index| {
                let face = FaceDirection::from_index(index as u8).expect("six faces");
                Layer::of(input.neighbours[index].as_ref(), face, table)
            }),
        }
    }

    /// What the `face` of the voxel at this index is drawn as: the face's own colour if the block gives it one, else the voxel's.
    fn material_of_face(&self, index: usize, face: FaceDirection) -> u32 {
        match self.face_materials[index] {
            Some(materials) => materials[usize::from(face.index())],
            None => self.materials[index],
        }
    }

    /// What is in the voxel `face` of the one at `p`, and how bright it is. `None` where there is no
    /// brick to ask.
    fn in_front(&self, p: [usize; 3], face: FaceDirection) -> (Option<ModelId>, u8) {
        let axis = face.axis();
        let inside = if face.is_positive() {
            p[axis] + 1 < EDGE
        } else {
            p[axis] > 0
        };
        if inside {
            let mut next = p;
            next[axis] = if face.is_positive() {
                p[axis] + 1
            } else {
                p[axis] - 1
            };
            let index = local(next).index();
            (Some(self.models[index]), self.light[index])
        } else {
            let (u_axis, v_axis) = quad_axes(face);
            let layer = &self.layers[usize::from(face.index())];
            let cell = p[v_axis] * EDGE + p[u_axis];
            (layer.models[cell], layer.light[cell])
        }
    }

    /// Which sub-faces of `face` of a voxel with `model` the voxel in front of it hides.
    fn hidden_by(&self, model: ModelId, front: Option<ModelId>, face: FaceDirection) -> u64 {
        front.map_or(0, |neighbour| {
            self.table.hidden_by_neighbour(model, face, neighbour)
        })
    }

    /// Greedy quads for the faces of whole cubes that look `face`.
    fn mesh_whole_faces(&self, face: FaceDirection, quads: &mut Vec<Quad>) {
        let axis = face.axis();
        let (u_axis, v_axis) = quad_axes(face);
        let mut mask: Vec<Option<(u32, u8)>> = vec![None; EDGE * EDGE];
        for slice in 0..EDGE {
            let mut any = false;
            for v in 0..EDGE {
                for u in 0..EDGE {
                    let mut p = [0usize; 3];
                    p[axis] = slice;
                    p[u_axis] = u;
                    p[v_axis] = v;
                    let index = local(p).index();
                    let mut key = None;
                    let model = self.models[index];
                    if self.table.is_opaque_cube(model) {
                        let (front, light) = self.in_front(p, face);
                        if self.hidden_by(model, front, face) != u64::MAX {
                            key = Some((self.material_of_face(index, face), light));
                        }
                    }
                    any |= key.is_some();
                    mask[v * EDGE + u] = key;
                }
            }
            if any {
                merge_slice(face, slice, &mut mask, quads);
            }
        }
    }

    /// Whether the voxel in front of a rectangle of a face draws a sheet over all of it that looks back at us from the other side of the same plane: a see-through
    /// block next to this one (that is not hidden by it) draws its own face there, so ours seen from behind would be a second sheet on the plane.
    fn front_draws_the_sheet_from_behind(
        &self,
        front: Option<ModelId>,
        face: FaceDirection,
        wanted: u64,
    ) -> bool {
        front.is_some_and(|neighbour| {
            self.table.is_solid(neighbour)
                && self.table.is_sight_through(neighbour)
                && self.table.shape(neighbour).face_cover(face.opposite()) & wanted == wanted
        })
    }

    /// Detailed quads for the blocks that are not whole cubes: a slab, a stair, glass. A block that shows its back faces (`engine:back_faces`) also gets each quad
    /// again on the same plane looking the other way, lit by its own voxel, so that it is drawn to someone inside the voxel, whom the faces looking out would not
    /// show (the far side of a leaf block, seen through a hole in the near side).
    fn mesh_partial_blocks(&self, detailed: &mut Vec<DetailedQuad>) {
        let eighths = SUBDIVISIONS as u16;
        for z in 0..EDGE {
            for y in 0..EDGE {
                for x in 0..EDGE {
                    let p = [x, y, z];
                    let index = local(p).index();
                    let model = self.models[index];
                    if !self.table.is_solid(model) || self.table.is_opaque_cube(model) {
                        continue;
                    }
                    let shape = self.table.shape(model);
                    for face in FaceDirection::ALL {
                        let axis = face.axis();
                        let (u_axis, v_axis) = quad_axes(face);
                        let (front, front_light) = self.in_front(p, face);
                        for rectangle in shape.exposed(face) {
                            // On the voxel's boundary a rectangle takes the light of the voxel it
                            // looks out at and can be hidden by it; inside, it is lit by its own voxel.
                            let light = if rectangle.on_boundary(face) {
                                let wanted = rectangle.mask();
                                if self.hidden_by(model, front, face) & wanted == wanted {
                                    continue;
                                }
                                front_light
                            } else {
                                self.light[index]
                            };
                            let mut origin = [0u16; 3];
                            origin[axis] = p[axis] as u16 * eighths
                                + u16::from(rectangle.layer)
                                + u16::from(face.is_positive());
                            origin[u_axis] = p[u_axis] as u16 * eighths + u16::from(rectangle.u);
                            origin[v_axis] = p[v_axis] as u16 * eighths + u16::from(rectangle.v);
                            detailed.push(DetailedQuad {
                                origin,
                                width: u16::from(rectangle.width),
                                height: u16::from(rectangle.height),
                                face,
                                material: self.material_of_face(index, face),
                                light,
                            });
                            if self.table.shows_back_faces(model)
                                && !(rectangle.on_boundary(face)
                                    && self.front_draws_the_sheet_from_behind(
                                        front,
                                        face,
                                        rectangle.mask(),
                                    ))
                            {
                                detailed.push(DetailedQuad {
                                    origin,
                                    width: u16::from(rectangle.width),
                                    height: u16::from(rectangle.height),
                                    face: face.opposite(),
                                    material: self.material_of_face(index, face.opposite()),
                                    light: self.light[index],
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}
