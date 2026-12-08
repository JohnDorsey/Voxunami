//! Contacts with the terrain of a level on faces that are not there to be touched.
//!
//! A level's terrain is boxes made brick by brick, so where the ground is flat and goes on, one box still ends and the next begins: their faces there are buried in solid ground.
//! A body that rests is sunk about 0.0001 into the ground, so one that slides is, for a moment, past such a face by less than it is sunk, and the shortest way out of the next box
//! is then back the way it came: the contact's normal is along the ground, and the body stops dead or is thrown up. **A contact patch is left out of the solver if every point of it
//! is on a face with solid terrain right beyond it, and the whole of it is a sliver under the surface.** What really is in the way has air before it at one point of the patch at
//! least, however low it is; what holds a body that is deep in the ground is deep too.
//!
//! Rapier asks only where a collider says so, and does not reuse the contacts of such a pair from step to step: asked everywhere, a large ship at rest and awake cost nine times
//! what it did. So **a brick of terrain asks only while something moves near it** (and one with a surface of its own always, as before).

use std::collections::{BTreeSet, HashMap};

use rapier3d::prelude::*;
use voxel_space::BrickCoordinate;

use super::{BodyWorld, EDGE, surfaces};

/// How far beyond a face it is looked for more terrain, in voxels: less than the thinnest part of a block (an eighth).
const BEYOND: Real = 0.01;
/// How thin a patch on a buried face must be, from the surface it is under, to be a graze: a body that slides is sunk about 0.0001, and under a hard push a few thousandths.
const SHALLOW: Real = 0.05;
/// How far outside a box a place may be and still count as in it, in voxels: over rounding, and nothing else.
const ROUNDING: Real = 1e-6;
/// A body with no point faster than this, in voxels a second, is taken to be at rest: a catch on a seam at less is not to be seen.
const MOVING: Real = 0.05;
/// How far past where a body can get in a piece of a step the terrain is asked to ask, in voxels: over the margin of a contact.
const AROUND: Real = 0.1;

impl BodyWorld {
    /// Has the bricks of the level's terrain that something moves near ask about their contacts for the piece of a step to come, `time` seconds long, and no others.
    pub(super) fn ask_about_terrain_near_what_moves(&mut self, time: Real) {
        let mut near = BTreeSet::new();
        if !self.terrain.is_empty() {
            for (&id, body) in &self.by_id {
                let rigid = &self.bodies[body.handle];
                if !rigid.is_dynamic() || rigid.is_sleeping() {
                    continue;
                }
                let Some((low, high)) = self.bounds_of(id) else {
                    continue;
                };
                // No point of it is faster than its centre of mass and its turn at the far corner of its box together.
                let center = rigid.center_of_mass();
                let reach = (high - center).abs().max((low - center).abs()).length();
                let speed = rigid.linvel().length() + rigid.angvel().length() * reach;
                if speed <= MOVING {
                    continue;
                }
                let Some(bricks) =
                    Self::bricks_between(low, high, speed * time + AROUND, self.origin)
                else {
                    continue;
                };
                // (The fewer of the two are gone over: a body that is very fast reaches more places than there are bricks of terrain.)
                if bricks.brick_count() <= self.terrain.len() as u128 {
                    near.extend(
                        bricks
                            .bricks()
                            .filter(|brick| self.terrain.contains_key(brick)),
                    );
                } else {
                    near.extend(
                        self.terrain
                            .keys()
                            .filter(|&&brick| bricks.contains(brick))
                            .copied(),
                    );
                }
            }
        }
        // In the order of the bricks, so that Rapier hears of them in the same order on every run.
        for &brick in self.asked_bricks.symmetric_difference(&near) {
            let ask = near.contains(&brick) || self.terrain_surfaces.contains_key(&brick);
            surfaces::set_hooks(&mut self.colliders, self.terrain.get(&brick).copied(), ask);
        }
        self.asked_bricks = near;
    }
}

/// The colliders of the level's terrain, and where their frame is.
pub(super) struct LevelTerrain<'a> {
    pub(super) bricks: &'a HashMap<BrickCoordinate, ColliderHandle>,
    pub(super) origin: BrickCoordinate,
}

impl LevelTerrain<'_> {
    /// Whether a place in the frame is in a box of the terrain.
    fn is_solid_at(&self, colliders: &ColliderSet, place: Vector) -> bool {
        // The bricks the place is in, or within rounding of: one, but on the face of a brick.
        let along = |value: Real| {
            let brick = |value: Real| (value / EDGE as Real).floor() as i128;
            [brick(value - ROUNDING), brick(value + ROUNDING)]
        };
        let [x, y, z] = [along(place.x), along(place.y), along(place.z)];
        (0..8).any(|corner: usize| {
            let side = [corner & 1, corner >> 1 & 1, corner >> 2];
            // (Each brick once.)
            if (side[0] == 1 && x[0] == x[1])
                || (side[1] == 1 && y[0] == y[1])
                || (side[2] == 1 && z[0] == z[1])
            {
                return false;
            }
            let brick = BrickCoordinate::new(
                self.origin.x() + x[side[0]],
                self.origin.y() + y[side[1]],
                self.origin.z() + z[side[2]],
            );
            self.bricks.get(&brick).is_some_and(|&handle| {
                let collider = &colliders[handle];
                collider
                    .shape()
                    .distance_to_point(collider.position(), place, true)
                    <= ROUNDING
            })
        })
    }

    /// Whether the places of a patch, each on a face of the terrain that looks the way `outward` mostly goes, are those of a graze on a buried face: every one has terrain right
    /// beyond it, and every one is within [`SHALLOW`] of open air the same way along the face. **The second keeps a body that is well inside the ground in it:** its contacts are on
    /// buried faces too, and they are what holds it (left out, bodies that started 0.9 voxels or more inside flat ground at a seam fell out of the world).
    pub(super) fn is_a_graze_on_a_buried_face(
        &self,
        colliders: &ColliderSet,
        outward: Vector,
        places: impl Iterator<Item = Vector> + Clone,
    ) -> bool {
        let across = outward.abs();
        let axis = if across.x >= across.y && across.x >= across.z {
            0
        } else if across.y >= across.z {
            1
        } else {
            2
        };
        let along = |axis: usize, length: Real| {
            let mut step = Vector::ZERO;
            step[axis] = length;
            step
        };
        let all_solid = |step: Vector| {
            places
                .clone()
                .all(|place| self.is_solid_at(colliders, place + step))
        };
        let all_open = |step: Vector| {
            !places
                .clone()
                .any(|place| self.is_solid_at(colliders, place + step))
        };
        places.clone().next().is_some()
            && all_solid(along(axis, BEYOND.copysign(outward[axis])))
            && [(axis + 1) % 3, (axis + 2) % 3]
                .into_iter()
                .any(|other| all_open(along(other, SHALLOW)) || all_open(along(other, -SHALLOW)))
    }
}

#[cfg(test)]
mod tests {
    use voxel_space::{Orientation, VoxelCoordinate, WorldPosition};

    use super::*;
    use crate::bodies::{BodyId, BodyKind, BodySettings, BodyState};
    use crate::mass::MassMoments;
    use crate::terrain::{Collision, CollisionSource};

    /// The ground below y = 0, or one voxel at the origin.
    struct Solid {
        ground: bool,
    }

    impl CollisionSource for Solid {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            let full = if self.ground {
                voxel.y() < 0
            } else {
                voxel == VoxelCoordinate::new(0, 0, 0)
            };
            if full {
                Collision::Full
            } else {
                Collision::Empty
            }
        }
    }

    /// The ground below y = 0, and on it a block one voxel high from x = 0 on, with a second before it where z is under 10.
    struct Ledge;

    impl CollisionSource for Ledge {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            let full = voxel.y() < 0 || (voxel.y() == 0 && (voxel.x() >= 0 || voxel.z() < 10));
            if full {
                Collision::Full
            } else {
                Collision::Empty
            }
        }
    }

    #[test]
    fn a_graze_is_a_thin_patch_that_has_terrain_beyond_it_everywhere() {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        for x in -1..1 {
            for y in -1..1 {
                world.set_terrain_brick(BrickCoordinate::new(x, y, 0), &mut Ledge);
            }
        }
        let graze = |x: Real, height: [Real; 2], z: [Real; 2]| {
            let level = LevelTerrain {
                bricks: &world.terrain,
                origin: BrickCoordinate::ORIGIN,
            };
            // The corners of a patch on a face that looks back along x.
            let places = [(0, 0), (0, 1), (1, 0), (1, 1)]
                .map(|(up, across)| Vector::new(x, height[up], z[across]));
            level.is_a_graze_on_a_buried_face(
                &world.colliders,
                Vector::new(-1.0, 0.0, 0.0),
                places.into_iter(),
            )
        };
        // The face where the box of the next brick of the ground begins, a twentieth before the bricks meet: just under the top of the ground, at z over 10.
        assert!(graze(-0.05, [-0.001, 0.0], [12.0, 13.0]), "a seam");
        assert!(
            !graze(-0.05, [-1.0, 0.0], [12.0, 13.0]),
            "a patch that reaches deep into the ground"
        );
        assert!(
            !graze(0.0, [0.97, 1.0], [12.0, 13.0]),
            "the face of a ledge, with air before it"
        );
        assert!(
            graze(0.0, [0.97, 1.0], [8.0, 9.0]),
            "a face with a block before it"
        );
        assert!(
            !graze(0.0, [0.97, 1.0], [9.5, 10.5]),
            "a patch with air before part of it"
        );
    }

    #[test]
    fn terrain_asks_about_its_contacts_only_while_something_moves_near_it() {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        let (near, far) = (
            BrickCoordinate::new(0, -1, 0),
            BrickCoordinate::new(3, -1, 0),
        );
        for brick in [near, far] {
            world.set_terrain_brick(brick, &mut Solid { ground: true });
        }
        let body = BodyId(1);
        let state = |velocity: [f64; 3]| BodyState {
            position: WorldPosition::from_voxels([8.0, 0.0, 8.0]),
            orientation: Orientation::IDENTITY,
            linear_velocity: velocity,
            angular_velocity: [0.0; 3],
        };
        world
            .add_body(body, state([0.0; 3]), BodyKind::Dynamic)
            .unwrap();
        world
            .set_brick(body, BrickCoordinate::ORIGIN, &mut Solid { ground: false })
            .unwrap();
        let mass = MassMoments::of_voxel([0, 0, 0], 1000.0)
            .properties()
            .unwrap();
        world.set_mass(body, mass).unwrap();
        let asks = |world: &BodyWorld, brick: BrickCoordinate| {
            !world.colliders[world.terrain[&brick]]
                .active_hooks()
                .is_empty()
        };
        world.step();
        assert!(!asks(&world, near), "a body at rest");

        world.set_state(body, state([3.0, 0.0, 0.0])).unwrap();
        world.step();
        assert!(asks(&world, near), "a body that slides");
        assert!(!asks(&world, far), "a brick it is nowhere near");

        world.set_state(body, state([0.0; 3])).unwrap();
        world.step();
        assert!(!asks(&world, near), "a body that has stopped");
    }
}
