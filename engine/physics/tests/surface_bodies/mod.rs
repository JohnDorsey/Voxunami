//! What the tests of bodies with surfaces share: a hull of voxels that each have a surface, a ground that has one, and the ways to put them in a world.

#![allow(dead_code)] // Each test file uses some of it.

use std::collections::HashMap;

use physics::{
    BodyId, BodyKind, BodyMass, BodySettings, BodyState, BodyWorld, BrickHint, Collision,
    CollisionSource, MassMoments, Surface,
};
use voxel_space::{BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition};

pub const SHIP: BodyId = BodyId(1);
pub const GROUND: BodyId = BodyId(100);
pub const GRAVITY: f64 = 5.0;

/// The voxels of a body, each with its surface.
#[derive(Clone, Default)]
pub struct Hull(pub HashMap<VoxelCoordinate, (Collision, Surface)>);

impl Hull {
    pub fn with(mut self, from: [i128; 3], to: [i128; 3], surface: Surface) -> Self {
        for x in from[0]..to[0] {
            for y in from[1]..to[1] {
                for z in from[2]..to[2] {
                    self.0
                        .insert(VoxelCoordinate::new(x, y, z), (Collision::Full, surface));
                }
            }
        }
        self
    }

    /// What the hull weighs: 1,000 kilograms a voxel.
    pub fn kilograms(&self) -> f64 {
        self.0.len() as f64 * 1000.0
    }

    pub fn mass(&self) -> BodyMass {
        let mut voxels: Vec<&VoxelCoordinate> = self.0.keys().collect();
        voxels.sort();
        MassMoments::sum(
            voxels
                .into_iter()
                .map(|v| MassMoments::of_voxel([v.x(), v.y(), v.z()], 1000.0)),
        )
        .properties()
        .expect("the hull has mass")
    }
}

impl CollisionSource for Hull {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        self.0
            .get(&voxel)
            .map_or(Collision::Empty, |(collision, _)| collision.clone())
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        self.0
            .get(&voxel)
            .map_or(Surface::ORDINARY, |(_, surface)| *surface)
    }

    fn has_surfaces(&self) -> bool {
        true
    }
}

/// Ground whose top is at 0, with the surface a place on it has.
pub struct Ground(pub fn(VoxelCoordinate) -> Surface);

impl CollisionSource for Ground {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < 0 {
            Collision::Full
        } else {
            Collision::Empty
        }
    }

    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        if brick.y() < 0 {
            BrickHint::Solid
        } else {
            BrickHint::Empty
        }
    }

    fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
        (self.0)(voxel)
    }

    fn has_surfaces(&self) -> bool {
        true
    }
}

pub fn plain(_: VoxelCoordinate) -> Surface {
    Surface::ORDINARY
}

pub fn settings() -> BodySettings {
    BodySettings {
        gravity: [0.0, -GRAVITY, 0.0],
        ..BodySettings::default()
    }
}

pub fn resting(position: [f64; 3], velocity: [f64; 3]) -> BodyState {
    BodyState {
        position: WorldPosition::from_voxels(position),
        orientation: Orientation::IDENTITY,
        linear_velocity: velocity,
        angular_velocity: [0.0; 3],
    }
}

pub fn ground_bricks() -> impl Iterator<Item = BrickCoordinate> {
    (-1..3).flat_map(|x| (-1..2).map(move |z| BrickCoordinate::new(x, -1, z)))
}

pub fn make_ground(world: &mut BodyWorld, surfaces: fn(VoxelCoordinate) -> Surface) {
    for brick in ground_bricks() {
        world.set_terrain_brick(brick, &mut Ground(surfaces));
    }
}

pub fn add(world: &mut BodyWorld, id: BodyId, hull: &Hull, kind: BodyKind, state: BodyState) {
    world.add_body(id, state, kind).unwrap();
    world
        .set_brick(id, BrickCoordinate::ORIGIN, &mut hull.clone())
        .unwrap();
    world.set_mass(id, hull.mass()).unwrap();
}

pub fn run(world: &mut BodyWorld, ticks: usize) {
    for _ in 0..ticks {
        world.step();
    }
}
