//! Voxels that break under what they carry.
//!
//! **A hit counts only above a safe speed** (`SAFE_SPEED`): what two things that approach faster than it press with is counted whole. Slower than it, what stopping the approach
//! takes is not counted, twice over (the solver pushes up to half again that at an edge), so that what is left is the weight that rests: a weight crushes however it came, and a
//! ship that comes slowly breaks nothing by coming. (Without this, a ship put down on uneven ground broke the few blocks it first touched, fell to the next, and dug itself in; and
//! at half this speed a ship that tumbled down a hill lost a third of itself on the way.)
//!
//! **What a voxel carries** is read from the contacts after each piece of a step. The patches by which two things press on one another one way (a body and a body, or a body and the
//! terrain; from below, from a side) are taken together: **the pressure is their normal impulse over the area they cover, and never over less than one face of a voxel, nor over
//! fewer than the voxels they touch of the side with the fewer**, and every voxel face that they touch carries it. It is summed for each face over a tick. **A voxel breaks when one face of it carries more in a tick than it takes**
//! ([`Breaker::takes`]). A weight at rest puts itself times the tick through the faces it rests on, every tick, and a hit puts the whole of its momentum through them at once, so the
//! one measure breaks under a crushing weight and under an impact (`docs/decisions/players-and-ships.md`, "blocks that break").
//!
//! (The pressure is the pair's, and not each patch's, because the solver shares a load unevenly among the patches of a flat contact: a ship that lies across the voxels of a planet's
//! ground, or turned to them, puts up to four times the even share on some of them.)
//!
//! **What breaks gives way, and takes only what it could.** The solver had held the voxel as rigid, so after a piece of a step in which something breaks, each body that pressed on
//! it is given a speed and turn between those the solver left it and those it had before (with the piece's pull), as far toward the latter as what it pressed on gave way: a fast
//! ship goes on through a thin wall, slower by what it took to break it. **A blend of two speeds cannot give a body energy it did not have;** an earlier form that applied the
//! patches' pushes again, at places of its own, set small pieces spinning at hundreds of radians a second. The voxel is taken out of its collider at once, so that the next piece of
//! the step goes on into what is behind. (A voxel that is not a whole cube stays in its collider until the colliders are made again, and gives way to all that presses it.)
//!
//! The solver's friction, and the catches that Parry makes at the rim of a hole of just the size of what goes through it (an edge or a corner that carries all its momentum, or a
//! contact with where the collider has nothing), are given back with the rest: tried without, a ship stopped dead in the hole it made.
//!
//! **What gives way counts too** (`squish.rs`): the springs push with forces that the solver knows nothing of, so what they push with in a piece is added to the press of the
//! same two things the same way, on the voxels where they are in, and counted with what the solver carried at the bottom. A hit is spread over the time the spring takes to stop
//! it, which is how a cushion protects. **What counts of a spring's push goes by how the two came together:** if ever faster than the safe speed since they last parted, all of
//! it; else what stopping them takes is left out, as for a hard contact, so that a slow landing counts the weight and not the several times that which a spring pushes while it
//! stops what lands.
//!
//! A contact is looked at only where a body that can move is awake. What joints carry, and what ships of other frames press on each other through a contact ghost, are not contacts
//! of this world and break nothing.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use rapier3d::prelude::*;
use voxel_space::{BrickCoordinate, VoxelCoordinate};

use super::bounce::Speeds;
use super::squish::SpringLoad;
use super::{BodyId, BodyWorld, EDGE};
use crate::real::vector;
use crate::terrain::bricks_whose_colliders_read;

/// The most places gone over along each of the two directions of a contact patch.
const MOST_ALONG: i64 = 16;
/// How far, in voxels, inside a surface it is looked: less than the thinnest part of a block (an eighth).
const INSIDE: Real = 0.01;
/// The least width a patch is taken to have along a direction, so that an edge or a corner still has places.
const THINNEST: Real = 0.001;
/// A place with no more of a patch than this, in voxel faces, is touched along an edge or at a corner only.
const EDGE_ONLY: Real = 0.01;
/// The most pairs of colliders that are taken to press one face of a voxel at once: a pair whose patches carry less than this share of the weakest voxel's take can never be the end of
/// one, and is not looked at.
const PRESSES_ON_A_FACE: Real = 8.0;
/// A hit counts toward breaking only if the two approach faster than this, in voxels a second (what a fall of six voxels gives at a gravity of 5, and of three at 10). A patch closing faster is a
/// blow, which breaks a ring round what it lies on too.
pub(super) const SAFE_SPEED: Real = 8.0;
/// How many times what stopping a slow approach takes is left out of what is counted.
const SLOW_ALLOWANCE: Real = 2.0;
/// How far round a patch of a blow, in voxels, voxels are broken as well: what a blow punches is a little wider than what struck, so that it does not catch on the rim.
const RING: Real = 0.1;
/// For how many ticks two things between which something broke are remembered, for Parry's catches at the rim of the hole.
const HOLED_TICKS: u8 = 10;

/// A voxel that something is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// A voxel of a body, in the body's own coordinates.
    Body(BodyId, VoxelCoordinate),
    /// A voxel of the level's terrain, in the world.
    Terrain(VoxelCoordinate),
}

/// What says how much each voxel takes, and is told of those that have had more.
pub trait Breaker {
    /// The least that any voxel takes: contacts that carry too little to break such a one are not looked at.
    fn weakest(&self) -> f64;

    /// The most impulse (voxel masses times voxels a second) that one face of the voxel takes in one tick; `None` for one that cannot break, or that is not there.
    fn takes(&mut self, part: Part) -> Option<f64>;

    /// The voxel has had more than it takes: it is to be gone from the world. (Its collider is this world's business.) Told once of each.
    fn broke(&mut self, part: Part);

    /// Makes the colliders of a brick of the level's terrain again, without what broke.
    fn remake_terrain(&mut self, bodies: &mut BodyWorld, brick: BrickCoordinate);
}

/// One face of a voxel: the voxel, and which way the face looks.
type Face = (Part, u8);

/// What is kept of breaking through one tick.
pub(super) struct Breaking<'a> {
    breaker: &'a mut dyn Breaker,
    /// What each face of each voxel has carried in this tick.
    carried: BTreeMap<Face, Real>,
    broken: BTreeSet<Part>,
}

impl<'a> Breaking<'a> {
    pub(super) fn new(breaker: &'a mut dyn Breaker) -> Self {
        Self {
            breaker,
            carried: BTreeMap::new(),
            broken: BTreeSet::new(),
        }
    }
}

impl Part {
    /// The body it is of, or `None` for the terrain.
    fn owner(self) -> Option<BodyId> {
        match self {
            Self::Body(id, _) => Some(id),
            Self::Terrain(_) => None,
        }
    }
}

impl Press {
    /// The faces it lies on: those it lies on face to face, or where there are none those it touches along an edge or at a corner.
    fn lain_on(&self) -> &BTreeSet<Face> {
        if self.faces.is_empty() {
            &self.touched
        } else {
            &self.faces
        }
    }

    /// The faces that take what it presses with: those it lies on, and those of the ring that a blow breaks round them.
    fn pressed(&self) -> impl Iterator<Item = &Face> {
        self.lain_on().union(&self.ring)
    }

    /// The area it is pressed over, in voxel faces: what its patches cover, and no fewer than the faces lain on of the side with the fewer, so that edges that touch many voxels
    /// share the push among them; and never less than one. (The ring of a blow is not lain on, and takes no share from the rest.)
    fn spread(&self) -> Real {
        let first = self.lain_on().iter().next().map(|face| face.0.owner());
        let mine = self
            .lain_on()
            .iter()
            .filter(|face| Some(face.0.owner()) == first)
            .count();
        let fewer = match mine.min(self.lain_on().len() - mine) {
            0 => mine,
            fewer => fewer,
        };
        self.area.max(fewer as Real).max(1.0)
    }
}

/// What the springs of one or more flat contacts push two things apart with, one way, and where.
pub(super) struct SpringPress {
    key: PressKey,
    /// The bodies, and the way the second is pushed, the lower owner first.
    bodies: [Option<RigidBodyHandle>; 2],
    normal: Vector,
    at: Vector,
    impulse: Real,
    struck: bool,
    area: Real,
    faces: BTreeSet<Face>,
    touched: BTreeSet<Face>,
    pairs: Vec<(ColliderHandle, ColliderHandle)>,
}

/// What presses two things together one way: the patches of the contacts between them whose normals are mostly along the same axis, the same way.
#[derive(Default)]
struct Press {
    impulse: Real,
    /// The area the patches cover, in voxel faces.
    area: Real,
    /// Where it presses and which way (out of the lower owner toward the higher), weighted by impulse, and the bodies.
    point: Vector,
    normal: Vector,
    bodies: [Option<RigidBodyHandle>; 2],
    /// The voxel faces they lie on, and those they only touch along an edge or at a corner.
    faces: BTreeSet<Face>,
    touched: BTreeSet<Face>,
    /// The faces within [`RING`] of the patches of a blow.
    ring: BTreeSet<Face>,
    /// The pairs of colliders whose patches they are.
    pairs: HashSet<(ColliderHandle, ColliderHandle)>,
}

/// One of the two colliders of a contact.
struct Side<'a> {
    collider: &'a Collider,
    /// Where the coordinates of its voxels are: the body's, or for terrain the frame's.
    pose: Pose,
    /// The body whose it is, or `None` for terrain.
    owner: Option<BodyId>,
}

impl Side<'_> {
    /// The voxel of this side that a place in the frame is inside what the collider is made of, if it is, and the face of it that looks the way `outward` mostly goes.
    fn part_at(&self, origin: BrickCoordinate, place: Vector, outward: Vector) -> Option<Face> {
        let local = self.pose.inverse_transform_point(place);
        let shape = self.collider.shape();
        // (A voxel collider is asked for the voxel the place is in: Parry's question of whether a point is in one goes over every voxel of a chunk.)
        let solid = match shape.as_voxels() {
            Some(voxels) => {
                let local = self.collider.position().inverse_transform_point(place);
                voxels
                    .voxel_state(voxels.voxel_at_point(local))
                    .is_some_and(|state| !state.is_empty())
            }
            None => shape.contains_point(self.collider.position(), place),
        };
        if !solid {
            return None;
        }
        let voxel = VoxelCoordinate::new(
            local.x.floor() as i128,
            local.y.floor() as i128,
            local.z.floor() as i128,
        );
        let part = match self.owner {
            Some(id) => Part::Body(id, voxel),
            None => Part::Terrain(origin.origin().checked_offset(
                voxel.x(),
                voxel.y(),
                voxel.z(),
            )?),
        };
        let (axis, positive) = mostly(self.pose.rotation.inverse() * outward);
        Some((part, (axis * 2 + usize::from(positive)) as u8))
    }
}

/// The axis a direction is most along, and whether it goes the positive way.
fn mostly(direction: Vector) -> (usize, bool) {
    let across = direction.abs();
    let axis = if across.x >= across.y && across.x >= across.z {
        0
    } else if across.y >= across.z {
        1
    } else {
        2
    };
    (axis, direction[axis] > 0.0)
}

/// The cells along one direction of a patch that reaches from `least` to `most`: where in each it is looked, and how much of the patch is in it.
fn cells_along(least: Real, most: Real) -> impl Iterator<Item = (Real, Real)> + Clone {
    let first = (least + INSIDE).floor() as i64;
    let last = ((most - INSIDE).floor() as i64).max(first);
    let cells = last - first + 1;
    let count = cells.min(MOST_ALONG);
    (0..count).map(move |number| {
        let cell = first + (2 * number + 1) * cells / (2 * count);
        let (low, high) = (least + INSIDE, most - INSIDE);
        let looked = if low < high {
            (cell as Real + 0.5).clamp(low, high)
        } else {
            (least + most) / 2.0
        };
        let within = (most.min(cell as Real + 1.0) - least.max(cell as Real)).max(THINNEST);
        (looked, within)
    })
}

/// Which two things press, and which way: the lower of the two owners first (terrain has none), and the way the second is pushed.
type PressKey = (Option<BodyId>, Option<BodyId>, u8);

impl BodyWorld {
    /// How fast the two bodies of a press were coming at each other at a place before the piece, and the speed that one unit of impulse along the normal there changes that
    /// by.
    fn approach_at(
        &self,
        bodies: [Option<RigidBodyHandle>; 2],
        point: Vector,
        normal: Vector,
        before: &Speeds,
    ) -> (Real, Real) {
        let mut approach = 0.0;
        let mut per_impulse = 0.0;
        for (body, way) in bodies.iter().zip([1.0, -1.0]) {
            let Some(handle) = *body else { continue };
            if let Some((linear, angular, centre)) = before.get(&handle) {
                approach += way * (*linear + angular.cross(point - *centre)).dot(normal);
            }
            let body = &self.bodies[handle];
            if body.is_dynamic() {
                let properties = body.mass_properties();
                let lever = (point - properties.world_com).cross(normal);
                per_impulse += properties.effective_inv_mass.dot(normal * normal)
                    + lever.dot(properties.effective_world_inv_inertia.mul_vec(lever));
            }
        }
        (approach, per_impulse)
    }

    /// What of a spring's push counts: all of it where the two came together as a hit does; else what is left over what went into slowing them, which is the weight.
    fn counted_of_spring(&self, spring: &SpringPress, before: &Speeds) -> Real {
        if spring.struck {
            return spring.impulse;
        }
        let (was, per_impulse) = self.approach_at(spring.bodies, spring.at, spring.normal, before);
        let mut is = 0.0;
        for (body, way) in spring.bodies.iter().zip([1.0, -1.0]) {
            let Some(handle) = *body else { continue };
            let body = &self.bodies[handle];
            let centre = body.mass_properties().world_com;
            is +=
                way * (body.linvel() + body.angvel().cross(spring.at - centre)).dot(spring.normal);
        }
        if was > is && per_impulse > 0.0 {
            (spring.impulse - SLOW_ALLOWANCE * (was - is) / per_impulse).max(0.0)
        } else {
            spring.impulse
        }
    }

    /// The voxel faces that each of the springs' loads is on, with the bodies where they are now.
    pub(super) fn spring_presses(&self, loads: &[SpringLoad]) -> Vec<SpringPress> {
        let side = |handle: ColliderHandle| {
            let collider = &self.colliders[handle];
            Side {
                collider,
                pose: collider
                    .parent()
                    .map_or(Pose::IDENTITY, |body| *self.bodies[body].position()),
                owner: collider
                    .user_data
                    .checked_sub(1)
                    .map(|id| BodyId(id as u64)),
            }
        };
        loads
            .iter()
            .map(|load| {
                let (first, second) = (Some(load.things.0), load.things.1);
                let lower_first = first <= second;
                let normal = if lower_first {
                    load.normal
                } else {
                    -load.normal
                };
                let (pushed, positive) = mostly(normal);
                let mut press = SpringPress {
                    key: (
                        first.min(second),
                        first.max(second),
                        (pushed * 2 + usize::from(positive)) as u8,
                    ),
                    bodies: if lower_first {
                        load.bodies
                    } else {
                        [load.bodies[1], load.bodies[0]]
                    },
                    normal,
                    at: load.at,
                    impulse: load.impulse,
                    struck: load.struck,
                    area: 0.0,
                    faces: BTreeSet::new(),
                    touched: BTreeSet::new(),
                    pairs: Vec::new(),
                };
                for place in &load.places {
                    let mine = side(load.first).part_at(self.origin, place.inside[0], load.normal);
                    let theirs =
                        side(place.other).part_at(self.origin, place.inside[1], -load.normal);
                    press.area += place.area;
                    let found = [mine, theirs].into_iter().flatten();
                    if place.area > EDGE_ONLY {
                        press.faces.extend(found);
                    } else {
                        press.touched.extend(found);
                    }
                    if !press.pairs.contains(&(load.first, place.other)) {
                        press.pairs.push((load.first, place.other));
                    }
                }
                press
            })
            .collect()
    }

    /// What of a press counts toward breaking: all of it, but of a slow approach only what is left over what stopping it takes, which is the weight.
    fn counted(&self, press: &Press, before: &Speeds) -> Real {
        if press.impulse <= 0.0 {
            return 0.0;
        }
        let point = press.point / press.impulse;
        let normal = press.normal.normalize_or_zero();
        let (approach, per_impulse) = self.approach_at(press.bodies, point, normal, before);
        if approach > 0.0 && approach <= SAFE_SPEED && per_impulse > 0.0 {
            (press.impulse - SLOW_ALLOWANCE * approach / per_impulse).max(0.0)
        } else {
            press.impulse
        }
    }

    /// Counts down the ticks for which the pairs with holes are remembered.
    pub(super) fn forget_old_holes(&mut self) {
        self.holed.retain(|_, ticks| {
            *ticks -= 1;
            *ticks > 0
        });
    }

    /// What the contacts of the last piece pressed with, pair by pair and way by way, leaving out the pairs of colliders whose patches carry less than `floor` in all.
    fn presses(&self, floor: Real, before: &Speeds) -> BTreeMap<PressKey, Press> {
        let mut presses: BTreeMap<PressKey, Press> = BTreeMap::new();
        for pair in self.narrow_phase.contact_pairs() {
            let Some(rigid) = pair.rigid() else { continue };
            let handles = [pair.collider1, pair.collider2];
            let bodies =
                handles.map(|handle| self.colliders.get(handle).and_then(Collider::parent));
            // (A pair of which nothing that can move is awake was not solved: what it holds is from before.)
            if !bodies.iter().flatten().any(|&body| {
                let body = &self.bodies[body];
                body.is_dynamic() && !body.is_sleeping()
            }) {
                continue;
            }
            let carried: Real = rigid
                .solver_manifolds()
                .iter()
                .map(|manifold| {
                    manifold
                        .data
                        .solver_contacts
                        .iter()
                        .filter_map(|contact| {
                            let held =
                                manifold.points.get(contact.contact_indices()[0] as usize)?;
                            Some(held.data.impulse.max(0.0))
                        })
                        .sum::<Real>()
                })
                .sum();
            if carried <= 0.0 || carried < floor {
                continue;
            }
            let sides = handles.map(|handle| {
                let collider = &self.colliders[handle];
                Side {
                    collider,
                    pose: collider
                        .parent()
                        .map_or(Pose::IDENTITY, |body| *self.bodies[body].position()),
                    owner: collider
                        .user_data
                        .checked_sub(1)
                        .map(|id| BodyId(id as u64)),
                }
            });
            for manifold in rigid.solver_manifolds() {
                let mut impulse = 0.0;
                let mut points: Vec<[Vector; 2]> = Vec::new();
                let mut apart = 0.0;
                for contact in manifold.data.solver_contacts.iter() {
                    let Some(held) = manifold.points.get(contact.contact_indices()[0] as usize)
                    else {
                        continue;
                    };
                    // (A point that touches and carries nothing is still part of what is covered: the solver may put all of a patch's load on others.)
                    if held.data.impulse <= 0.0 && contact.dist > INSIDE {
                        continue;
                    }
                    impulse += held.data.impulse.max(0.0);
                    let (first, second) = manifold
                        .data
                        .solver_contact_world_points(contact, &self.bodies);
                    points.push([first, second]);
                    apart += contact.dist;
                }
                if points.is_empty() {
                    continue;
                }
                apart /= points.len() as Real;
                let normal = manifold.data.normal;
                // The places are those of a body's voxel faces, the first side's if both are bodies.
                let here = usize::from(sides[0].owner.is_none());
                let outward = if here == 0 { normal } else { -normal };
                let local: Vec<Vector> = points
                    .iter()
                    .map(|point| sides[here].pose.inverse_transform_point(point[here]))
                    .collect();
                let across = sides[here].pose.rotation.inverse() * outward;
                let (axis, _) = mostly(across);
                let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
                let reach = |axis: usize| {
                    local
                        .iter()
                        .fold((Real::MAX, Real::MIN), |(least, most), point| {
                            (least.min(point[axis]), most.max(point[axis]))
                        })
                };
                let ((least_u, most_u), (least_v, most_v)) = (reach(u), reach(v));
                let middle = local.iter().fold(Vector::ZERO, |sum, point| sum + *point)
                    / local.len() as Real;
                // The voxels at a place on the face of the first side looked at.
                let at = |on_the_face: Vector| {
                    let place = sides[here].pose * on_the_face;
                    let inside = [place - outward * INSIDE, place + outward * (apart + INSIDE)];
                    let mine = sides[here].part_at(self.origin, inside[0], outward);
                    let theirs = sides[1 - here].part_at(self.origin, inside[1], -outward);
                    (mine, theirs)
                };
                let mut found: Vec<(Option<Face>, Option<Face>, Real)> = Vec::new();
                for (along_u, within_u) in cells_along(least_u, most_u) {
                    for (along_v, within_v) in cells_along(least_v, most_v) {
                        let mut on_the_face = middle;
                        on_the_face[u] = along_u;
                        on_the_face[v] = along_v;
                        // (On the plane of the patch.)
                        on_the_face[axis] -= (across[u] * (along_u - middle[u])
                            + across[v] * (along_v - middle[v]))
                            / across[axis];
                        let (mine, theirs) = at(on_the_face);
                        if mine.is_some() && theirs.is_some() {
                            found.push((mine, theirs, within_u * within_v));
                        }
                    }
                }
                if found.is_empty() {
                    // (A patch with no place found in it, such as two edges that cross: its points, each looked at a little way toward the middle. It covers no area.)
                    for point in &local {
                        let (mine, theirs) = at(*point + (middle - *point) * INSIDE);
                        found.push((mine, theirs, 0.0));
                    }
                }
                // How fast the two were closing at the patch before the piece.
                let at_the_patch = sides[here].pose * middle;
                let going =
                    |body: Option<RigidBodyHandle>| match body.and_then(|body| before.get(&body)) {
                        Some((linear, angular, centre)) => {
                            *linear + angular.cross(at_the_patch - *centre)
                        }
                        None => Vector::ZERO,
                    };
                let closing = (going(bodies[0]) - going(bodies[1])).dot(normal);
                let blow = closing > SAFE_SPEED;
                let mut ring: BTreeSet<Face> = BTreeSet::new();
                if blow {
                    for (along_u, _) in cells_along(least_u - RING, most_u + RING) {
                        for (along_v, _) in cells_along(least_v - RING, most_v + RING) {
                            let mut on_the_face = middle;
                            on_the_face[u] = along_u;
                            on_the_face[v] = along_v;
                            on_the_face[axis] -= (across[u] * (along_u - middle[u])
                                + across[v] * (along_v - middle[v]))
                                / across[axis];
                            let (mine, theirs) = at(on_the_face);
                            ring.extend([mine, theirs].into_iter().flatten());
                        }
                    }
                }
                let (first, second) = (sides[0].owner, sides[1].owner);
                let (pushed, positive) = mostly(if first <= second { normal } else { -normal });
                let press = presses
                    .entry((
                        first.min(second),
                        first.max(second),
                        (pushed * 2 + usize::from(positive)) as u8,
                    ))
                    .or_default();
                let whole: Real = found.iter().map(|place| place.2).sum();
                press.impulse += impulse;
                press.area += whole;
                press.point += at_the_patch * impulse;
                let lower_first = first <= second;
                press.normal += if lower_first { normal } else { -normal } * impulse;
                press.bodies = if lower_first {
                    bodies
                } else {
                    [bodies[1], bodies[0]]
                };
                press.ring.extend(ring);
                press.pairs.insert((handles[0], handles[1]));
                for (mine, theirs, area) in found {
                    let touched = [mine, theirs].into_iter().flatten();
                    if area > EDGE_ONLY {
                        press.faces.extend(touched);
                    } else {
                        press.touched.extend(touched);
                    }
                }
            }
        }
        presses
    }

    /// Adds what the springs pushed with to the presses of the solver's contacts, and what of it counts.
    fn add_springs(
        &self,
        presses: &mut BTreeMap<PressKey, Press>,
        counted: &mut BTreeMap<PressKey, Real>,
        springs: Vec<SpringPress>,
        before: &Speeds,
    ) {
        // (The springs and the solver lie on the same ground, so their areas are not added to each other; two flat contacts of springs, at two heights, are.)
        let mut areas: BTreeMap<PressKey, Real> = BTreeMap::new();
        for spring in springs {
            if spring.impulse <= 0.0 {
                continue;
            }
            *counted.entry(spring.key).or_default() += self.counted_of_spring(&spring, before);
            *areas.entry(spring.key).or_default() += spring.area;
            let press = presses.entry(spring.key).or_default();
            press.impulse += spring.impulse;
            press.point += spring.at * spring.impulse;
            press.normal += spring.normal * spring.impulse;
            press.bodies = spring.bodies;
            press.faces.extend(spring.faces);
            press.touched.extend(spring.touched);
            press.pairs.extend(spring.pairs);
        }
        for (key, area) in areas {
            if let Some(press) = presses.get_mut(&key) {
                press.area = press.area.max(area);
            }
        }
    }

    /// Adds what the contacts of the piece just solved (`time` seconds long, begun with the bodies going as `before` says) and the springs of it carried to what each voxel has carried in this tick,
    /// breaks those that have had more than they take, and makes again what the solver did to the bodies that pressed on them. The pairs of colliders in which something broke are
    /// returned.
    pub(super) fn carry_and_break(
        &mut self,
        breaking: &mut Breaking<'_>,
        time: Real,
        before: &Speeds,
        springs: Vec<SpringPress>,
    ) -> HashSet<(ColliderHandle, ColliderHandle)> {
        // (A pair that carries less than this in this piece, and no more in any other, cannot add up to what the weakest voxel takes in a tick.)
        let floor =
            breaking.breaker.weakest() * time / (self.settings.time_step * PRESSES_ON_A_FACE);
        let mut presses = self.presses(floor, before);
        // What of each press counts: all of it, unless the two approach slowly.
        let mut counted_of: BTreeMap<PressKey, Real> = presses
            .iter()
            .map(|(&key, press)| (key, self.counted(press, before)))
            .collect();
        self.add_springs(&mut presses, &mut counted_of, springs, before);
        let counted: Vec<Real> = presses.keys().map(|key| counted_of[key]).collect();
        let mut added: BTreeMap<Face, Real> = BTreeMap::new();
        for (press, &counted) in presses.values().zip(&counted) {
            let pressure = counted / press.spread();
            if pressure > 0.0 {
                for &face in press.pressed() {
                    *added.entry(face).or_default() += pressure;
                }
            }
        }
        // How much of what each face carried in this piece was more than its voxel takes.
        let mut over: BTreeMap<Face, Real> = BTreeMap::new();
        let mut newly: BTreeSet<Part> = BTreeSet::new();
        for (face, added) in added {
            let carried = breaking.carried.entry(face).or_default();
            let earlier = *carried;
            *carried += added;
            let part = face.0;
            if breaking.broken.contains(&part) {
                over.insert(face, 1.0);
            } else if let Some(takes) = breaking.breaker.takes(part)
                && *carried > takes
            {
                over.insert(
                    face,
                    ((*carried - takes.max(earlier)) / added).clamp(0.0, 1.0),
                );
                newly.insert(part);
            }
        }
        // How much of each press gives way: of what it counted, what was more than was taken, so that of the whole of it only what was taken stays.
        let gives: Vec<Real> = presses
            .iter()
            .zip(&counted)
            .map(|((&(first, second, _), press), &counted)| {
                let most = press
                    .pressed()
                    .filter_map(|face| over.get(face).copied())
                    .fold(0.0, Real::max);
                // A press between two things that have broken between them in this tick, with nothing of one of them where it presses, is one of Parry's catches.
                let one_sided = [first, second]
                    .iter()
                    .any(|&owner| !press.pressed().any(|face| face.0.owner() == owner));
                if one_sided && self.holed.contains_key(&(first, second)) {
                    1.0
                } else if most > 0.0 {
                    (1.0 - (1.0 - most) * counted / press.impulse).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            })
            .collect();
        let mut pairs = HashSet::new();
        // How much each body that moves pressed with in all, and how much of it gave way.
        let mut pressed: BTreeMap<u32, (RigidBodyHandle, Real, Real)> = BTreeMap::new();
        for ((&(first, second, _), press), &gives) in presses.iter().zip(&gives) {
            if gives > 0.0 {
                self.holed.insert((first, second), HOLED_TICKS);
                pairs.extend(press.pairs.iter().copied());
            }
            for body in press.bodies.into_iter().flatten() {
                if self.bodies[body].is_dynamic() {
                    let (_, all, gave) = pressed
                        .entry(body.into_raw_parts().0)
                        .or_insert((body, 0.0, 0.0));
                    *all += press.impulse;
                    *gave += press.impulse * gives;
                }
            }
        }
        // Each is left between what the solver gave it and what it had, as far toward what it had as what it pressed with gave way.
        let gravity = vector(self.settings.gravity);
        for &(handle, all, gave) in pressed.values() {
            if gave <= 0.0 {
                continue;
            }
            let Some(&(linear, angular, _)) = before.get(&handle) else {
                continue;
            };
            let back = (gave / all).min(1.0);
            let body = &mut self.bodies[handle];
            let pulled = gravity * body.gravity_scale() + body.user_force() / body.mass();
            let (free, turning) = (linear + pulled * time, angular);
            let (solved, turned) = (body.linvel(), body.angvel());
            body.set_linvel(solved + (free - solved) * back, false);
            body.set_angvel(turned + (turning - turned) * back, false);
        }
        let mut terrain = BTreeSet::new();
        for part in newly {
            breaking.broken.insert(part);
            breaking.breaker.broke(part);
            match part {
                Part::Body(id, voxel) => self.take_out(id, voxel),
                Part::Terrain(voxel) => terrain.extend(bricks_whose_colliders_read(voxel)),
            }
        }
        for brick in terrain {
            if self.terrain.contains_key(&brick) {
                breaking.breaker.remake_terrain(self, brick);
            }
        }
        pairs
    }

    /// Takes one whole cube out of a body's voxel collider. (A voxel that is not one is left until its brick is made again.)
    fn take_out(&mut self, id: BodyId, voxel: VoxelCoordinate) {
        let Some(body) = self.by_id.get_mut(&id) else {
            return;
        };
        let (brick, _) = voxel.split();
        let along = |value: i128| value.rem_euclid(EDGE as i128) as usize;
        let (x, row) = (along(voxel.x()), along(voxel.z()) * EDGE + along(voxel.y()));
        let Some(rows) = body.filled.get_mut(&brick) else {
            return;
        };
        if rows[row] & (1 << x) == 0 {
            return;
        }
        rows[row] &= !(1 << x);
        if rows.iter().all(|row| *row == 0) {
            body.filled.remove(&brick);
        }
        body.version += 1;
        let Some(handle) = body.voxels else { return };
        if body.filled.is_empty() {
            // (A voxel collider with no voxel left has no bounds: it goes with its last voxel, as in `set_brick`.)
            body.voxels = None;
            self.remove_collider(handle);
        } else if let Some(voxels) = self
            .colliders
            .get_mut(handle)
            .and_then(|collider| collider.shape_mut().as_voxels_mut())
        {
            voxels.set_voxel(
                IVector::new(voxel.x() as i64, voxel.y() as i64, voxel.z() as i64),
                false,
            );
        }
    }
}
