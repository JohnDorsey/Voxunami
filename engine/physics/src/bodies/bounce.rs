//! Bounce: what a body that hits something that bounces leaves with.
//!
//! **Rapier's own restitution is not used.** It drives each of a patch's four contact points to its own rebound speed once, one after another, after all the substeps, which
//! is one sweep where several are needed, so the points that come first bounce more and a body that lands flat turns, at about a third of the speed of its hit in radians a second
//! (`docs/decisions/players-and-ships.md`, "Probed, not built: bounce", which has the measurements this follows from).
//!
//! **What is done instead**, after each piece of a step, for each pair of colliders that touch and in which a patch has a restitution (`bodies/surfaces.rs` leaves it in the patch,
//! in thousandths): if the bodies were closing at more than [`LEAST_CLOSING_SPEED`] at the middle of the contact before the piece, where the middle is the **middle that the
//! patch's impulses weigh**, that is the centre of pressure, the bodies are given the impulse along the normal that makes their closing speed there minus the restitution times
//! the speed of the hit. The solver has already stopped them (their restitution is zero to it), so a body that lands squarely keeps its squareness. The settling passes and the
//! extra passes of a hit are still what keep a hit clean.

use std::collections::{HashMap, HashSet};

use rapier3d::prelude::*;

use super::BodyWorld;

/// The speed, in voxels a second, at which two bodies must be closing at a contact for it to bounce: more than a body that rests on another gains from the pull in a piece.
const LEAST_CLOSING_SPEED: Real = 1.0;

/// What a body was doing before a piece: its speed, its turn and its centre of mass.
pub(super) type Speeds = HashMap<RigidBodyHandle, (Vector, Vector, Vector)>;

/// A hit to bounce.
struct Hit {
    bodies: [Option<RigidBodyHandle>; 2],
    point: Vector,
    /// Out of the first body toward the second.
    normal: Vector,
    /// How fast they were closing there before the piece.
    closing: Real,
    restitution: Real,
}

impl BodyWorld {
    /// Whether any voxel of any body or of the terrain bounces.
    pub(super) fn has_bouncy_voxels(&self) -> bool {
        self.terrain_surfaces.values().any(|brick| brick.bouncy)
            || self
                .by_id
                .values()
                .any(|body| body.surfaces.values().any(|brick| brick.bouncy))
    }

    pub(super) fn speeds_before_a_piece(&self) -> Speeds {
        self.bodies
            .iter()
            .map(|(handle, body)| {
                (
                    handle,
                    (
                        body.linvel(),
                        body.angvel(),
                        body.mass_properties().world_com,
                    ),
                )
            })
            .collect()
    }

    /// Bounces what bounced in the piece that was just solved, which began with the bodies going as `before` says.
    pub(super) fn bounce(
        &mut self,
        before: &Speeds,
        except: &HashSet<(ColliderHandle, ColliderHandle)>,
    ) {
        let mut hits = Vec::new();
        for pair in self.narrow_phase.contact_pairs() {
            let Some(rigid) = pair.rigid() else { continue };
            if except.contains(&(pair.collider1, pair.collider2)) {
                continue;
            }
            let (mut weight, mut point, mut normal, mut restitution) =
                (0.0, Vector::ZERO, Vector::ZERO, 0.0);
            for manifold in rigid.solver_manifolds() {
                if manifold.data.user_data == 0 {
                    continue;
                }
                let own = Real::from(manifold.data.user_data) / 1000.0;
                for contact in manifold.data.solver_contacts.iter() {
                    let Some(held) = manifold.points.get(contact.contact_indices()[0] as usize)
                    else {
                        continue;
                    };
                    let impulse = held.data.impulse;
                    if impulse <= 0.0 {
                        continue;
                    }
                    let (first, second) = manifold
                        .data
                        .solver_contact_world_points(contact, &self.bodies);
                    weight += impulse;
                    point += (first + second) * 0.5 * impulse;
                    normal += manifold.data.normal * impulse;
                    restitution += own * impulse;
                }
            }
            if weight <= 0.0 || normal.length_squared() == 0.0 {
                continue;
            }
            let (point, normal) = (point / weight, normal.normalize());
            let bodies = [pair.collider1, pair.collider2]
                .map(|collider| self.colliders.get(collider).and_then(Collider::parent));
            // How fast each side was going at that point before the piece.
            let going =
                |body: Option<RigidBodyHandle>| match body.and_then(|body| before.get(&body)) {
                    Some((linear, angular, centre)) => *linear + angular.cross(point - *centre),
                    None => Vector::ZERO,
                };
            let closing = (going(bodies[0]) - going(bodies[1])).dot(normal);
            if closing > LEAST_CLOSING_SPEED {
                hits.push(Hit {
                    bodies,
                    point,
                    normal,
                    closing,
                    restitution: (restitution / weight).min(1.0),
                });
            }
        }
        for hit in hits {
            self.bounce_hit(&hit);
        }
    }

    fn bounce_hit(&mut self, hit: &Hit) {
        // The impulse that changes the closing speed by one: the inverse mass of each body that can move along the normal, and what the turn it is given adds.
        let mut per_impulse = 0.0;
        let mut closing_now = 0.0;
        for (index, sign) in [(0, 1.0), (1, -1.0)] {
            let Some(body) = hit.bodies[index].and_then(|handle| self.bodies.get(handle)) else {
                continue;
            };
            closing_now += sign * body.velocity_at_point(hit.point).dot(hit.normal);
            if !body.is_dynamic() {
                continue;
            }
            let properties = body.mass_properties();
            let lever = (hit.point - properties.world_com).cross(hit.normal);
            per_impulse += properties.effective_inv_mass.dot(hit.normal * hit.normal)
                + lever.dot(properties.effective_world_inv_inertia.mul_vec(lever));
        }
        if per_impulse <= 0.0 {
            return;
        }
        // They are to part at the restitution times the speed they met at.
        let impulse = (closing_now + hit.restitution * hit.closing) / per_impulse;
        if impulse <= 0.0 {
            return;
        }
        for (index, sign) in [(0, -1.0), (1, 1.0)] {
            if let Some(body) = hit.bodies[index].and_then(|handle| self.bodies.get_mut(handle))
                && body.is_dynamic()
            {
                body.apply_impulse_at_point(hit.normal * (sign * impulse), hit.point, false);
            }
        }
    }
}
