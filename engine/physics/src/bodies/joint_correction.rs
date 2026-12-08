//! Putting the joints right after the pieces of a step that was cut at a touch.
//!
//! A cut (`first_touch.rs`) makes pieces many times shorter than the ones beside them, and Rapier takes what a joint is apart by out at a speed that is that over the length of the
//! piece: a chain of cars that the solver converges on badly kept some of that speed, which the next long piece made into a larger error, and was taken apart by hundreds of voxels
//! by blocks that landed (`docs/history/chain-probe.md`). So after each such piece **all the joint rows of the world are solved at once**, exactly: the cars are moved so that every
//! joint is closed, and given the speeds that move no joint against its lock. The impulse joints stay as they are, because the contacts are solved against them; this takes out what
//! they leave.
//!
//! - Every change is `M^-1 J^T lambda`, impulses equal and opposite on the two bodies of a joint, so **momentum is kept**, and the change of speed can only lose energy (it is the
//!   nearest speed, in the mass metric, that the joints allow).
//! - A piece of a step that nothing cut is not touched, so nothing here changes a world in which nothing is about to touch, or a mechanism at rest, to the bit. (Solved after every
//!   piece it also rattled tall rigid columns at up to 11 millimetres a second.)
//! - Only `+ - * /` and square roots, in the order the couplings are numbered, so it is the same on every machine.
//!
//! What a joint holds is read from the joint itself (its frames and locked axes): the point, and for a revolute joint the two angles across its axis, for a fixed one all three.
//! Joints that say again what others say (two joints between the same two bodies) leave rows that the solve leaves out (`block_solve.rs`).

mod block_solve;

use std::collections::{BTreeMap, VecDeque};

use rapier3d::prelude::*;

use self::block_solve::{BlockSystem, Part};
use super::{BodyId, BodyWorld};

/// How many times the places are put right in one correction. Each time is a step of Newton's method, which from the small errors a piece leaves is as good as exact in two. It is
/// the same number whatever the errors are: stopping when they were small enough would make what happens depend on rounding.
const PLACE_PASSES: usize = 2;

/// One body that a joint holds, as the correction has it.
struct Held {
    handle: RigidBodyHandle,
    /// Zero for a body that is not moved: fixed, kinematic or asleep.
    inverse_mass: Real,
    /// The inverse inertia in the body's own axes, and in the world's.
    own_inverse_inertia: Matrix,
    inverse_inertia: Matrix,
    own_centre: Vector,
    centre: Vector,
    rotation: Rotation,
    linear: Vector,
    angular: Vector,
}

impl Held {
    fn moves(&self) -> bool {
        self.inverse_mass > 0.0
    }

    fn origin(&self) -> Vector {
        self.centre - self.rotation * self.own_centre
    }

    fn turn_inertia(&mut self) {
        if self.moves() {
            let turn = Matrix::from_quat(self.rotation);
            self.inverse_inertia = turn * self.own_inverse_inertia * turn.transpose();
        }
    }
}

/// One impulse joint: the two bodies, its frame in each, and what it locks.
struct Joint {
    bodies: [usize; 2],
    frames: [Pose; 2],
    locked: JointAxesMask,
}

/// A joint as rows: for each row, what it takes of each of its two bodies' velocities (`[linear, angular]`), and what it is apart by.
struct Rows {
    count: usize,
    jacobian: [[Part; 2]; 6],
    apart: [Real; 6],
}

impl Joint {
    fn rows(&self, bodies: &[Held]) -> Rows {
        let [first, second] = self.bodies.map(|body| &bodies[body]);
        let points = [
            first.origin() + first.rotation * self.frames[0].translation,
            second.origin() + second.rotation * self.frames[1].translation,
        ];
        let arms = [points[0] - first.centre, points[1] - second.centre];
        let mut rows = Rows {
            count: 0,
            jacobian: [[[0.0; 6]; 2]; 6],
            apart: [0.0; 6],
        };
        let mut push = |linear: Vector, angular: [Vector; 2], apart: Real| {
            let row = rows.count;
            rows.jacobian[row] = [part(-linear, -angular[0]), part(linear, angular[1])];
            rows.apart[row] = apart;
            rows.count += 1;
        };
        // The point of the one frame and the point of the other are one place.
        let gap = points[1] - points[0];
        for axis in [Vector::X, Vector::Y, Vector::Z] {
            push(
                axis,
                [arms[0].cross(axis), arms[1].cross(axis)],
                gap.dot(axis),
            );
        }
        let frames = [
            first.rotation * self.frames[0].rotation,
            second.rotation * self.frames[1].rotation,
        ];
        if self.locked.contains(JointAxesMask::ANG_X) {
            // The two frames are turned alike.
            let mut between = frames[1] * frames[0].inverse();
            if between.w < 0.0 {
                between = Rotation::from_xyzw(-between.x, -between.y, -between.z, -between.w);
            }
            let turn = Vector::new(between.x, between.y, between.z) * 2.0;
            for axis in [Vector::X, Vector::Y, Vector::Z] {
                push(Vector::ZERO, [axis, axis], turn.dot(axis));
            }
        } else if self.locked.contains(JointAxesMask::ANG_Y) {
            // The x axes of the two frames are one line: the joint turns about it.
            let between = (frames[0] * Vector::X).cross(frames[1] * Vector::X);
            for axis in [frames[0] * Vector::Y, frames[0] * Vector::Z] {
                push(Vector::ZERO, [axis, axis], between.dot(axis));
            }
        }
        rows
    }
}

fn part(linear: Vector, angular: Vector) -> Part {
    [
        linear.x, linear.y, linear.z, angular.x, angular.y, angular.z,
    ]
}

fn along(part: &Part) -> (Vector, Vector) {
    (
        Vector::new(part[0], part[1], part[2]),
        Vector::new(part[3], part[4], part[5]),
    )
}

/// The joints from the far ends of the mechanisms toward what does not move, which in a mechanism with no loop leaves the system with nothing to fill in.
fn elimination_order(joints: &[Joint], bodies: &[Held]) -> Vec<usize> {
    let mut at_body: Vec<Vec<usize>> = vec![Vec::new(); bodies.len()];
    for (index, joint) in joints.iter().enumerate() {
        for body in joint.bodies {
            at_body[body].push(index);
        }
    }
    let mut seen_body = vec![false; bodies.len()];
    let mut seen_joint = vec![false; joints.len()];
    let mut order = Vec::with_capacity(joints.len());
    // What does not move first, then whatever has not been reached (a mechanism that is free).
    let starts = (0..bodies.len())
        .filter(|&body| !bodies[body].moves())
        .chain(0..bodies.len());
    for start in starts {
        if std::mem::replace(&mut seen_body[start], true) {
            continue;
        }
        let mut queue = VecDeque::from([start]);
        while let Some(body) = queue.pop_front() {
            for &joint in &at_body[body] {
                if std::mem::replace(&mut seen_joint[joint], true) {
                    continue;
                }
                order.push(joint);
                for next in joints[joint].bodies {
                    if bodies[next].moves() && !std::mem::replace(&mut seen_body[next], true) {
                        queue.push_back(next);
                    }
                }
            }
        }
    }
    order.reverse();
    order
}

/// What the joint rows ask: `(J M^-1 J^T) lambda = wanted`, and what `lambda` changes of each body (`M^-1 J^T lambda`, linear and angular).
fn solve_for(
    rows: &[Rows],
    joints: &[Joint],
    bodies: &[Held],
    order: &[usize],
    wanted: impl Fn(usize, usize) -> Real,
) -> Vec<(Vector, Vector)> {
    let sizes = order.iter().map(|&joint| rows[joint].count).collect();
    let mut system = BlockSystem::new(sizes);
    let mut place_of = vec![0; joints.len()];
    for (place, &joint) in order.iter().enumerate() {
        place_of[joint] = place;
    }
    let mut at_body: Vec<Vec<(usize, usize)>> = vec![Vec::new(); bodies.len()];
    for (index, joint) in joints.iter().enumerate() {
        for (side, &body) in joint.bodies.iter().enumerate() {
            if bodies[body].moves() {
                at_body[body].push((index, side));
            }
        }
    }
    for (body, here) in bodies.iter().zip(&at_body) {
        for &(first, first_side) in here {
            for &(second, second_side) in here {
                let (row_block, column_block) = (place_of[first], place_of[second]);
                if row_block < column_block {
                    continue;
                }
                for row in 0..rows[first].count {
                    let (linear, angular) = along(&rows[first].jacobian[row][first_side]);
                    let (linear, angular) =
                        (linear * body.inverse_mass, body.inverse_inertia * angular);
                    for column in 0..rows[second].count {
                        let (other_linear, other_angular) =
                            along(&rows[second].jacobian[column][second_side]);
                        system.add(
                            (row_block, column_block),
                            (row, column),
                            linear.dot(other_linear) + angular.dot(other_angular),
                        );
                    }
                }
            }
        }
    }
    let mut lambda: Vec<[Real; 6]> = order
        .iter()
        .map(|&joint| {
            std::array::from_fn(|row| {
                if row < rows[joint].count {
                    wanted(joint, row)
                } else {
                    0.0
                }
            })
        })
        .collect();
    system.factor().solve(&mut lambda);
    let mut impulses = vec![(Vector::ZERO, Vector::ZERO); bodies.len()];
    for (&joint, lambda) in order.iter().zip(&lambda) {
        for (row, &value) in lambda.iter().enumerate().take(rows[joint].count) {
            for (side, &body) in joints[joint].bodies.iter().enumerate() {
                let (linear, angular) = along(&rows[joint].jacobian[row][side]);
                impulses[body].0 += linear * value;
                impulses[body].1 += angular * value;
            }
        }
    }
    bodies
        .iter()
        .zip(impulses)
        .map(|(body, (linear, angular))| {
            if body.moves() {
                (linear * body.inverse_mass, body.inverse_inertia * angular)
            } else {
                (Vector::ZERO, Vector::ZERO)
            }
        })
        .collect()
}

impl BodyWorld {
    /// Closes every joint and takes every speed against a joint's lock out, all joints at once (the top of this file says when and why).
    pub(super) fn correct_joints(&mut self) {
        let (joints, mut bodies) = self.joints_and_their_bodies();
        if !bodies.iter().any(Held::moves) {
            return;
        }
        let order = elimination_order(&joints, &bodies);
        let rows_of = |bodies: &[Held]| -> Vec<Rows> {
            joints.iter().map(|joint| joint.rows(bodies)).collect()
        };
        for _ in 0..PLACE_PASSES {
            let rows = rows_of(&bodies);
            let changes = solve_for(&rows, &joints, &bodies, &order, |joint, row| {
                -rows[joint].apart[row]
            });
            for (body, (shift, turn)) in bodies.iter_mut().zip(changes) {
                if body.moves() {
                    body.centre += shift;
                    // The turn of a small rotation vector, as a quaternion.
                    let turn = Rotation::from_xyzw(turn.x * 0.5, turn.y * 0.5, turn.z * 0.5, 1.0);
                    body.rotation = (turn.normalize() * body.rotation).normalize();
                    body.turn_inertia();
                }
            }
        }
        let rows = rows_of(&bodies);
        let changes = solve_for(&rows, &joints, &bodies, &order, |joint, row| {
            -(0..2)
                .map(|side| {
                    let body = &bodies[joints[joint].bodies[side]];
                    let (linear, angular) = along(&rows[joint].jacobian[row][side]);
                    linear.dot(body.linear) + angular.dot(body.angular)
                })
                .sum::<Real>()
        });
        for (body, (linear, angular)) in bodies.iter().zip(changes) {
            if !body.moves() {
                continue;
            }
            let found = &mut self.bodies[body.handle];
            found.set_position(Pose::from_parts(body.origin(), body.rotation), false);
            found.set_linvel(body.linear + linear, false);
            found.set_angvel(body.angular + angular, false);
        }
    }

    /// Every impulse joint of every coupling, in the order of the couplings' numbers, and the bodies they hold.
    fn joints_and_their_bodies(&self) -> (Vec<Joint>, Vec<Held>) {
        let mut joints = Vec::new();
        let mut bodies: Vec<Held> = Vec::new();
        let mut places: BTreeMap<BodyId, usize> = BTreeMap::new();
        for coupling in self.couplings.values() {
            let pair = [coupling.first, coupling.second].map(|id| {
                *places.entry(id).or_insert_with(|| {
                    bodies.push(self.held(self.by_id[&id].handle));
                    bodies.len() - 1
                })
            });
            for &joint in &coupling.joints {
                if let Some(joint) = self.impulse_joints.get(joint) {
                    joints.push(Joint {
                        bodies: pair,
                        frames: [joint.data.local_frame1, joint.data.local_frame2],
                        locked: joint.data.locked_axes,
                    });
                }
            }
        }
        (joints, bodies)
    }

    fn held(&self, handle: RigidBodyHandle) -> Held {
        let body = &self.bodies[handle];
        let mass = &body.mass_properties().local_mprops;
        let rotation = *body.rotation();
        let moves = body.is_dynamic() && !body.is_sleeping();
        let mut held = Held {
            handle,
            inverse_mass: if moves { mass.inv_mass } else { 0.0 },
            own_inverse_inertia: mass.reconstruct_inverse_inertia_matrix(),
            inverse_inertia: Matrix::ZERO,
            own_centre: mass.local_com,
            centre: body.translation() + rotation * mass.local_com,
            rotation,
            linear: body.linvel(),
            angular: body.angvel(),
        };
        held.turn_inertia();
        held
    }
}
