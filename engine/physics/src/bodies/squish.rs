//! Voxels that give way: what presses on them sinks in and is pushed back as by a spring (`Surface::squish`; the plan, and what a probe measured, in
//! `docs/specs/squishy-blocks-spec.md`).
//!
//! **Two parts.** The hook of the contacts (`surfaces.rs`) moves the solver's stop back by the depth the voxels give, so that the solver's own contact is only the hard bottom.
//! And before each piece of a step, [`BodyWorld::push_with_springs`] gives the solver the springs, their damping and their friction as forces on the bodies, which it takes back
//! after. **Before, so that what is stacked on a ship is felt:** given after the solver, a heavy block on a light one sank up to five times too deep.
//!
//! **A press** is what two things push each other with one way: all the contact points between a body and a body, or a body and the terrain, that lie on faces of the first that
//! look one way at one height. **Its springs are spread over what it covers** (the box around its points, looked over every half voxel or so, where both sides are solid and one
//! gives way), each as stiff as the area it stands for, and gathered into at most [`SPRINGS_ALONG`] each way. Not at the contact points: the solver keeps four for a flat contact
//! however large, and adds some along the seams between bricks of terrain, where springs would gather and tip a ship over.
//!
//! Each of these answers a failure of the probe:
//! - A spring is looked up part of a piece ahead (`(N - 1) / 2N` of it, `N` the solver's substeps): the force is held through all of them, and without this a pad with little
//!   damping gains energy.
//! - A contact that is new is given the push it missed, since it is found a piece after it began.
//! - A spring is made no stiffer than a piece can follow ([`MOST_STIFFNESS`]): without this very stiff pads threw things about.
//! - What the springs push with counts toward breaking (`breaking.rs`), since the solver feels none of it: [`SpringLoad`].
//! - Friction takes the form of Rapier's (a force at the centre of pressure and a twist about it) and what it holds builds up by [`BUILD_UP`] of each correction: at a quarter
//!   a waterbed chattered.

use std::collections::{BTreeMap, BTreeSet};

use rapier3d::prelude::*;

use super::breaking::SAFE_SPEED;
use super::buried_faces::LevelTerrain;
use super::surfaces::{ContactHooks, INSIDE, Side};
use super::{BodyId, BodyWorld};
use crate::terrain::Squish;

/// The most that a spring's stiffness times the square of a piece's time, over the mass it pushes, may be: a stiffer one is made this stiff.
const MOST_STIFFNESS: Real = 0.25;
/// How much of what each piece finds that friction should still take is added to what it holds.
const BUILD_UP: Real = 0.05;
/// How many times the damping and the friction of all the presses are gone over, so that they agree.
const PASSES: usize = 8;
/// A new contact has missed some of its push if it is no deeper than it would get in this many pieces at the speed it closes. (A deeper one came in from the side.)
const NEW_WITHIN_PIECES: Real = 2.5;
/// The most places gone over along each of the two directions of a press, to find what it covers.
const MOST_SAMPLES: usize = 16;
/// The most springs along each of the two directions of a press.
const SPRINGS_ALONG: usize = 4;

/// How what touches at a place gives way, in voxels and ratios.
#[derive(Clone, Copy, Debug)]
pub(super) struct Give {
    /// How far before it is solid.
    pub(super) depth: Real,
    /// How far one face sinks under [`Squish::STANDARD_LOAD`].
    sag: Real,
    /// The damping of bouncing and of rocking, as parts of critical.
    damping: Real,
    tilt_damping: Real,
    /// How many times as hard it damps the way out as the way in (1 is as hard).
    slower: Real,
    /// How fast the stiffness grows with the depth: it is `1 + firming * depth^2` times the stiffness at the surface (0 is not at all).
    firming: Real,
    /// The most that one face of it pushes with, in newtons (infinite is no limit).
    crumple: Real,
}

impl Give {
    fn of(squish: Squish) -> Option<Self> {
        let damping = Real::from(squish.damping) / 1000.0;
        squish.gives_way().then(|| Self {
            depth: Real::from(squish.depth.min(Squish::DEEPEST)) / 1000.0,
            sag: Real::from(squish.sag.max(1)) / 1000.0,
            damping,
            tilt_damping: match squish.tilt_damping {
                0 => damping,
                own => Real::from(own) / 1000.0,
            },
            slower: (Real::from(squish.slow_return) / 1000.0).max(1.0),
            firming: match squish.firming {
                0 => 0.0,
                at_double => {
                    let at_double = Real::from(at_double) / 1000.0;
                    1.0 / (at_double * at_double)
                }
            },
            crumple: match squish.crumple {
                0 => Real::INFINITY,
                most => Real::from(most) / 1000.0 * Squish::STANDARD_LOAD,
            },
        })
    }

    /// Two voxels that press on each other: one spring after the other, so the sags add, and the softer has more say in the damping. No deeper than one voxel may be.
    pub(super) fn between(first: Squish, second: Squish) -> Option<Self> {
        match (Self::of(first), Self::of(second)) {
            (Some(first), Some(second)) => {
                let sag = first.sag + second.sag;
                let by_sag = |a: Real, b: Real| (a * first.sag + b * second.sag) / sag;
                Some(Self {
                    depth: (first.depth + second.depth).min(Real::from(Squish::DEEPEST) / 1000.0),
                    sag,
                    damping: by_sag(first.damping, second.damping),
                    tilt_damping: by_sag(first.tilt_damping, second.tilt_damping),
                    slower: by_sag(first.slower, second.slower),
                    firming: by_sag(first.firming, second.firming),
                    // (The two are one spring after the other: the same push goes through both, so the weaker limit holds.)
                    crumple: first.crumple.min(second.crumple),
                })
            }
            (first, second) => first.or(second),
        }
    }

    /// The middle of several.
    pub(super) fn mean(all: &[Self]) -> Option<Self> {
        let count = all.len() as Real;
        let mean = |part: fn(&Self) -> Real| all.iter().map(part).sum::<Real>() / count;
        (!all.is_empty()).then(|| Self {
            depth: mean(|give| give.depth),
            sag: mean(|give| give.sag),
            damping: mean(|give| give.damping),
            tilt_damping: mean(|give| give.tilt_damping),
            slower: mean(|give| give.slower),
            firming: mean(|give| give.firming),
            crumple: all
                .iter()
                .map(|give| give.crumple)
                .fold(Real::INFINITY, Real::min),
        })
    }
}

/// The two things that press, a body first: the other is a body, or the terrain.
type Things = (BodyId, Option<BodyId>);
/// Which press: the two things, which face of the first it is on, and how high that face is in the first's own voxels.
type PressKey = (Things, u8, i64);

/// What is kept of the contacts that give way from one piece of a step to the next. It is part of the simulation.
#[derive(Clone, Debug, Default)]
pub(super) struct SquishMemory {
    /// What the friction of each press holds: a force along the faces, and a twist about their normal.
    friction: BTreeMap<PressKey, (Vector, Real)>,
    /// The pairs of things that touched where something gives way: one that is not among them is new.
    touching: BTreeSet<Things>,
    /// Those of them that have come at each other faster than breaking calls safe since they last parted: what their springs push with is a hit, and counts whole.
    struck: BTreeSet<Things>,
}

impl SquishMemory {
    /// The bodies that a spring pushed in the last piece, or when they fell asleep. One may come more than once.
    pub(super) fn bodies_on_springs(&self) -> impl Iterator<Item = BodyId> + '_ {
        self.touching
            .iter()
            .flat_map(|&(first, other)| [Some(first), other])
            .flatten()
    }
}

/// A contact point of a press.
struct Point {
    /// Where it is, half way between the two surfaces.
    at: Vector,
    /// Where it is on the first's face, in the first's own voxels.
    on_face: Vector,
    /// Where it is on the other's face.
    on_other: Vector,
    /// How far in it is.
    depth: Real,
    give: Option<Give>,
    friction: Real,
}

struct Press {
    /// The first thing's body and the other's (`None` for terrain).
    bodies: [Option<RigidBodyHandle>; 2],
    /// Out of the first toward the other.
    normal: Vector,
    points: Vec<Point>,
    first: ColliderHandle,
    others: Vec<ColliderHandle>,
    /// Where its springs are: those that are in.
    footings: Vec<Footing>,
    /// The stiffness of all it covers that gives way, in or not.
    stiffness: Real,
    /// Where it is in, for breaking: empty where nothing is to break.
    places: Vec<Place>,
}

/// A part of what a press covers that is in, in the frame.
#[derive(Clone, Copy)]
pub(super) struct Place {
    /// Just inside the first thing's face, and just inside the other's.
    pub(super) inside: [Vector; 2],
    pub(super) other: ColliderHandle,
    /// In voxel faces; nothing for a point of an edge or a corner.
    pub(super) area: Real,
}

/// What the springs of a press push with in a piece, for what that breaks.
pub(super) struct SpringLoad {
    /// The first thing and the other (`None` for terrain), and their bodies.
    pub(super) things: (BodyId, Option<BodyId>),
    pub(super) bodies: [Option<RigidBodyHandle>; 2],
    pub(super) first: ColliderHandle,
    /// Out of the first toward the other.
    pub(super) normal: Vector,
    /// The centre of pressure.
    pub(super) at: Vector,
    pub(super) impulse: Real,
    /// Whether the two came together as a hit does.
    pub(super) struck: bool,
    pub(super) places: Vec<Place>,
}

/// What the springs gave for a piece: the forces the bodies had before, to be put back, and what each press pushed with.
#[derive(Default)]
pub(super) struct Springs {
    forces_before: Vec<(RigidBodyHandle, Vector, Vector)>,
    pub(super) loads: Vec<SpringLoad>,
}

/// A part of what a press covers that gives way and is in: a spring is put there.
#[derive(Clone, Copy)]
struct Footing {
    /// Half way between the two surfaces.
    at: Vector,
    depth: Real,
    /// Newtons a voxel.
    stiffness: Real,
    /// How far in it can go before it is solid.
    deepest: Real,
    /// The damping of bouncing and of rocking, as parts of critical.
    damping: Real,
    tilt_damping: Real,
    slower: Real,
    firming: Real,
    /// The most it pushes with, in newtons: the limit of a face, over the part of a face it stands for.
    crumple: Real,
    friction: Real,
}

impl Footing {
    fn new(at: Vector, depth: Real, stiffness: Real, give: Give, friction: Real) -> Self {
        let faces = stiffness * give.sag / Squish::STANDARD_LOAD;
        Self {
            at,
            depth,
            stiffness,
            deepest: give.depth,
            damping: give.damping,
            tilt_damping: give.tilt_damping,
            slower: give.slower,
            firming: give.firming,
            crumple: give.crumple * faces,
            friction,
        }
    }
}

/// The places that go to one spring, summed by their stiffness; where they are, by what each pushes, so that the spring turns what it pushes as they would.
#[derive(Clone, Copy, Default)]
struct Gathered {
    stiffness: Real,
    push: Real,
    at: Vector,
    depth: Real,
    deepest: Real,
    damping: Real,
    tilt_damping: Real,
    slower: Real,
    firming: Real,
    crumple: Real,
    friction: Real,
}

impl Gathered {
    fn add(&mut self, footing: Footing) {
        let by = footing.stiffness;
        self.stiffness += by;
        self.push += by * footing.depth;
        self.at += footing.at * (by * footing.depth);
        self.depth += footing.depth * by;
        self.deepest += footing.deepest * by;
        self.damping += footing.damping * by;
        self.tilt_damping += footing.tilt_damping * by;
        self.slower += footing.slower * by;
        self.firming += footing.firming * by;
        self.crumple += footing.crumple;
        self.friction += footing.friction * by;
    }

    fn footing(self) -> Option<Footing> {
        let by = self.stiffness;
        (by > 0.0 && self.push > 0.0).then(|| Footing {
            at: self.at / self.push,
            depth: self.depth / by,
            stiffness: by,
            deepest: self.deepest / by,
            damping: self.damping / by,
            tilt_damping: self.tilt_damping / by,
            slower: self.slower / by,
            firming: self.firming / by,
            crumple: self.crumple,
            friction: self.friction / by,
        })
    }
}

/// What the springs have given a body so far in a piece: how it would be going, and the whole of the push.
#[derive(Clone, Copy)]
struct Mover {
    handle: RigidBodyHandle,
    linear: Vector,
    angular: Vector,
    along: Vector,
    around: Vector,
}

/// The bodies as the damping and the friction find them, without the bodies themselves being changed.
struct Movers<'a> {
    bodies: &'a RigidBodySet,
    movers: BTreeMap<(u32, u32), Mover>,
}

impl Movers<'_> {
    fn dynamic(&self, handle: Option<RigidBodyHandle>) -> Option<(RigidBodyHandle, &RigidBody)> {
        let handle = handle?;
        let body = self.bodies.get(handle)?;
        body.is_dynamic().then_some((handle, body))
    }

    fn mover(&mut self, handle: RigidBodyHandle) -> &mut Mover {
        let body = &self.bodies[handle];
        self.movers
            .entry(handle.into_raw_parts())
            .or_insert_with(|| Mover {
                handle,
                linear: body.linvel(),
                angular: body.angvel(),
                along: Vector::ZERO,
                around: Vector::ZERO,
            })
    }

    /// How fast a side is going, and turning.
    fn motion(&self, handle: Option<RigidBodyHandle>) -> Option<(Vector, Vector, Vector)> {
        let handle = handle?;
        let body = self.bodies.get(handle)?;
        let (linear, angular) = self
            .movers
            .get(&handle.into_raw_parts())
            .map_or((body.linvel(), body.angvel()), |mover| {
                (mover.linear, mover.angular)
            });
        Some((linear, angular, body.mass_properties().world_com))
    }

    /// How fast the first side goes past the other at a place.
    fn between(&self, bodies: [Option<RigidBodyHandle>; 2], at: Vector) -> Vector {
        let [first, other] = bodies.map(|body| {
            self.motion(body)
                .map_or(Vector::ZERO, |(linear, angular, centre)| {
                    linear + angular.cross(at - centre)
                })
        });
        first - other
    }

    /// Gives the other side an impulse at a place, and the first the opposite.
    fn push(&mut self, bodies: [Option<RigidBodyHandle>; 2], at: Vector, impulse: Vector) {
        for (side, sign) in [(0, -1.0), (1, 1.0)] {
            let Some((handle, body)) = self.dynamic(bodies[side]) else {
                continue;
            };
            let properties = body.mass_properties();
            let lever = at - properties.world_com;
            let impulse = impulse * sign;
            let faster = impulse * properties.effective_inv_mass;
            let turned = properties
                .effective_world_inv_inertia
                .mul_vec(lever.cross(impulse));
            let mover = self.mover(handle);
            mover.linear += faster;
            mover.angular += turned;
            mover.along += impulse;
            mover.around += lever.cross(impulse);
        }
    }

    /// The same for a twist.
    fn twist(&mut self, bodies: [Option<RigidBodyHandle>; 2], twist: Vector) {
        for (side, sign) in [(0, -1.0), (1, 1.0)] {
            let Some((handle, body)) = self.dynamic(bodies[side]) else {
                continue;
            };
            let twist = twist * sign;
            let turned = body
                .mass_properties()
                .effective_world_inv_inertia
                .mul_vec(twist);
            let mover = self.mover(handle);
            mover.angular += turned;
            mover.around += twist;
        }
    }

    /// How much an impulse of one along `second`, at a place, changes the speed between the two along `first`.
    fn per_impulse(
        &self,
        bodies: [Option<RigidBodyHandle>; 2],
        at: Vector,
        first: Vector,
        second: Vector,
    ) -> Real {
        bodies
            .iter()
            .filter_map(|&body| self.dynamic(body))
            .map(|(_, body)| {
                let properties = body.mass_properties();
                let lever = at - properties.world_com;
                properties.effective_inv_mass.dot(first * second)
                    + lever.cross(first).dot(
                        properties
                            .effective_world_inv_inertia
                            .mul_vec(lever.cross(second)),
                    )
            })
            .sum()
    }
}

/// The places along one direction of a press that reaches from `least` to `most`: the middle of each cell it covers of a grid of half voxels (of whole ones, or wider,
/// where that is more than [`MOST_SAMPLES`]). With the length of the press that each stands for.
///
/// **The grid is the voxels', not the press's:** how far a press reaches changes as what presses tilts, and cells that were shares of it moved across the edges of the
/// voxels, so that a cube was covered by more or less than it is, and more at one side. A cube dropped on a waterbed came to rest two degrees off level, 3% too deep.
fn places_along(least: Real, most: Real) -> impl Iterator<Item = (Real, Real)> + Clone {
    let mut each = 0.5;
    let cells = |each: Real| {
        let first = ((least + INSIDE) / each).floor() as i64;
        let last = (((most - INSIDE) / each).floor() as i64).max(first);
        (first, (last - first + 1) as usize)
    };
    while cells(each).1 > MOST_SAMPLES {
        each *= 2.0;
    }
    let (first, count) = cells(each);
    (0..count).map(move |number| {
        let from = (first + number as i64) as Real * each;
        let (low, high) = (from.max(least), (from + each).min(most));
        ((low + high) / 2.0, (high - low).max(0.0))
    })
}

/// The springs of the places of a press that are in, each with where it is along the two directions of the face: gathered into at most [`SPRINGS_ALONG`] each way, by
/// where they lie among those that are in. **Not among all that was looked over,** which can be far more than there is of what presses: a cube that was looked over eight
/// voxels wide had all its springs gathered into one, at its middle, which holds nothing level.
fn gather(places: &[([Real; 2], Footing)]) -> Vec<Footing> {
    let bounds = [0, 1].map(|direction| {
        places
            .iter()
            .fold((Real::MAX, Real::MIN), |(least, most), (along, _)| {
                (least.min(along[direction]), most.max(along[direction]))
            })
    });
    let mut gathered = [Gathered::default(); SPRINGS_ALONG * SPRINGS_ALONG];
    for (along, footing) in places {
        let [u, v] = [0, 1].map(|direction| {
            let (least, most) = bounds[direction];
            // (Places half a voxel apart that are no more than there are springs get one each.)
            let width = ((most - least + 0.5) / SPRINGS_ALONG as Real).max(0.5);
            (((along[direction] - least) / width) as usize).min(SPRINGS_ALONG - 1)
        });
        gathered[u * SPRINGS_ALONG + v].add(*footing);
    }
    gathered.into_iter().filter_map(Gathered::footing).collect()
}

/// The axis a direction is most along.
pub(super) fn mostly_along(direction: Vector) -> usize {
    let across = direction.abs();
    if across.x >= across.y && across.x >= across.z {
        0
    } else if across.y >= across.z {
        1
    } else {
        2
    }
}

impl BodyWorld {
    /// Whether any voxel of any body or of the terrain gives way.
    pub(super) fn has_squishy_voxels(&self) -> bool {
        self.terrain_surfaces.values().any(|brick| brick.squishy)
            || self
                .by_id
                .values()
                .any(|body| body.surfaces.values().any(|brick| brick.squishy))
    }

    /// Gives the bodies, as forces for the piece that is about to be solved, what the voxels that give way push them with. Returns what their forces were, for
    /// [`BodyWorld::take_springs_back`], and if `counting` (something may break) what each press pushes with. A world with no such voxel is not touched.
    pub(super) fn push_with_springs(&mut self, time: Real, counting: bool) -> Springs {
        if !self.has_squishy_voxels() {
            self.squish = SquishMemory::default();
            return Springs::default();
        }
        let (mut presses, idle) = self.squishy_presses(counting);
        let (pushes, memory, pushed) = self.spring_pushes(&presses, &idle, time);
        self.squish = memory;
        let loads = if counting {
            pushed
                .into_iter()
                .filter_map(|(key, impulse, at)| {
                    let press = presses.remove(&key)?;
                    Some(SpringLoad {
                        things: key.0,
                        bodies: press.bodies,
                        first: press.first,
                        normal: press.normal,
                        at,
                        impulse,
                        struck: self.squish.struck.contains(&key.0),
                        places: press.places,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut forces_before = Vec::with_capacity(pushes.len());
        for mover in pushes {
            if let Some(body) = self.bodies.get_mut(mover.handle) {
                forces_before.push((mover.handle, body.user_force(), body.user_torque()));
                body.add_force(mover.along / time, false);
                body.add_torque(mover.around / time, false);
            }
        }
        Springs {
            forces_before,
            loads,
        }
    }

    /// Takes the springs' forces off again, leaving those that were there.
    pub(super) fn take_springs_back(&mut self, springs: &Springs) {
        for &(handle, force, torque) in &springs.forces_before {
            if let Some(body) = self.bodies.get_mut(handle) {
                body.reset_forces(false);
                body.reset_torques(false);
                body.add_force(force, false);
                body.add_torque(torque, false);
            }
        }
    }

    /// The presses on voxels that give way, as the contacts of the last piece are with the bodies where they are now; and the pairs of things that are asleep.
    fn squishy_presses(&self, counting: bool) -> (BTreeMap<PressKey, Press>, BTreeSet<Things>) {
        let level = LevelTerrain {
            bricks: &self.terrain,
            origin: self.origin,
        };
        let hooks = ContactHooks::new(&self.by_id, &self.terrain_surfaces, level);
        let mut presses: BTreeMap<PressKey, Press> = BTreeMap::new();
        let mut idle = BTreeSet::new();
        for pair in self.narrow_phase.contact_pairs() {
            let Some(rigid) = pair.rigid() else { continue };
            let handles = [pair.collider1, pair.collider2];
            // (A collider taken away in this tick may be in a pair that the next step is to drop.)
            if handles
                .iter()
                .any(|&handle| self.colliders.get(handle).is_none())
            {
                continue;
            }
            let sides = handles.map(|handle| hooks.side(&self.bodies, &self.colliders, handle));
            if !sides.iter().any(|side| hooks.may_give_way(side)) {
                continue;
            }
            // The first is a body, as the hook takes it.
            let flipped = sides[0].body.is_none() && sides[1].body.is_some();
            let (here, there) = if flipped { (1, 0) } else { (0, 1) };
            let owner = |side: usize| {
                self.colliders[handles[side]]
                    .user_data
                    .checked_sub(1)
                    .map(|id| BodyId(id as u64))
            };
            let Some(first) = owner(here) else { continue };
            let things = (first, owner(there));
            let bodies = [here, there].map(|side| self.colliders[handles[side]].parent());
            let awake = bodies.iter().flatten().any(|&body| {
                let body = &self.bodies[body];
                body.is_dynamic() && !body.is_sleeping()
            });
            if !awake {
                idle.insert(things);
                continue;
            }
            for manifold in rigid.solver_manifolds() {
                let normal = manifold.data.normal;
                let outward = if flipped { -normal } else { normal };
                // (Where the two are now, not where they were when the contact was found.)
                let poses = [
                    (manifold.subshape_pos1(), handles[0]),
                    (manifold.subshape_pos2(), handles[1]),
                ]
                .map(|(within, collider)| {
                    // (A part of a shape that is made of several is placed within it.)
                    let collider = *self.colliders[collider].position();
                    within.map_or(collider, |within| collider * *within)
                });
                for contact in manifold.data.solver_contacts.iter() {
                    let Some(held) = manifold.points.get(contact.contact_indices()[0] as usize)
                    else {
                        continue;
                    };
                    let places = [poses[0] * held.local_p1, poses[1] * held.local_p2];
                    let depth = -(places[1] - places[0]).dot(normal);
                    let on_face = sides[here].pose.inverse_transform_point(places[here]);
                    let across = sides[here].pose.rotation.inverse() * outward;
                    let axis = mostly_along(across);
                    let face = (axis * 2 + usize::from(across[axis] > 0.0)) as u8;
                    let key = (things, face, on_face[axis].round() as i64);
                    let press = presses.entry(key).or_insert_with(|| Press {
                        bodies,
                        normal: Vector::ZERO,
                        points: Vec::new(),
                        first: handles[here],
                        others: Vec::new(),
                        footings: Vec::new(),
                        stiffness: 0.0,
                        places: Vec::new(),
                    });
                    press.normal += outward;
                    if !press.others.contains(&handles[there]) {
                        press.others.push(handles[there]);
                    }
                    press.points.push(Point {
                        at: (places[0] + places[1]) * 0.5,
                        on_face,
                        on_other: places[there],
                        depth,
                        give: hooks.give_around(
                            &sides[here],
                            &sides[there],
                            places[here],
                            outward,
                            -depth,
                        ),
                        friction: manifold.data.friction,
                    });
                }
            }
        }
        for (key, press) in &mut presses {
            press.normal = press.normal.normalize_or_zero();
            if press.points.iter().any(|point| point.give.is_some()) {
                let mut places = counting.then(Vec::new);
                (press.footings, press.stiffness) =
                    self.footings_of(&hooks, press, usize::from(key.1 / 2), places.as_mut());
                press.places = places.unwrap_or_default();
            }
        }
        (presses, idle)
    }

    /// Where the springs of a press go, and the stiffness of all of it that gives way. A press that covers less than a face where something gives way (an edge, a corner) is
    /// taken to cover one, shared among its points.
    fn footings_of(
        &self,
        hooks: &ContactHooks<'_>,
        press: &Press,
        axis: usize,
        mut places: Option<&mut Vec<Place>>,
    ) -> (Vec<Footing>, Real) {
        let first = hooks.side(&self.bodies, &self.colliders, press.first);
        let others: Vec<Side<'_>> = press
            .others
            .iter()
            .map(|&handle| hooks.side(&self.bodies, &self.colliders, handle))
            .collect();
        let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
        let reach = |axis: usize| {
            press
                .points
                .iter()
                .fold((Real::MAX, Real::MIN), |(least, most), point| {
                    (
                        least.min(point.on_face[axis]),
                        most.max(point.on_face[axis]),
                    )
                })
        };
        let height = press
            .points
            .iter()
            .map(|point| point.on_face[axis])
            .sum::<Real>()
            / press.points.len() as Real;
        let ((least_u, most_u), (least_v, most_v)) =
            self.as_far_as_it_is_in(press, &first, [u, v], [reach(u), reach(v)], axis, height);
        let mut in_it = Vec::new();
        let (mut area, mut stiffness) = (0.0, 0.0);
        for (along_u, length_u) in places_along(least_u, most_u) {
            for (along_v, length_v) in places_along(least_v, most_v) {
                let mut local = Vector::ZERO;
                local[axis] = height;
                local[u] = along_u;
                local[v] = along_v;
                let place = first.pose * local;
                let inside_first = place - press.normal * INSIDE;
                if length_u * length_v <= 0.0 || !first.is_solid_at(inside_first) {
                    continue;
                }
                // The other's face here is that of the point nearest: a plane through where that point is on it. (A ship that is tilted is deeper at one side.)
                let from = |point: &Point| {
                    let (du, dv) = (point.on_face[u] - along_u, point.on_face[v] - along_v);
                    du * du + dv * dv
                };
                let Some(nearest) = press
                    .points
                    .iter()
                    .min_by(|one, other| from(one).total_cmp(&from(other)))
                else {
                    continue;
                };
                let to_the_other = (nearest.on_other - place).dot(press.normal);
                let inside_other = place + press.normal * (to_the_other + INSIDE);
                let Some((number, give)) = others.iter().enumerate().find_map(|(number, other)| {
                    other
                        .is_solid_at(inside_other)
                        .then(|| hooks.give_of_places(&first, other, inside_first, inside_other))
                        .flatten()
                        .map(|give| (number, give))
                }) else {
                    continue;
                };
                let footing = Footing::new(
                    place + press.normal * (to_the_other / 2.0),
                    -to_the_other,
                    Squish::STANDARD_LOAD / give.sag * length_u * length_v,
                    give,
                    nearest.friction,
                );
                area += length_u * length_v;
                stiffness += footing.stiffness;
                if footing.depth > 0.0 {
                    in_it.push(([along_u, along_v], footing));
                    if let Some(places) = places.as_deref_mut() {
                        places.push(Place {
                            inside: [inside_first, inside_other],
                            other: press.others[number],
                            area: length_u * length_v,
                        });
                    }
                }
            }
        }
        if area >= 1.0 - INSIDE {
            return (gather(&in_it), stiffness);
        }
        if let Some(places) = places {
            // (Less than a face: an edge or a corner, whose voxels are those at its points.)
            places.clear();
            for point in press.points.iter().filter(|point| point.depth > 0.0) {
                let on_first = first.pose * point.on_face;
                for &other in &press.others {
                    places.push(Place {
                        inside: [
                            on_first - press.normal * INSIDE,
                            point.on_other + press.normal * INSIDE,
                        ],
                        other,
                        area: 0.0,
                    });
                }
            }
        }
        let soft = press
            .points
            .iter()
            .filter(|point| point.give.is_some())
            .count() as Real;
        let at_the_points: Vec<Footing> = press
            .points
            .iter()
            .filter_map(|point| {
                let give = point.give?;
                Some(Footing::new(
                    point.at,
                    point.depth,
                    Squish::STANDARD_LOAD / give.sag / soft,
                    give,
                    point.friction,
                ))
            })
            .collect();
        let stiffness = at_the_points.iter().map(|footing| footing.stiffness).sum();
        let footings = at_the_points
            .into_iter()
            .filter(|footing| footing.depth > 0.0)
            .collect();
        (footings, stiffness)
    }

    /// The reach of a press along the two directions of its face, taken on as far as the face is still in the other. The solver drops the points of a tilted face that have
    /// come out, so that what is left says less than what is still in: from where the face is deepest the tilt says how far it goes on, and no further than the body does.
    fn as_far_as_it_is_in(
        &self,
        press: &Press,
        first: &Side<'_>,
        directions: [usize; 2],
        reach: [(Real, Real); 2],
        axis: usize,
        height: Real,
    ) -> ((Real, Real), (Real, Real)) {
        let [mut u, mut v] = reach;
        let Some(deepest) = press
            .points
            .iter()
            .max_by(|one, other| one.depth.total_cmp(&other.depth))
        else {
            return (u, v);
        };
        let bounds = first.local_bounds();
        // How deep the face is at a place on it.
        let depth_at = |along: [Real; 2]| {
            let mut local = Vector::ZERO;
            local[axis] = height;
            local[directions[0]] = along[0];
            local[directions[1]] = along[1];
            (first.pose * local - deepest.on_other).dot(press.normal)
        };
        for direction in 0..2 {
            let mut turned = Vector::ZERO;
            turned[directions[direction]] = 1.0;
            // How much deeper each voxel along this direction is.
            let slope = (first.pose.rotation * turned).dot(press.normal);
            if slope.abs() < 1e-6 {
                continue;
            }
            let across = if direction == 0 { v } else { u };
            let this = if direction == 0 { &mut u } else { &mut v };
            let edge = if slope < 0.0 { this.1 } else { this.0 };
            let at = |other: Real| {
                if direction == 0 {
                    depth_at([edge, other])
                } else {
                    depth_at([other, edge])
                }
            };
            let still_in = at(across.0).max(at(across.1));
            if still_in <= 0.0 {
                continue;
            }
            if slope < 0.0 {
                this.1 = (this.1 + still_in / -slope)
                    .min(bounds.1[directions[direction]])
                    .max(this.1);
            } else {
                this.0 = (this.0 - still_in / slope)
                    .max(bounds.0[directions[direction]])
                    .min(this.0);
            }
        }
        (u, v)
    }

    /// What each body is to be given in this piece, what to remember of it, and for each press that pushes: what with, and where.
    fn spring_pushes(
        &self,
        presses: &BTreeMap<PressKey, Press>,
        idle: &BTreeSet<Things>,
        time: Real,
    ) -> (Vec<Mover>, SquishMemory, Vec<(PressKey, Real, Vector)>) {
        let mut movers = Movers {
            bodies: &self.bodies,
            movers: BTreeMap::new(),
        };
        // What a press of a pair that sleeps holds is kept for when it wakes.
        let mut memory = SquishMemory {
            friction: self
                .squish
                .friction
                .iter()
                .filter(|((things, ..), _)| idle.contains(things))
                .map(|(key, held)| (*key, *held))
                .collect(),
            touching: self.squish.touching.intersection(idle).copied().collect(),
            struck: self.squish.struck.intersection(idle).copied().collect(),
        };
        let mut springs: Vec<Sprung<'_>> = presses
            .iter()
            .filter_map(|(key, press)| self.springs_of(&movers, key, press, time))
            .collect();
        memory
            .touching
            .extend(springs.iter().map(|sprung| sprung.key.0));
        memory.struck.extend(
            springs
                .iter()
                .filter(|sprung| {
                    sprung.closing > SAFE_SPEED || self.squish.struck.contains(&sprung.key.0)
                })
                .map(|sprung| sprung.key.0),
        );
        // The damping and the friction, against the speeds as they would be, each by turns until they agree.
        for _ in 0..PASSES {
            for sprung in &mut springs {
                sprung.damp(&mut movers, time);
                sprung.rub(&mut movers, &self.squish, time);
            }
        }
        for sprung in &springs {
            if let Some((held, twist)) = sprung.push_what_is_held(&mut movers, &self.squish, time) {
                memory.friction.insert(*sprung.key, (held, twist));
            }
        }
        let pushed = springs
            .iter()
            .filter_map(|sprung| {
                let rubbing = sprung.rubbing()?;
                let impulse = sprung.points.iter().map(SprungPoint::load).sum();
                Some((*sprung.key, impulse, rubbing.centre))
            })
            .collect();
        (movers.movers.into_values().collect(), memory, pushed)
    }

    /// The springs of a press, if any of it is in something that gives way.
    fn springs_of<'a>(
        &self,
        movers: &Movers<'_>,
        key: &'a PressKey,
        press: &'a Press,
        time: Real,
    ) -> Option<Sprung<'a>> {
        if press.footings.is_empty() {
            return None;
        }
        let normal = press.normal;
        let deep: Real = press.footings.iter().map(|footing| footing.stiffness).sum();
        let centre = press.footings.iter().fold(Vector::ZERO, |sum, footing| {
            sum + footing.at * footing.stiffness
        }) / deep;
        let at_the_centre = movers.per_impulse(press.bodies, centre, normal, normal);
        if at_the_centre <= 0.0 {
            return None;
        }
        let substeps = press
            .bodies
            .iter()
            .flatten()
            .filter_map(|&handle| self.bodies.get(handle))
            .map(RigidBody::additional_solver_iterations)
            .max()
            .unwrap_or(0)
            + self.parameters.num_solver_iterations;
        let ahead = (substeps as Real - 1.0) / (2.0 * substeps as Real);
        let ahead_of = |footing: &Footing| {
            let closing = movers.between(press.bodies, footing.at).dot(normal);
            (footing.depth + closing * time * ahead).clamp(0.0, footing.deepest)
        };
        // All of it, made no stiffer than a piece can follow, as it is at the surface (a spring that firms is stiffer deeper, and was tried without a limit there too: a cube let
        // go from 3 blocks on one that is 500 times as stiff at the bottom was stopped without a bounce above what the damper allowed); and the mass its dampers are reckoned against.
        let made_softer =
            (MOST_STIFFNESS / (time * time * at_the_centre * press.stiffness)).min(1.0);
        let all = press.stiffness * made_softer;
        let mass = 1.0 / at_the_centre;
        let new = !self.squish.touching.contains(&key.0);
        let fastest = press
            .footings
            .iter()
            .map(|footing| movers.between(press.bodies, footing.at).dot(normal))
            .fold(0.0, Real::max);
        let points = press
            .footings
            .iter()
            .map(|footing| {
                let inverse = movers.per_impulse(press.bodies, footing.at, normal, normal);
                let closing = movers.between(press.bodies, footing.at).dot(normal);
                let stiffness = footing.stiffness * made_softer;
                // (A damper of the whole, of which this one is as much as its spring is of all the springs.)
                let damper = |ratio: Real| 2.0 * ratio * (all * mass).sqrt() * (stiffness / all);
                let depth = ahead_of(footing);
                let stiffness_here = stiffness * firmed(footing, depth);
                let cap = footing.crumple * time;
                let mut spring = stiffness_here * depth * time;
                if new && closing > 0.0 && depth <= closing * time * NEW_WITHIN_PIECES {
                    spring += 0.5 * stiffness_here * depth * (depth / closing);
                }
                let spring = spring.min(cap);
                SprungPoint {
                    at: footing.at,
                    inverse,
                    spring,
                    damping: 0.0,
                    damper: damper(footing.tilt_damping),
                    damper_of_all: damper(footing.damping),
                    slower: footing.slower,
                    cap,
                    friction: footing.friction,
                }
            })
            .collect();
        Some(Sprung {
            key,
            bodies: press.bodies,
            normal,
            points,
            closing: fastest,
            along: Vector::ZERO,
            twist: 0.0,
        })
    }
}

struct SprungPoint {
    at: Vector,
    /// How much an impulse of one along the normal there changes the closing speed.
    inverse: Real,
    /// What the spring pushes with in this piece, and its damper on top.
    spring: Real,
    damping: Real,
    /// The damper against how the point closes on its own (rocking), and against how they all do (bouncing).
    damper: Real,
    damper_of_all: Real,
    /// How many times as hard it damps while the two part.
    slower: Real,
    /// The most that it pushes with in this piece, spring and damper together.
    cap: Real,
    friction: Real,
}

impl SprungPoint {
    fn load(&self) -> Real {
        self.spring + self.damping
    }
}

/// A press while its pushes are being worked out.
struct Sprung<'a> {
    key: &'a PressKey,
    bodies: [Option<RigidBodyHandle>; 2],
    normal: Vector,
    points: Vec<SprungPoint>,
    /// The fastest that the two were coming at each other at one of its springs, before the piece.
    closing: Real,
    /// What friction has taken so far in this piece, besides what it held: along the faces, and about the normal.
    along: Vector,
    twist: Real,
}

/// What friction has to work with in a press.
struct Rubbing {
    /// The centre of pressure.
    centre: Vector,
    /// The most force along the faces, and the most twist, as impulses.
    limit: Real,
    twist_limit: Real,
}

impl Sprung<'_> {
    /// The dampers, taken implicitly so that none can overshoot, and never pulling.
    fn damp(&mut self, movers: &mut Movers<'_>, time: Real) {
        let normal = self.normal;
        let mean = self
            .points
            .iter()
            .map(|point| movers.between(self.bodies, point.at).dot(normal))
            .sum::<Real>()
            / self.points.len() as Real;
        for point in &mut self.points {
            let closing = movers.between(self.bodies, point.at).dot(normal);
            let without_it = closing + point.inverse * point.damping;
            // (Foam damps what is coming out harder than what is going in.)
            let slower = if closing < 0.0 { point.slower } else { 1.0 };
            let damper = point.damper * slower;
            let wanted = time
                * (damper * without_it + (point.damper_of_all * slower - damper) * mean)
                / (1.0 + time * damper * point.inverse);
            let wanted = wanted.clamp(-point.spring, (point.cap - point.spring).max(0.0));
            let change = wanted - point.damping;
            point.damping = wanted;
            movers.push(self.bodies, point.at, normal * change);
        }
    }

    fn rubbing(&self) -> Option<Rubbing> {
        let total: Real = self.points.iter().map(SprungPoint::load).sum();
        if total <= 0.0 {
            return None;
        }
        let weighed = |of: fn(&SprungPoint) -> Real| {
            self.points
                .iter()
                .map(|point| of(point) * point.load())
                .sum::<Real>()
                / total
        };
        let centre = self
            .points
            .iter()
            .fold(Vector::ZERO, |sum, point| sum + point.at * point.load())
            / total;
        let friction = weighed(|point| point.friction);
        let reach: Real = self
            .points
            .iter()
            .map(|point| (point.at - centre).length() * point.load())
            .sum();
        Some(Rubbing {
            centre,
            limit: friction * total,
            twist_limit: friction * reach,
        })
    }

    /// What was held from before, as impulses of this piece, along the faces as they are now.
    fn held(&self, memory: &SquishMemory, time: Real) -> (Vector, Real) {
        let (force, twist) = memory
            .friction
            .get(self.key)
            .copied()
            .unwrap_or((Vector::ZERO, 0.0));
        (
            (force - self.normal * force.dot(self.normal)) * time,
            twist * time,
        )
    }

    fn rub(&mut self, movers: &mut Movers<'_>, memory: &SquishMemory, time: Real) {
        let Some(rubbing) = self.rubbing() else {
            return;
        };
        let normal = self.normal;
        let (held, held_twist) = self.held(memory, time);
        if self.points.len() > 1 && rubbing.twist_limit > 0.0 {
            let [first, other] = self.bodies.map(|body| {
                movers
                    .motion(body)
                    .map_or(0.0, |(_, angular, _)| angular.dot(normal))
            });
            let inverse: Real = self
                .bodies
                .iter()
                .filter_map(|&body| movers.dynamic(body))
                .map(|(_, body)| {
                    normal.dot(
                        body.mass_properties()
                            .effective_world_inv_inertia
                            .mul_vec(normal),
                    )
                })
                .sum();
            if inverse > 0.0 {
                let wanted = self.twist + (first - other) / inverse;
                let kept = (held_twist + wanted).clamp(-rubbing.twist_limit, rubbing.twist_limit)
                    - held_twist;
                let change = kept - self.twist;
                self.twist = kept;
                movers.twist(self.bodies, normal * change);
            }
        }
        let relative = movers.between(self.bodies, rubbing.centre);
        let sliding = relative - normal * relative.dot(normal);
        let axis = if normal.x.abs() < 0.9 {
            Vector::X
        } else {
            Vector::Y
        };
        let first = normal.cross(axis).normalize();
        let tangents = [first, normal.cross(first)];
        let mass = tangents
            .map(|a| tangents.map(|b| movers.per_impulse(self.bodies, rubbing.centre, a, b)));
        let determinant = mass[0][0] * mass[1][1] - mass[0][1] * mass[1][0];
        if determinant.abs() <= 1e-30 {
            return;
        }
        let speed = tangents.map(|tangent| sliding.dot(tangent));
        let stop = [
            (mass[1][1] * speed[0] - mass[0][1] * speed[1]) / determinant,
            (-mass[1][0] * speed[0] + mass[0][0] * speed[1]) / determinant,
        ];
        let wanted = held + self.along + tangents[0] * stop[0] + tangents[1] * stop[1];
        let change = (cut(wanted, rubbing.limit) - held) - self.along;
        self.along += change;
        movers.push(self.bodies, rubbing.centre, change);
    }

    /// Gives what friction held, and the springs; returns what friction is to hold next.
    fn push_what_is_held(
        &self,
        movers: &mut Movers<'_>,
        memory: &SquishMemory,
        time: Real,
    ) -> Option<(Vector, Real)> {
        let next = self.rubbing().map(|rubbing| {
            let (held, held_twist) = self.held(memory, time);
            let held = cut(held, rubbing.limit);
            let held_twist = held_twist.clamp(-rubbing.twist_limit, rubbing.twist_limit);
            movers.push(self.bodies, rubbing.centre, held);
            movers.twist(self.bodies, self.normal * held_twist);
            let force = cut(held + self.along * BUILD_UP, rubbing.limit);
            let twist = (held_twist + self.twist * BUILD_UP)
                .clamp(-rubbing.twist_limit, rubbing.twist_limit);
            (force / time, twist / time)
        });
        for point in &self.points {
            movers.push(self.bodies, point.at, self.normal * point.spring);
        }
        next
    }
}

/// A vector made no longer than `most`.
fn cut(vector: Vector, most: Real) -> Vector {
    let length = vector.length();
    if length > most && length > 0.0 {
        vector * (most / length)
    } else {
        vector
    }
}

/// How many times as stiff a spring is at a depth as at the surface.
fn firmed(footing: &Footing, depth: Real) -> Real {
    1.0 + footing.firming * depth * depth
}
