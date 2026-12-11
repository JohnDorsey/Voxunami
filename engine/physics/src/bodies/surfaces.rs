//! Voxels with surfaces of their own ([`Surface`]): which bricks have any, and what a contact of them rubs with.
//!
//! Rapier takes one coefficient for each contact patch (a *manifold*: up to four points on a plane), and a body's cubes are one collider, so one patch can lie over many voxels
//! that differ. Its coefficient is therefore worked out when the patch is found (a hook that Rapier asks of the pairs in which a collider has such a voxel): the places of the
//! patch are gone over, one for each voxel face of the body it lies on (at most [`MOST_ALONG`] each way), those where both sides are solid count, and the patch gets the average
//! of what the two voxels there rub with. The four points of a patch are the corners of what touches, so what is under the middle of a flat bottom counts too, and what does not
//! reach the other side (the deck between two runners) does not.
//!
//! The same places give a patch its **restitution**: the greater of the two sides' at each place (0 for a voxel with none), averaged, which the hook leaves in the patch's
//! `user_data` in thousandths for the pass that makes the bounce (`bounce.rs`; Rapier's own restitution is left at zero).
//!
//! **What gives way** (`squish.rs`) moves the solver's stop back at a point by the depth the voxels there give. A patch can be hard between points that all give way (a hard
//! block under the middle of a ship whose corners are over sponge), where the solver would not know of it: such a patch is left as hard as it is. The ship then rests level
//! on its corners, where a real one with the block off its middle would lean. (Two ways to let it lean were tried and left, 2026-12-11: moving the points onto the block,
//! and holding it with springs of our own. A ship that tipped on one rocked for ever either way.)
//!
//! A pair of bodies with no such voxel is not asked about and is what it was, to the bit (a pair with the terrain of a level is always asked about, for its buried faces). One that is asked about does not reuse its patches from step to step (Rapier does not for pairs
//! with hooks), and looking over a patch costs by its size: what that and the seams between bricks of terrain do is in `docs/decisions/players-and-ships.md`, "blocks that grip
//! differently".

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rapier3d::prelude::*;
use voxel_space::{BrickCoordinate, VoxelCoordinate};

use super::buried_faces::LevelTerrain;
use super::squish::{Give, mostly_along};
use super::{Body, BodyId, BodyWorld, EDGE};
use crate::terrain::{BrickHint, Collision, CollisionSource, Squish, Surface};

/// The most places gone over along each of the two directions of a contact patch: a longer one is gone over in this many, spread evenly.
const MOST_ALONG: i64 = 16;
/// How far, in voxels, inside a surface it is looked: less than the thinnest part of a block (an eighth).
pub(super) const INSIDE: Real = 0.01;
/// How far, in voxels, to each side of a contact point it is looked to find what gives way there.
const AROUND: Real = 0.05;

/// The surfaces of the voxels of one brick that has a voxel with a surface of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BrickSurfaces {
    surfaces: Surfaces,
    /// Whether any voxel of it bounces.
    pub(super) bouncy: bool,
    /// Whether any voxel of it gives way.
    pub(super) squishy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Surfaces {
    /// Every voxel has this one.
    Every(Surface),
    /// Each its own, by z, then y, then x. How they give way is kept apart, and only for a brick that has a voxel that does, so that one with none stores nothing for it.
    Each {
        grips: Arc<[Grip]>,
        squishes: Option<Arc<[Squish]>>,
    },
}

/// The part of a surface that every brick with surfaces keeps for each voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grip {
    friction: u16,
    restitution: u16,
}

/// Where a voxel is among those of its brick.
fn index(voxel: VoxelCoordinate) -> usize {
    let along = |value: i128| value.rem_euclid(EDGE as i128) as usize;
    (along(voxel.z()) * EDGE + along(voxel.y())) * EDGE + along(voxel.x())
}

impl BrickSurfaces {
    /// What a source says of the surfaces of a brick: `None` if none of its voxels has one of its own.
    pub(super) fn read(
        source: &mut (impl CollisionSource + ?Sized),
        brick: BrickCoordinate,
    ) -> Option<Self> {
        if !source.has_surfaces() {
            return None;
        }
        let hint = source.brick_hint(brick);
        if hint == BrickHint::Empty {
            return None;
        }
        if let Some(surface) = source.surface_of_brick(brick) {
            return (surface != Surface::ORDINARY).then_some(Self {
                surfaces: Surfaces::Every(surface),
                bouncy: surface.restitution > 0,
                squishy: surface.squish.gives_way(),
            });
        }
        let first = brick.origin();
        let listed = if hint == BrickHint::Unknown {
            source.voxels_that_may_collide(brick)
        } else {
            None
        };
        let voxels = listed.unwrap_or_else(|| {
            (0..EDGE * EDGE * EDGE)
                .filter_map(|place| {
                    first.checked_offset(
                        (place % EDGE) as i128,
                        (place / EDGE % EDGE) as i128,
                        (place / EDGE / EDGE) as i128,
                    )
                })
                .collect()
        });
        let mut each: Option<Vec<Surface>> = None;
        for voxel in voxels {
            if voxel.split().0 != brick
                || (hint != BrickHint::Solid && source.collision_at(voxel) == Collision::Empty)
            {
                continue;
            }
            let surface = source.surface_at(voxel);
            if surface != Surface::ORDINARY {
                each.get_or_insert_with(|| vec![Surface::ORDINARY; EDGE * EDGE * EDGE])
                    [index(voxel)] = surface;
            }
        }
        each.map(|each| Self::of_each(&each))
    }

    /// The surfaces of a brick whose voxels have these, by z, then y, then x.
    fn of_each(each: &[Surface]) -> Self {
        let squishy = each.iter().any(|surface| surface.squish.gives_way());
        Self {
            bouncy: each.iter().any(|surface| surface.restitution > 0),
            squishy,
            surfaces: Surfaces::Each {
                grips: each
                    .iter()
                    .map(|surface| Grip {
                        friction: surface.friction,
                        restitution: surface.restitution,
                    })
                    .collect(),
                squishes: squishy.then(|| each.iter().map(|surface| surface.squish).collect()),
            },
        }
    }

    fn at(&self, voxel: VoxelCoordinate) -> Surface {
        match &self.surfaces {
            Surfaces::Every(surface) => *surface,
            Surfaces::Each { grips, squishes } => {
                let place = index(voxel);
                Surface {
                    friction: grips[place].friction,
                    restitution: grips[place].restitution,
                    squish: squishes
                        .as_ref()
                        .map_or(Squish::NONE, |squishes| squishes[place]),
                }
            }
        }
    }
}

/// What a collider of a body carries to say whose it is: terrain carries nothing (zero).
pub(super) fn owner(id: BodyId) -> u128 {
    u128::from(id.0) + 1
}

/// The hooks a collider asks for: that its contacts be looked at, if it has a voxel with a surface of its own.
pub(super) fn hooks_for(has_surfaces: bool) -> ActiveHooks {
    if has_surfaces {
        ActiveHooks::MODIFY_SOLVER_CONTACTS
    } else {
        ActiveHooks::empty()
    }
}

/// Gives a collider that exists the hooks it should ask for, touching it only if they differ.
pub(super) fn set_hooks(
    colliders: &mut ColliderSet,
    collider: Option<ColliderHandle>,
    has_surfaces: bool,
) {
    let Some(handle) = collider else { return };
    let wanted = hooks_for(has_surfaces);
    if colliders
        .get(handle)
        .is_some_and(|collider| collider.active_hooks() != wanted)
        && let Some(collider) = colliders.get_mut(handle)
    {
        collider.set_active_hooks(wanted);
    }
}

impl BodyWorld {
    /// Wakes a body and every body that has a contact with it, as the last step found them.
    pub(super) fn wake_what_touches(&mut self, id: BodyId) {
        let Some(body) = self.by_id.get(&id) else {
            return;
        };
        let mut woken = vec![body.handle];
        for &collider in self.bodies[body.handle].colliders() {
            for pair in self.narrow_phase.contact_pairs_with(collider) {
                if !pair.has_any_active_contact() {
                    continue;
                }
                for other in [pair.collider1, pair.collider2] {
                    if let Some(parent) = self.colliders.get(other).and_then(Collider::parent) {
                        woken.push(parent);
                    }
                }
            }
        }
        for handle in woken {
            self.islands.wake_up(&mut self.bodies, handle, true);
        }
    }
}

/// What is asked of each contact patch before it is solved: whether it is on a face of the level's terrain that is buried (`buried_faces.rs`), and for a voxel with a surface of its
/// own, its coefficient (see the top of this file).
pub(super) struct ContactHooks<'a> {
    bodies: &'a BTreeMap<BodyId, Body>,
    terrain: &'a HashMap<BrickCoordinate, BrickSurfaces>,
    level: LevelTerrain<'a>,
}

impl<'a> ContactHooks<'a> {
    pub(super) fn new(
        bodies: &'a BTreeMap<BodyId, Body>,
        terrain: &'a HashMap<BrickCoordinate, BrickSurfaces>,
        level: LevelTerrain<'a>,
    ) -> Self {
        Self {
            bodies,
            terrain,
            level,
        }
    }
}

/// One of the two colliders of a contact.
pub(super) struct Side<'a> {
    collider: &'a Collider,
    /// Where the coordinates of its voxels are: the body's, or for terrain the frame's.
    pub(super) pose: Pose,
    /// The body whose it is, or `None` for terrain.
    pub(super) body: Option<&'a Body>,
}

impl Side<'_> {
    /// The least and the most that the side's collider reaches along each axis, in the coordinates of its voxels.
    pub(super) fn local_bounds(&self) -> (Vector, Vector) {
        let bounds = self.collider.shape().compute_local_aabb();
        let within = self
            .collider
            .position_wrt_parent()
            .map_or(Vector::ZERO, |pose| pose.translation);
        (bounds.mins + within, bounds.maxs + within)
    }

    /// Whether a place in the frame is inside what the collider is made of. (A voxel collider is asked for the voxel the place is in: Parry's question of whether a
    /// point is in one goes over every voxel of a chunk, which was nine tenths of the cost of a patch.)
    pub(super) fn is_solid_at(&self, place: Vector) -> bool {
        let shape = self.collider.shape();
        match shape.as_voxels() {
            Some(voxels) => {
                let local = self.collider.position().inverse_transform_point(place);
                voxels
                    .voxel_state(voxels.voxel_at_point(local))
                    .is_some_and(|state| !state.is_empty())
            }
            None => shape.contains_point(self.collider.position(), place),
        }
    }
}

impl ContactHooks<'_> {
    pub(super) fn side<'b>(
        &'b self,
        bodies: &'b RigidBodySet,
        colliders: &'b ColliderSet,
        handle: ColliderHandle,
    ) -> Side<'b> {
        let collider = &colliders[handle];
        let body = collider
            .user_data
            .checked_sub(1)
            .and_then(|id| self.bodies.get(&BodyId(id as u64)));
        let pose = collider
            .parent()
            .map_or(Pose::IDENTITY, |parent| *bodies[parent].position());
        Side {
            collider,
            pose,
            body,
        }
    }

    /// The surfaces of the brick of the level's terrain that a collider is, if it has a voxel with a surface of its own.
    fn surfaces_of_level(&self, collider: &Collider) -> Option<&BrickSurfaces> {
        if self.terrain.is_empty() {
            return None;
        }
        // (Its collider is placed at the corner of its brick.)
        let corner = collider.position().translation / EDGE as Real;
        let origin = self.level.origin;
        self.terrain.get(&BrickCoordinate::new(
            origin.x() + corner.x.round() as i128,
            origin.y() + corner.y.round() as i128,
            origin.z() + corner.z.round() as i128,
        ))
    }

    /// Whether what a side is of has a voxel that gives way: its body, or for terrain the collider's brick.
    pub(super) fn may_give_way(&self, side: &Side<'_>) -> bool {
        match side.body {
            Some(body) => body.surfaces.values().any(|brick| brick.squishy),
            None => self
                .surfaces_of_level(side.collider)
                .is_some_and(|brick| brick.squishy),
        }
    }

    /// How the voxels of two sides give way together, at a place just inside each.
    pub(super) fn give_of_places(
        &self,
        here: &Side<'_>,
        there: &Side<'_>,
        inside_here: Vector,
        inside_there: Vector,
    ) -> Option<Give> {
        let squish = |side, place| {
            self.own_surface(side, place)
                .map_or(Squish::NONE, |surface| surface.squish)
        };
        Give::between(squish(here, inside_here), squish(there, inside_there))
    }

    /// How what touches at a contact point gives way: `point` is on the face of `here`, `outward` goes from it to `there`, whose surface is `apart` along it. The point is
    /// often a corner, so it is looked a little to each of four sides of it; of those where both are solid, one that does not give way makes the point hard.
    pub(super) fn give_around(
        &self,
        here: &Side<'_>,
        there: &Side<'_>,
        point: Vector,
        outward: Vector,
        apart: Real,
    ) -> Option<Give> {
        let local = here.pose.inverse_transform_point(point);
        let axis = mostly_along(here.pose.rotation.inverse() * outward);
        let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
        let mut found = Vec::with_capacity(4);
        for (along_u, along_v) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let mut beside = local;
            beside[u] += along_u * AROUND;
            beside[v] += along_v * AROUND;
            let place = here.pose * beside;
            let inside = [place - outward * INSIDE, place + outward * (apart + INSIDE)];
            if here.is_solid_at(inside[0]) && there.is_solid_at(inside[1]) {
                found.push(self.give_of_places(here, there, inside[0], inside[1])?);
            }
        }
        Give::mean(&found)
    }

    /// The surface of the voxel of a side at a place in the frame, if it has one of its own.
    fn own_surface(&self, side: &Side<'_>, place: Vector) -> Option<Surface> {
        let local = side.pose.inverse_transform_point(place);
        let voxel = VoxelCoordinate::new(
            local.x.floor() as i128,
            local.y.floor() as i128,
            local.z.floor() as i128,
        );
        let surface = match side.body {
            Some(body) => body.surfaces.get(&voxel.split().0)?.at(voxel),
            None => {
                let first = self.level.origin.origin();
                let voxel = first.checked_offset(voxel.x(), voxel.y(), voxel.z())?;
                self.terrain.get(&voxel.split().0)?.at(voxel)
            }
        };
        (surface != Surface::ORDINARY).then_some(surface)
    }

    /// What the two voxels at a place of a patch do: `inside` is a place just inside each side.
    fn at_a_place(&self, sides: [&Side<'_>; 2], inside: [Vector; 2]) -> Place {
        let own = [0, 1].map(|side| self.own_surface(sides[side], inside[side]));
        // A friction of its own is a friction other than the ordinary 600.
        let stated = own.map(|surface| {
            surface
                .filter(|surface| surface.friction != Surface::ORDINARY.friction)
                .map(|surface| Real::from(surface.friction) / 1000.0)
        });
        let friction = (stated != [None, None]).then(|| {
            let [first, second] =
                [0, 1].map(|side| stated[side].unwrap_or_else(|| sides[side].collider.friction()));
            (first * second).sqrt()
        });
        let restitution = own
            .iter()
            .flatten()
            .map(|surface| Real::from(surface.restitution.min(1000)) / 1000.0)
            .fold(0.0, Real::max);
        Place {
            friction,
            restitution,
        }
    }
}

/// What a place of a patch does: what the two voxels there rub with, if either has a friction of its own, and how they bounce.
struct Place {
    friction: Option<Real>,
    restitution: Real,
}

/// The cells along one direction of a patch that reaches from `least` to `most`, and where in each it is looked.
fn places_along(least: Real, most: Real) -> impl Iterator<Item = Real> + Clone {
    // (A patch that ends on the boundary of a cell does not reach into the next.)
    let first = (least + INSIDE).floor() as i64;
    let last = ((most - INSIDE).floor() as i64).max(first);
    let cells = last - first + 1;
    let count = cells.min(MOST_ALONG);
    (0..count).map(move |place| {
        let cell = first + (2 * place + 1) * cells / (2 * count);
        let (low, high) = (least + INSIDE, most - INSIDE);
        if low < high {
            (cell as Real + 0.5).clamp(low, high)
        } else {
            (least + most) / 2.0
        }
    })
}

/// The coefficients of the places of a patch, summed.
struct Tally {
    /// What a place rubs with where neither voxel has a friction of its own: what the colliders do.
    ordinary: Real,
    friction: Real,
    restitution: Real,
    places: u32,
    /// Whether any place had a voxel with a friction of its own.
    own: bool,
}

impl Tally {
    fn new(ordinary: Real) -> Self {
        Self {
            ordinary,
            friction: 0.0,
            restitution: 0.0,
            places: 0,
            own: false,
        }
    }

    fn add(&mut self, looked_at: Option<Place>) {
        if let Some(place) = looked_at {
            self.own |= place.friction.is_some();
            self.friction += place.friction.unwrap_or(self.ordinary);
            self.restitution += place.restitution;
            self.places += 1;
        }
    }

    /// The patch's coefficient of friction, if it is not the colliders'.
    fn friction(&self) -> Option<Real> {
        (self.own && self.places > 0).then(|| self.friction / Real::from(self.places))
    }

    /// The patch's restitution in thousandths.
    fn restitution(&self) -> u32 {
        if self.places == 0 {
            return 0;
        }
        (self.restitution / Real::from(self.places) * 1000.0).round() as u32
    }
}

impl PhysicsHooks for ContactHooks<'_> {
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        let (bodies, colliders) = (context.bodies, context.colliders);
        let handles = [context.collider1, context.collider2];
        let Some(patch) = context.rigid_mut() else {
            return;
        };
        let count = patch.solver_contacts.len();
        // (What a patch bounces by is always said here: it is not left to what it was.)
        *patch.user_data = 0;
        if count == 0 {
            return;
        }
        // The terrain of a level has no body.
        if let Some(of_level) = (0..2).find(|&side| colliders[handles[side]].parent().is_none()) {
            // (The normal goes out of the first side.)
            let outward = if of_level == 0 {
                *patch.normal
            } else {
                -*patch.normal
            };
            let places = patch.solver_contacts.iter().map(|contact| {
                if of_level == 0 {
                    contact.anchor1
                } else {
                    contact.anchor2
                }
            });
            if self
                .level
                .is_a_graze_on_a_buried_face(colliders, outward, places)
            {
                patch.solver_contacts.clear();
                return;
            }
            // Nothing more for a patch in which neither side has a voxel with a surface of its own: the terrain asks about every patch, the other side only for such a voxel.
            let level = &colliders[handles[of_level]];
            if colliders[handles[1 - of_level]].active_hooks().is_empty()
                && self.surfaces_of_level(level).is_none()
            {
                return;
            }
        }
        let sides = handles.map(|handle| self.side(bodies, colliders, handle));
        // The places are those of a body's voxel faces, the first side's if both are bodies. The normal goes out of the first side.
        let flipped = sides[0].body.is_none() && sides[1].body.is_some();
        let (here, there) = if flipped {
            (&sides[1], &sides[0])
        } else {
            (&sides[0], &sides[1])
        };
        let outward = if flipped {
            -*patch.normal
        } else {
            *patch.normal
        };
        let mut points = Vec::with_capacity(count);
        let mut apart: Real = 0.0;
        for contact in patch.solver_contacts.iter() {
            let point = if flipped {
                contact.anchor2
            } else {
                contact.anchor1
            };
            points.push(here.pose.inverse_transform_point(point));
            apart += contact.dist;
        }
        apart /= count as Real;
        let normal = here.pose.rotation.inverse() * outward;
        let middle = points.iter().fold(Vector::ZERO, |sum, point| sum + *point) / count as Real;
        let across = [normal.x.abs(), normal.y.abs(), normal.z.abs()];
        let axis = (1..3).fold(0, |most, axis| {
            if across[axis] > across[most] {
                axis
            } else {
                most
            }
        });
        let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
        let reach = |axis: usize| {
            points
                .iter()
                .fold((Real::MAX, Real::MIN), |(least, most), point| {
                    (least.min(point[axis]), most.max(point[axis]))
                })
        };
        let ((least_u, most_u), (least_v, most_v)) = (reach(u), reach(v));
        // What the two voxels at a place do, or `None` for a place that is not looked at.
        let look = |local: Vector, only_where_solid: bool| {
            let place = here.pose * local;
            let inside = [place - outward * INSIDE, place + outward * (apart + INSIDE)];
            if only_where_solid && !(here.is_solid_at(inside[0]) && there.is_solid_at(inside[1])) {
                return None;
            }
            Some(self.at_a_place([here, there], inside))
        };
        let mut tally = Tally::new(*patch.friction);
        for along_u in places_along(least_u, most_u) {
            for along_v in places_along(least_v, most_v) {
                let mut local = middle;
                local[u] = along_u;
                local[v] = along_v;
                // (On the plane of the patch.)
                local[axis] -= (normal[u] * (along_u - middle[u])
                    + normal[v] * (along_v - middle[v]))
                    / normal[axis];
                tally.add(look(local, true));
            }
        }
        if tally.places == 0 {
            // (A patch with no place found in it, such as two edges that cross: its points, each looked at a little way toward the middle.)
            for point in &points {
                tally.add(look(*point + (middle - *point) * INSIDE, false));
            }
        }
        if let Some(friction) = tally.friction() {
            *patch.friction = friction;
        }
        *patch.user_data = tally.restitution();
        // What gives way moves the solver's stop back by its depth, so that the solver holds only the hard bottom; the springs are `squish.rs`'s.
        if !(self.may_give_way(here) || self.may_give_way(there)) {
            return;
        }
        let gives: Vec<Option<Give>> = patch
            .solver_contacts
            .iter()
            .map(|contact| {
                let point = if flipped {
                    contact.anchor2
                } else {
                    contact.anchor1
                };
                self.give_around(here, there, point, outward, contact.dist)
            })
            .collect();
        if gives.iter().all(Option::is_some) {
            // A point on the other side's face, which is square to the normal.
            let on_other = patch
                .solver_contacts
                .iter()
                .fold(Vector::ZERO, |sum, contact| {
                    sum + if flipped {
                        contact.anchor1
                    } else {
                        contact.anchor2
                    }
                })
                / count as Real;
            // Whether both sides are solid at a place on the face of this one, and neither gives way. (On the face, and measured from there to the other's: a ship that
            // is tilted by a hair parts from the other's face by more than [`INSIDE`] within a few voxels.)
            let is_hard = |along_u: Real, along_v: Real| {
                let mut local = middle;
                local[u] = along_u;
                local[v] = along_v;
                let place = here.pose * local;
                let to_the_other = (on_other - place).dot(outward);
                let inside = [
                    place - outward * INSIDE,
                    place + outward * (to_the_other + INSIDE),
                ];
                here.is_solid_at(inside[0])
                    && there.is_solid_at(inside[1])
                    && self
                        .give_of_places(here, there, inside[0], inside[1])
                        .is_none()
            };
            let hard_between = places_along(least_u, most_u).any(|along_u| {
                places_along(least_v, most_v).any(|along_v| is_hard(along_u, along_v))
            });
            if hard_between {
                return;
            }
        }
        for (contact, give) in patch.solver_contacts.iter_mut().zip(gives) {
            if let Some(give) = give {
                contact.dist += give.depth;
                // (And it does not bounce as well.)
                *patch.user_data = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A brick that is one voxel of each of these surfaces, in a row from its corner, and ordinary elsewhere.
    struct Row(Vec<Surface>);

    impl CollisionSource for Row {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            if voxel.y() == 0 && voxel.z() == 0 {
                Collision::Full
            } else {
                Collision::Empty
            }
        }

        fn has_surfaces(&self) -> bool {
            true
        }

        fn surface_at(&mut self, voxel: VoxelCoordinate) -> Surface {
            usize::try_from(voxel.x())
                .ok()
                .and_then(|x| self.0.get(x))
                .copied()
                .unwrap_or(Surface::ORDINARY)
        }
    }

    const SOFT: Squish = Squish {
        depth: 500,
        sag: 130,
        damping: 500,
        tilt_damping: 50,
        ..Squish::NONE
    };

    fn read(row: &[Surface]) -> BrickSurfaces {
        BrickSurfaces::read(&mut Row(row.to_vec()), BrickCoordinate::ORIGIN).expect("it has some")
    }

    #[test]
    fn each_voxel_of_a_brick_keeps_how_it_grips_bounces_and_gives_way() {
        let row = [
            Surface {
                friction: 100,
                ..Surface::ORDINARY
            },
            Surface {
                squish: SOFT,
                ..Surface::ORDINARY
            },
            Surface::ORDINARY,
            Surface {
                restitution: 700,
                friction: 900,
                squish: Squish { depth: 200, ..SOFT },
            },
        ];
        let brick = read(&row);
        for (x, surface) in row.iter().enumerate() {
            assert_eq!(brick.at(VoxelCoordinate::new(x as i128, 0, 0)), *surface);
        }
        assert_eq!(brick.at(VoxelCoordinate::new(9, 9, 9)), Surface::ORDINARY);
        assert!(brick.squishy && brick.bouncy);
    }

    #[test]
    fn a_brick_with_no_voxel_that_gives_way_keeps_nothing_about_giving_way() {
        let gritty = Surface {
            friction: 900,
            ..Surface::ORDINARY
        };
        let brick = read(&[gritty]);
        assert!(!brick.squishy);
        assert!(matches!(
            brick.surfaces,
            Surfaces::Each { squishes: None, .. }
        ));
    }
}
