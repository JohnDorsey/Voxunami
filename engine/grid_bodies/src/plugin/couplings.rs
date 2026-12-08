//! The couplings of ships that have joint ends: which pairs of ships pull on each other, which are coupled, and the forces and joints the plugin puts on their bodies.
//! The rules (when ends pull, when they are coupled, how hard they are pulled) are in [`crate::joints`]; this finds the ends, the speeds and the masses they need, and
//! keeps the couplings true to the blocks. A coupling is derived from the blocks and the places of the ships: the joint is never saved, only which pairs of ships there were
//! (the world's, `ServerWorld::coupled_ships`), so that a group is kept together while it is in files, and so that a pair whose ends are together is coupled again whatever
//! the bend of the joint. A world that is loaded with two ships whose ends are together and in line couples them again in the first tick they are both moving, saved or not.
//!
//! What is pulled is a *group*: ships joined by couplings move as one under a pull, so the mass a pull works against is the group's, and a group is pulled by one other group
//! at a time, the nearest (two pulls at once, or a pull on a ship that is held by its coupling to a third, were found by the tests of a chain to make the ends overshoot each
//! other and jam, with their tips in contact).
//!
//! **A group is always in one frame.** A frame is a place, and a ship that is twice as far from its origin as a ship may be is taken out of it and put in another; a joint
//! lives in the body world of one frame, and dies with the body that has it. So the ships coupled to one that leaves leave with it (`Bodies::step`), a ship that has to be put
//! in a frame goes to its coupled partner's if it is near enough (`sync_ship`), and the joint is made again in the frame the two ships are in, as it was (`keep_couplings`).
//! This holds while the group is small enough to be near the origin of a frame (the decision file's 8 km; nothing checks it yet).
//!
//! **Two ships may be held by several joints** (a rod with an axle at each end): the closest pair of ends couples them, and further pairs of ends of the same two ships are coupled when they are together and their pivots
//! fit the pivots there are ([`pivots_fit_together`], whole numbers: `docs/decisions/joints-and-cars.md`), so that no joint strains against another. Further ends that would fit are pulled together as any ends are, each ship by itself and not as its group, after the pulls between groups.
//! What is said of a *pair of ships* (that it is coupled, rigid or to be locked) is said of all its joints; a joint is parted by itself. Two ships of one group that are not coupled to each other are not coupled (a loop is for later);
//! a joint is let go when either ship or either end is gone, or the two ships are in frames of their own, and not otherwise.

use std::collections::{BTreeMap, BTreeSet};

use physics::{BodyId, BodyKind, BodyState, CouplingId, CouplingOptions, PivotPair, SolverDials};
use server::ServerWorld;
use voxel_space::{BrickCoordinate, FaceDirection, GridId, WorldPosition};
use world_storage::MovingGrid;

use super::rail_ports::is_a_rail_pair;
use super::{Bodies, Frame, FrameKey};
use crate::docking::{Approach, BlockFace, BlockFaceView, approach, cross, turn};
use crate::joint_desk::JointName;
use crate::joints::{
    Holding, Inertia, JointSettings, QuarterPoint, effective_mass, pivots_fit_together,
};

/// A pair of ships that are coupled, the lower identifier first. (Not the frame they are in: a group is moved from frame to frame whole, and its couplings go with it.)
pub(super) type CouplingKey = (GridId, GridId);

/// The middle of an end's face in its ship's own coordinates, in quarters of a voxel.
fn centre_in_quarters(end: BlockFace) -> QuarterPoint {
    let voxel = [end.voxel.x(), end.voxel.y(), end.voxel.z()];
    let step = end.face.offset();
    [0, 1, 2].map(|axis| 4 * voxel[axis] + 2 + 2 * step[axis])
}

/// The pivots of two ends that hold this, paired, each in its own ship's coordinates in quarters of a voxel. A ball is one pivot at the middle of the two faces. A hinge or an axle is two, a quarter of a voxel to
/// each side of the middle along the line of each end (the two ends of a cylinder half a voxel long; a hinge's runs across the bar, an axle's along it, from the tip of one bar to the tip of the other), paired by the
/// end of the line that points the same way in the world: two ball joints that share two points are a hinge about the line through them.
fn pivots_of(
    holding: Holding,
    first_end: BlockFace,
    second_end: BlockFace,
) -> Vec<(QuarterPoint, QuarterPoint)> {
    let (first, second) = (
        centre_in_quarters(first_end),
        centre_in_quarters(second_end),
    );
    let along = |from: QuarterPoint, line: FaceDirection, side: i128| -> QuarterPoint {
        let step = line.offset();
        [0, 1, 2].map(|axis| from[axis] + side * step[axis])
    };
    match holding {
        Holding::Ball => vec![(first, second)],
        Holding::Hinge(axes) | Holding::Axle(axes) => [1, -1]
            .map(|side| {
                (
                    along(first, axes.first, side),
                    along(second, axes.second, side),
                )
            })
            .to_vec(),
    }
}

/// A joint the plugin made, and the ends of the two ships that it is made at.
#[derive(Clone, Copy, Debug)]
pub(super) struct Coupled {
    pub(super) id: CouplingId,
    /// The frame whose body world has the joint.
    pub(super) frame: FrameKey,
    pub(super) first_end: BlockFace,
    pub(super) second_end: BlockFace,
    /// What the two ends hold (`JointSettings::holding`, asked when the coupling was made, of the places the ships had then): a ball, or a hinge or an axle with the line of each, as its ship has it. Kept
    /// with the coupling, so that a joint made again (in another frame) is the joint it was.
    pub(super) holding: Holding,
    /// Whether the body world's coupling was made rigid at the turn its bodies had (`stiffness.rs`): what the world says of the pair is made true in the tick after it says it.
    pub(super) rigid: bool,
}

/// What became of a coupling since the last tick.
enum CouplingState {
    /// The joint is where it was, and the ends are there.
    Holds,
    /// Both ships are in one frame, which is not the one the joint is in (or the joint is not there): it is made again in that frame.
    Moved(FrameKey),
    /// A ship or an end is gone, or the two are in frames of their own.
    Gone,
}

/// A ship, or a planet, with ends of joints in a frame.
struct EndBearer<'a> {
    id: GridId,
    ends: &'a BTreeMap<BrickCoordinate, Vec<BlockFace>>,
    kind: BodyKind,
    centre_of_mass: [f64; 3],
    grid: &'a MovingGrid,
}

/// Two ships with ends that pull on each other: the closest such pair of ends, and what the rules need to know of how the ships go.
struct JointPair {
    first: GridId,
    second: GridId,
    first_end: BlockFace,
    second_end: BlockFace,
    first_view: BlockFaceView,
    second_view: BlockFaceView,
    how: Approach,
    /// The world has these two ships as coupled (saved so, or in files when they were last coupled), though the bodies have no joint for them: it is made again if the ends are
    /// together, and the ends need not pull or be in line to be a candidate.
    saved: bool,
    /// The two ships are coupled already, and these are further ends of theirs: what a pull moves is each ship, not its group.
    further: bool,
    /// Where each end is from the ship's centre of mass, in the world's axes.
    first_arm: [f64; 3],
    second_arm: [f64; 3],
    /// How fast the second end goes against the first, and how fast the second ship turns against the first.
    relative_velocity: [f64; 3],
    relative_spin: [f64; 3],
}

/// The ships of a frame joined by couplings, as groups, each named by its lowest identifier: how much a group weighs and whether it can move (a group with a ship that is
/// held, frozen or on a rail cannot).
struct Groups {
    parent: BTreeMap<GridId, GridId>,
    /// By the name of the group.
    mass: BTreeMap<GridId, f64>,
    movable: BTreeMap<GridId, bool>,
}

impl Groups {
    fn of(
        frame: &Frame,
        couplings: &BTreeMap<CouplingKey, Vec<Coupled>>,
        frame_key: FrameKey,
    ) -> Self {
        // (A planet is in a group that it is coupled to as a body that no pull moves: it weighs nothing here, and the group cannot move.)
        let mut groups = Self {
            parent: frame
                .ships
                .keys()
                .chain(frame.planets.keys())
                .map(|id| (*id, *id))
                .collect(),
            mass: frame
                .ships
                .iter()
                .map(|(id, record)| (*id, record.mass))
                .chain(frame.planets.keys().map(|id| (*id, 0.0)))
                .collect(),
            movable: frame
                .ships
                .iter()
                .map(|(id, record)| (*id, record.kind != BodyKind::Fixed))
                .chain(frame.planets.keys().map(|id| (*id, false)))
                .collect(),
        };
        for ((first, second), _) in couplings
            .iter()
            .filter(|(_, joints)| joints.iter().any(|coupled| coupled.frame == frame_key))
        {
            groups.join(*first, *second);
        }
        groups
    }

    fn name_of(&self, mut id: GridId) -> GridId {
        while let Some(&parent) = self.parent.get(&id) {
            if parent == id {
                break;
            }
            id = parent;
        }
        id
    }

    fn same(&self, first: GridId, second: GridId) -> bool {
        self.name_of(first) == self.name_of(second)
    }

    fn join(&mut self, first: GridId, second: GridId) {
        let (first, second) = (self.name_of(first), self.name_of(second));
        if first == second {
            return;
        }
        let (kept, absorbed) = (first.min(second), first.max(second));
        self.parent.insert(absorbed, kept);
        let (mass, movable) = (
            self.mass.get(&kept).copied().unwrap_or(0.0)
                + self.mass.remove(&absorbed).unwrap_or(0.0),
            self.movable.get(&kept).copied().unwrap_or(false)
                && self.movable.remove(&absorbed).unwrap_or(false),
        );
        self.mass.insert(kept, mass);
        self.movable.insert(kept, movable);
    }

    /// What a pull on this ship moves: the mass of its group, if the group can move.
    fn mass_moved_by_a_pull_on(&self, id: GridId) -> Option<f64> {
        let name = self.name_of(id);
        self.movable
            .get(&name)
            .copied()
            .unwrap_or(false)
            .then(|| self.mass.get(&name).copied())
            .flatten()
    }
}

/// Where an end is from its ship's centre of mass, in the world's axes. The speed of an end is the centre of mass' and what the ship's turning adds there, worked out from the centre of mass this plugin keeps, as for
/// docking: Rapier's own is the one before a ship made this tick has a mass.
fn arm_of(bearer: &EndBearer, end: BlockFace) -> [f64; 3] {
    let at = end.local_centre();
    turn(
        bearer.grid.pose.rotation_matrix(),
        [0, 1, 2].map(|axis| at[axis] - bearer.centre_of_mass[axis]),
    )
}

fn velocity_at(state: &BodyState, arm: [f64; 3]) -> [f64; 3] {
    let spun = cross(state.angular_velocity, arm);
    [0, 1, 2].map(|axis| state.linear_velocity[axis] + spun[axis])
}

impl Bodies {
    /// Lets go the couplings whose ships or ends are gone, couples the ships whose ends have come together slowly and in line, and pulls the others together.
    pub(super) fn couple_joints(&mut self, world: &mut ServerWorld) {
        let Some(settings) = self.config.joints else {
            return;
        };
        self.keep_couplings(world, &settings);
        let frame_keys: Vec<FrameKey> = self.frames.keys().copied().collect();
        for frame_key in frame_keys {
            self.couple_and_pull_in(world, &settings, frame_key);
        }
        self.keep_the_stiffness_true(world);
        self.record_couplings(world);
        self.tell_the_desk_the_pivots(world);
        let now = self.couplings.values().map(Vec::len).sum::<usize>() as u64;
        let holding = |wanted: fn(&Holding) -> bool| {
            self.couplings
                .values()
                .flatten()
                .filter(|coupled| wanted(&coupled.holding))
                .count() as u64
        };
        let hinges = holding(|holding| matches!(holding, Holding::Hinge(_)));
        let axles = holding(|holding| matches!(holding, Holding::Axle(_)));
        self.count(|report| {
            report.couplings = now;
            report.hinges = hinges;
            report.axles = axles;
        });
    }

    /// Parts the joints that `/joint decouple` asked to be parted in this tick (the joint desk has them), **after the step**, when the world has every ship at the place of the end of the tick
    /// (`Bodies::step`): the cars are stepped as they are coupled, so the tick of the command is one as any other. The joint is let go of, and its ends are **held apart**, neither drawn together nor coupled again
    /// while they pull on each other (ends that were just parted are together, and are in line: they would be coupled again in the next tick otherwise; docking's `released` does as much for ships that were just
    /// undocked). **When it was the pair's last joint** the two ships are held apart in the same way, whichever of their ends are near, and a group on a rail is taken off it where it is, as after a hit, and not
    /// before the rail has put it. What has gone, or is in two frames, is not held any more.
    pub(super) fn part_the_joints_asked_to_be_parted(&mut self, world: &mut ServerWorld) {
        let desk = self.config.joint_desk.clone();
        for name in desk.take_requests() {
            let Some((id, joints)) = self.couplings.get(&name.pair).and_then(|joints| {
                joints
                    .iter()
                    .find(|coupled| (coupled.first_end, coupled.second_end) == name.ends)
                    .map(|coupled| (coupled.id, joints.len()))
            }) else {
                continue;
            };
            if joints == 1 {
                // (The rail is for the group as a whole, on its anchor, and would put the anchor alone at the group's centre of mass. The two parts are on rails again when they have been quiet for a while.)
                world.take_group_off_its_rail(name.pair.0);
                desk.hold_apart(name.pair);
            }
            self.let_go_of_joint(name.pair, id);
            desk.hold_ends_apart(name);
            self.count(|report| report.couplings_parted += 1);
        }
        if desk.holds_any_apart() {
            desk.keep_held_apart_only(|(first, second)| {
                world.data().grids().get(first).is_some()
                    && world.data().grids().get(second).is_some()
                    && self.frame_holding_both(first, second).is_some()
            });
        }
        for name in desk.ends_held_apart() {
            if !self.could_pull(world, name) {
                desk.let_go_of_ends(name);
            }
        }
    }

    /// Whether the two ends of a joint are there, their ships in one frame, and where they would pull on each other.
    fn could_pull(&self, world: &ServerWorld, name: JointName) -> bool {
        let Some(settings) = self.config.joints else {
            return false;
        };
        let (first, second) = name.pair;
        let grids = world.data().grids();
        let (Some(frame_key), Some(first_grid), Some(second_grid)) = (
            self.frame_holding_both(first, second),
            grids.get(first),
            grids.get(second),
        ) else {
            return false;
        };
        if !self.has_end(frame_key, first, name.ends.0)
            || !self.has_end(frame_key, second, name.ends.1)
        {
            return false;
        }
        let from = first_grid.pose.position;
        let first_view = BlockFaceView::of(name.ends.0, &first_grid.pose, from);
        let second_view = BlockFaceView::of(name.ends.1, &second_grid.pose, from);
        settings.pulls(
            &first_view,
            &second_view,
            &approach(&first_view, &second_view),
        )
    }

    /// Whether a ship of a frame, or a planet, has this joint end.
    fn has_end(&self, frame_key: FrameKey, id: GridId, end: BlockFace) -> bool {
        self.frames
            .get(&frame_key)
            .and_then(|frame| frame.ships.get(&id))
            .map(|record| &record.joint_ends)
            .or_else(|| self.planet_ends.get(&id).map(|planet| &planet.by_brick))
            .and_then(|ends| ends.get(&end.voxel.split().0))
            .is_some_and(|ends| ends.contains(&end))
    }

    /// The frame that has bodies for both of two grids, if there is one: the frame of a ship that holds the other too, or one of a planet, which has a body in every frame
    /// that is near it (a coupling of a ship and a planet is in the ship's).
    fn frame_holding_both(&self, first: GridId, second: GridId) -> Option<FrameKey> {
        let (first_frame, second_frame) = (self.frame_of(first), self.frame_of(second));
        match (first_frame, second_frame) {
            (Some(one), Some(other)) => (one == other).then_some(one),
            (Some(frame), None) => self.frames[&frame]
                .planets
                .contains_key(&second)
                .then_some(frame),
            (None, Some(frame)) => self.frames[&frame]
                .planets
                .contains_key(&first)
                .then_some(frame),
            (None, None) => None,
        }
    }

    /// Tells the joint desk where each joint is, for the command that parts one (the middle of the first car's end, where the ball is to within a quarter of a metre).
    fn tell_the_desk_the_pivots(&self, world: &ServerWorld) {
        let pivots: Vec<_> = self
            .couplings
            .iter()
            .flat_map(|(key, joints)| joints.iter().map(move |coupled| (key, coupled)))
            .filter_map(|(key, coupled)| {
                let ship = world.data().grids().get(key.0)?;
                let place = ship.pose.local_to_world(WorldPosition::new(
                    BrickCoordinate::ORIGIN,
                    coupled.first_end.local_centre(),
                ))?;
                let name = JointName {
                    pair: *key,
                    ends: (coupled.first_end, coupled.second_end),
                };
                Some((name, (ship.level, place)))
            })
            .collect();
        self.config.joint_desk.set_pivots(pivots);
    }

    /// Tells the world which ships are coupled, for whoever keeps ships by how near the players are (`ServerWorld::coupled_ships`): every coupling there is. One that is gone
    /// is forgotten too, unless a ship of it is in a file: its joint went with the ship's body, but the pair is the same, and the group is kept together while it waits (the
    /// joint is made again when both are in memory and the ends are together, and the pair is let go if they are not). **Nor is a pair forgotten while a ship of it is being made**
    /// (a big ship that has come into memory is coupled when its bricks are made, not before: the group must be kept together meanwhile, or the car that is far from the players
    /// would be put away in the ticks it takes).
    fn record_couplings(&self, world: &mut ServerWorld) {
        let forgotten: Vec<CouplingKey> = world
            .coupled_ships()
            .iter()
            .filter(|key| !self.couplings.contains_key(key))
            .filter(|(first, second)| {
                let in_a_file = |id: &GridId| world.data().grids().get_parked(*id).is_some();
                let being_made = |id: &GridId| {
                    self.frames.values().any(|frame| {
                        frame
                            .ships
                            .get(id)
                            .is_some_and(|record| record.making.is_some())
                    })
                };
                !in_a_file(first) && !in_a_file(second) && !being_made(first) && !being_made(second)
            })
            .copied()
            .collect();
        for (first, second) in forgotten {
            world.set_ships_coupled(first, second, false);
        }
        for &(first, second) in self.couplings.keys() {
            world.set_ships_coupled(first, second, true);
        }
    }

    /// One frame: the ends that can be coupled are, and then each group is pulled by the nearest group that has ends that pull on its own.
    fn couple_and_pull_in(
        &mut self,
        world: &ServerWorld,
        settings: &JointSettings,
        frame_key: FrameKey,
    ) {
        let Some(frame) = self.frames.get(&frame_key) else {
            return;
        };
        let mut groups = Groups::of(frame, &self.couplings, frame_key);
        let candidates = self.joint_pairs(world, settings, frame_key);
        let mut coupled: BTreeSet<(GridId, GridId)> = BTreeSet::new();
        for pair in &candidates {
            let can_couple = !groups.same(pair.first, pair.second)
                && (settings.can_couple(
                    &pair.first_view,
                    &pair.second_view,
                    &pair.how,
                    pair.relative_velocity,
                    pair.relative_spin,
                ) || (pair.saved && settings.together_again(&pair.how)));
            // (Ends that hold nothing are not coupled, whatever else lets a pair be: hinges whose lines cross.)
            let holding = settings.holding(&pair.first_view, &pair.second_view);
            if can_couple
                && let Some(holding) = holding
                && self.make_coupling(
                    settings,
                    frame_key,
                    (pair.first, pair.second),
                    (pair.first_end, pair.second_end),
                    holding,
                )
            {
                groups.join(pair.first, pair.second);
                coupled.insert((pair.first, pair.second));
            }
        }
        self.couple_further_ends(world, settings, frame_key);
        // (Asked again: what has just been coupled is in a joint.)
        let further = self.further_pairs(world, settings, frame_key);
        // The rest are pulled, nearest first, each group by one other at most; and then, of the groups that no other is pulled with, the further ends of two coupled ships. (After the others, so that ends that cannot
        // come together, held off by a block or too heavy to lift, keep no other ship from being pulled.)
        let nearest_first = |a: &&JointPair, b: &&JointPair| {
            a.how
                .distance
                .total_cmp(&b.how.distance)
                .then(a.first.cmp(&b.first))
                .then(a.second.cmp(&b.second))
        };
        let mut pulling: Vec<&JointPair> = candidates
            .iter()
            .filter(|pair| {
                !coupled.contains(&(pair.first, pair.second))
                    && !groups.same(pair.first, pair.second)
                    && settings.pulls(&pair.first_view, &pair.second_view, &pair.how)
            })
            .collect();
        pulling.sort_by(nearest_first);
        // (Only ends that could be coupled where they are going: ends that do not fit would be pulled on for ever.)
        let mut within: Vec<&JointPair> = further
            .iter()
            .filter(|pair| {
                settings.pulls(&pair.first_view, &pair.second_view, &pair.how)
                    && self
                        .holding_that_fits(&settings.whatever_the_lines(), pair)
                        .is_some()
            })
            .collect();
        within.sort_by(nearest_first);
        pulling.append(&mut within);
        let mut busy: BTreeSet<GridId> = BTreeSet::new();
        for pair in pulling {
            let (first_group, second_group) =
                (groups.name_of(pair.first), groups.name_of(pair.second));
            if busy.contains(&first_group) || busy.contains(&second_group) {
                continue;
            }
            // (Sized by what the end answers a force with, not by the mass of the group: `mass_at_an_end`.)
            let Some(direction) = settings.pull_direction(pair.how.gap, pair.relative_velocity)
            else {
                continue;
            };
            let at_the_end = |id: GridId, arm: [f64; 3]| {
                if !self.is_moved_by_a_pull(frame_key, &groups, pair, id) {
                    return None;
                }
                let record = self.frames.get(&frame_key)?.ships.get(&id)?;
                let ship = world.data().grids().get(id)?;
                record.mass_at_an_end(ship.pose.rotation_matrix(), arm, direction)
            };
            let Some(mass) = effective_mass(
                at_the_end(pair.first, pair.first_arm),
                at_the_end(pair.second, pair.second_arm),
            ) else {
                continue;
            };
            busy.insert(first_group);
            busy.insert(second_group);
            self.pull(world, settings, frame_key, pair, mass, &groups);
        }
    }

    /// What became of a coupling: both ships are there and in one frame, both ends are still there, and the joint is in that frame's body world or is not.
    fn coupling_state(
        &self,
        world: &ServerWorld,
        key: CouplingKey,
        coupled: Coupled,
    ) -> CouplingState {
        let (first, second) = key;
        if world.data().grids().get(first).is_none() || world.data().grids().get(second).is_none() {
            return CouplingState::Gone;
        }
        // (A planet is in every frame near it, so the frame of a coupling is the one the ship of it is in: the planet must be in that one too.)
        let (Some(frame_key), second_frame) = (
            self.frame_of(first).or_else(|| self.frame_of(second)),
            self.frame_of(second).or_else(|| self.frame_of(first)),
        ) else {
            return CouplingState::Gone;
        };
        let Some(frame) = self.frames.get(&frame_key) else {
            return CouplingState::Gone;
        };
        if second_frame != Some(frame_key)
            || !self.has_end(frame_key, first, coupled.first_end)
            || !self.has_end(frame_key, second, coupled.second_end)
        {
            return CouplingState::Gone;
        }
        let in_place = frame_key == coupled.frame
            && frame
                .bodies
                .couplings_of(BodyId(first.get()))
                .contains(&coupled.id);
        if in_place {
            CouplingState::Holds
        } else {
            CouplingState::Moved(frame_key)
        }
    }

    /// Lets go the couplings whose ships or ends are gone, and makes the joints again of those whose ships are in another frame than the joint (a group is moved whole).
    fn keep_couplings(&mut self, world: &ServerWorld, settings: &JointSettings) {
        let states: Vec<(CouplingKey, CouplingId, CouplingState)> = self
            .couplings
            .iter()
            .flat_map(|(key, joints)| joints.iter().map(move |coupled| (*key, *coupled)))
            .map(|(key, coupled)| (key, coupled.id, self.coupling_state(world, key, coupled)))
            .collect();
        for (key, id, state) in states {
            match state {
                CouplingState::Holds => {}
                CouplingState::Moved(frame_key) => {
                    if !self.remake_joint(settings, key, id, frame_key) {
                        self.let_go_of_joint(key, id);
                    }
                }
                CouplingState::Gone => self.let_go_of_joint(key, id),
            }
        }
    }

    /// Makes the joint of a coupling again in the frame its ships have gone to, as it was: the same ends, the same pivots. It is not a coupling made.
    fn remake_joint(
        &mut self,
        settings: &JointSettings,
        key: CouplingKey,
        id: CouplingId,
        frame_key: FrameKey,
    ) -> bool {
        let Some(coupled) = self.joint(key, id) else {
            return false;
        };
        if !self.join_bodies(settings, frame_key, key, &coupled) {
            return false;
        }
        if let Some(record) = self
            .couplings
            .get_mut(&key)
            .and_then(|joints| joints.iter_mut().find(|record| record.id == id))
        {
            record.frame = frame_key;
            // (The joint is made again as a ball; if the world says the pair is rigid, it is made rigid again at the turn the bodies have in the new frame, in this tick.)
            record.rigid = false;
        }
        self.count(|report| report.couplings_moved += 1);
        true
    }

    /// A joint of a pair, by its number.
    fn joint(&self, key: CouplingKey, id: CouplingId) -> Option<Coupled> {
        self.couplings
            .get(&key)?
            .iter()
            .find(|coupled| coupled.id == id)
            .copied()
    }

    /// Takes one joint away: from the body world if it still has it, and the dials and the sleep of a ship that is in no other. A pair with no joint left is not coupled.
    fn let_go_of_joint(&mut self, key: CouplingKey, joint: CouplingId) {
        let Some(coupled) = self.joint(key, joint) else {
            return;
        };
        if let Some(joints) = self.couplings.get_mut(&key) {
            joints.retain(|record| record.id != joint);
            if joints.is_empty() {
                self.couplings.remove(&key);
            }
        }
        // (A frame that is gone took its bodies with it.)
        if let Some(frame) = self.frames.get_mut(&coupled.frame) {
            let _ = frame.bodies.decouple(coupled.id);
        }
        for id in [key.0, key.1] {
            let Some(frame) = self
                .frame_of(id)
                .and_then(|frame_key| self.frames.get_mut(&frame_key))
            else {
                continue;
            };
            let body = BodyId(id.get());
            if frame.bodies.couplings_of(body).is_empty() {
                let _ = frame.bodies.set_solver_dials(body, SolverDials::default());
                let _ = frame.bodies.set_can_sleep(body, true);
            }
        }
    }

    /// The frame that a ship's coupled partner is in, if it has one that is in a frame: a ship that has to be put in a frame goes to its partner's, if it is near enough.
    pub(super) fn frame_of_a_coupled_partner(&self, id: GridId) -> Option<FrameKey> {
        self.couplings
            .keys()
            .filter_map(|&(first, second)| match (first == id, second == id) {
                (true, _) => Some(second),
                (_, true) => Some(first),
                _ => None,
            })
            .find_map(|partner| self.frame_of(partner))
    }

    /// These ships and every ship coupled to them, directly or through others.
    pub(super) fn coupled_with(&self, ships: &BTreeSet<GridId>) -> BTreeSet<GridId> {
        let mut found = ships.clone();
        let mut queue: Vec<GridId> = ships.iter().copied().collect();
        while let Some(id) = queue.pop() {
            for &(first, second) in self.couplings.keys() {
                let other = match (first == id, second == id) {
                    (true, _) => second,
                    (_, true) => first,
                    _ => continue,
                };
                if found.insert(other) {
                    queue.push(other);
                }
            }
        }
        found
    }

    /// The ships and planets of a frame that have ends to couple, in order of identifier (a pair is named by the lower identifier first, as the world and the joint desk have it).
    fn end_bearers<'a>(&'a self, world: &'a ServerWorld, frame: &'a Frame) -> Vec<EndBearer<'a>> {
        let mut bearers: Vec<EndBearer> = frame
            .ships
            .iter()
            .filter_map(|(id, record)| {
                let ship = world.data().grids().get(*id)?;
                // (A ship that is being made has the joint ends of the bricks made so far: it is coupled when it is made.)
                (!ship.frozen && !record.joint_ends.is_empty() && record.making.is_none())
                    .then_some(EndBearer {
                        id: *id,
                        ends: &record.joint_ends,
                        kind: record.kind,
                        centre_of_mass: record.centre_of_mass,
                        grid: ship,
                    })
            })
            .collect();
        // (A planet's ends are of the blocks built on it. It cannot be pulled, so it is a fixed body here whatever it does itself, and the middle of its body is its grid's origin.)
        bearers.extend(frame.planets.keys().filter_map(|id| {
            let grid = world.data().grids().get(*id)?;
            let ends = &self.planet_ends.get(id)?.by_brick;
            (!ends.is_empty()).then_some(EndBearer {
                id: *id,
                ends,
                kind: BodyKind::Fixed,
                centre_of_mass: [0.0; 3],
                grid,
            })
        }));
        // (A pair is named by the lower identifier first, as the world and the joint desk have it.)
        bearers.sort_by_key(|bearer| bearer.id);
        bearers
    }

    /// For every two ships of a frame that have ends that pull on each other, and are not coupled, the closest pair of ends, in order of ship. Ships that are frozen and pairs of
    /// which neither can move have none.
    fn joint_pairs(
        &self,
        world: &ServerWorld,
        settings: &JointSettings,
        frame_key: FrameKey,
    ) -> Vec<JointPair> {
        let mut pairs = Vec::new();
        let Some(frame) = self.frames.get(&frame_key) else {
            return pairs;
        };
        let bearers = self.end_bearers(world, frame);
        for (index, first) in bearers.iter().enumerate() {
            let (first_id, first_ship) = (first.id, first.grid);
            for second in &bearers[index + 1..] {
                let (second_id, second_ship) = (second.id, second.grid);
                // (A pair of which a ship rides a rail is pulled over the rails, and coupled when it touches: `rail_joints.rs`.)
                if (first.kind == BodyKind::Fixed && second.kind == BodyKind::Fixed)
                    || self.couplings.contains_key(&(first_id, second_id))
                    || is_a_rail_pair(world, first_id, second_id)
                {
                    continue;
                }
                let held_apart = self.config.joint_desk.is_held_apart((first_id, second_id));
                let saved = world.coupled_ships().contains(&(first_id, second_id));
                let from = first_ship.pose.position;
                let mut best: Option<(
                    BlockFace,
                    BlockFace,
                    BlockFaceView,
                    BlockFaceView,
                    Approach,
                )> = None;
                for first_end in first.ends.values().flatten() {
                    let first_view = BlockFaceView::of(*first_end, &first_ship.pose, from);
                    for second_end in second.ends.values().flatten() {
                        let second_view = BlockFaceView::of(*second_end, &second_ship.pose, from);
                        let how = approach(&first_view, &second_view);
                        if self.config.joint_desk.are_ends_held_apart(JointName {
                            pair: (first_id, second_id),
                            ends: (*first_end, *second_end),
                        }) {
                            continue;
                        }
                        // (A pair the world has saved is made again whatever the line-up and the speeds, by ends of one kind only.)
                        if ((saved && first_end.kind() == second_end.kind())
                            || settings.pulls(&first_view, &second_view, &how))
                            && best
                                .as_ref()
                                .is_none_or(|top| how.distance < top.4.distance)
                        {
                            best = Some((*first_end, *second_end, first_view, second_view, how));
                        }
                    }
                }
                let Some((first_end, second_end, first_view, second_view, how)) = best else {
                    // (A pair that was parted and whose ends no longer pull on each other is let go of: it is drawn together and coupled again if the ends come back.)
                    if held_apart {
                        self.config.joint_desk.let_go_of((first_id, second_id));
                    }
                    continue;
                };
                if held_apart {
                    continue;
                }
                let (Some(first_state), Some(second_state)) = (
                    frame.bodies.state(BodyId(first_id.get())),
                    frame.bodies.state(BodyId(second_id.get())),
                ) else {
                    continue;
                };
                let (first_arm, second_arm) =
                    (arm_of(first, first_end), arm_of(second, second_end));
                let (first_velocity, second_velocity) = (
                    velocity_at(&first_state, first_arm),
                    velocity_at(&second_state, second_arm),
                );
                pairs.push(JointPair {
                    first: first_id,
                    second: second_id,
                    first_end,
                    second_end,
                    first_view,
                    second_view,
                    how,
                    saved,
                    further: false,
                    first_arm,
                    second_arm,
                    relative_velocity: [0, 1, 2]
                        .map(|axis| second_velocity[axis] - first_velocity[axis]),
                    relative_spin: [0, 1, 2].map(|axis| {
                        second_state.angular_velocity[axis] - first_state.angular_velocity[axis]
                    }),
                });
            }
        }
        pairs
    }

    /// Couples further ends of the ships of a frame that are coupled already (see the module): ends that are in no joint, that are together as a new coupling asks or at one place as a saved pair's are, that hold
    /// something, and whose pivots fit those the pair has. The nearest first.
    fn couple_further_ends(
        &mut self,
        world: &ServerWorld,
        settings: &JointSettings,
        frame_key: FrameKey,
    ) {
        for pair in self.further_pairs(world, settings, frame_key) {
            let can_couple = settings.can_couple(
                &pair.first_view,
                &pair.second_view,
                &pair.how,
                pair.relative_velocity,
                pair.relative_spin,
            ) || settings.together_again(&pair.how);
            // (Asked again for each: a pair of ends taken just now may have used an end of this one, or may not fit with it.)
            if can_couple
                && !self.is_in_a_joint(pair.first, pair.first_end)
                && !self.is_in_a_joint(pair.second, pair.second_end)
                && let Some(holding) = self.holding_that_fits(settings, &pair)
            {
                self.make_coupling(
                    settings,
                    frame_key,
                    (pair.first, pair.second),
                    (pair.first_end, pair.second_end),
                    holding,
                );
            }
        }
    }

    /// What further ends of two coupled ships would hold, if their pivots fit those of the joints the two have.
    fn holding_that_fits(&self, settings: &JointSettings, pair: &JointPair) -> Option<Holding> {
        let joints = self.couplings.get(&(pair.first, pair.second))?;
        let holding = settings.holding(&pair.first_view, &pair.second_view)?;
        let pivots: Vec<(QuarterPoint, QuarterPoint)> = joints
            .iter()
            .flat_map(|coupled| pivots_of(coupled.holding, coupled.first_end, coupled.second_end))
            .chain(pivots_of(holding, pair.first_end, pair.second_end))
            .collect();
        pivots_fit_together(&pivots).then_some(holding)
    }

    /// Whether an end of a ship is in a joint already.
    fn is_in_a_joint(&self, id: GridId, end: BlockFace) -> bool {
        self.couplings.iter().any(|(&(first, second), joints)| {
            joints.iter().any(|coupled| {
                (first == id && coupled.first_end == end)
                    || (second == id && coupled.second_end == end)
            })
        })
    }

    /// The pairs of ends of coupled ships of a frame that are in no joint and not held apart, and that pull on each other or are at one place, nearest first.
    fn further_pairs(
        &self,
        world: &ServerWorld,
        settings: &JointSettings,
        frame_key: FrameKey,
    ) -> Vec<JointPair> {
        let Some(frame) = self.frames.get(&frame_key) else {
            return Vec::new();
        };
        if self.couplings.is_empty() {
            return Vec::new();
        }
        let bearers = self.end_bearers(world, frame);
        let bearer = |id: GridId| {
            bearers
                .binary_search_by_key(&id, |bearer| bearer.id)
                .ok()
                .map(|index| &bearers[index])
        };
        let mut found = Vec::new();
        for &key in self.couplings.keys() {
            let (Some(first), Some(second)) = (bearer(key.0), bearer(key.1)) else {
                continue;
            };
            if first.kind == BodyKind::Fixed && second.kind == BodyKind::Fixed {
                continue;
            }
            let from = first.grid.pose.position;
            for first_end in first.ends.values().flatten() {
                let first_view = BlockFaceView::of(*first_end, &first.grid.pose, from);
                for second_end in second.ends.values().flatten() {
                    let second_view = BlockFaceView::of(*second_end, &second.grid.pose, from);
                    let how = approach(&first_view, &second_view);
                    // (Almost every pair of ends is none of these.)
                    if !(settings.pulls(&first_view, &second_view, &how)
                        || settings.together_again(&how))
                        || self.is_in_a_joint(first.id, *first_end)
                        || self.is_in_a_joint(second.id, *second_end)
                        || self.config.joint_desk.are_ends_held_apart(JointName {
                            pair: key,
                            ends: (*first_end, *second_end),
                        })
                    {
                        continue;
                    }
                    let (Some(first_state), Some(second_state)) = (
                        frame.bodies.state(BodyId(first.id.get())),
                        frame.bodies.state(BodyId(second.id.get())),
                    ) else {
                        continue;
                    };
                    let (first_arm, second_arm) =
                        (arm_of(first, *first_end), arm_of(second, *second_end));
                    let first_velocity = velocity_at(&first_state, first_arm);
                    let second_velocity = velocity_at(&second_state, second_arm);
                    found.push(JointPair {
                        first: first.id,
                        second: second.id,
                        first_end: *first_end,
                        second_end: *second_end,
                        first_view,
                        second_view,
                        how,
                        saved: true,
                        further: true,
                        first_arm,
                        second_arm,
                        relative_velocity: [0, 1, 2]
                            .map(|axis| second_velocity[axis] - first_velocity[axis]),
                        relative_spin: [0, 1, 2].map(|axis| {
                            second_state.angular_velocity[axis] - first_state.angular_velocity[axis]
                        }),
                    });
                }
            }
        }
        // (A stable sort: ends at the same distance stay in the order of pair and ends.)
        found.sort_by(|near, far| near.how.distance.total_cmp(&far.how.distance));
        found
    }

    /// Makes a joint of two ships at two of their ends (see [`pivots_of`]): the faces are at one place to within the coupling distance and the solver pulls the pivots together. Both ships get the extra substeps of
    /// the settings and may not sleep. Whether it was made.
    fn make_coupling(
        &mut self,
        settings: &JointSettings,
        frame_key: FrameKey,
        key: CouplingKey,
        (first_end, second_end): (BlockFace, BlockFace),
        holding: Holding,
    ) -> bool {
        let coupled = Coupled {
            id: CouplingId(self.next_coupling),
            frame: frame_key,
            first_end,
            second_end,
            holding,
            rigid: false,
        };
        if !self.join_bodies(settings, frame_key, key, &coupled) {
            return false;
        }
        self.next_coupling += 1;
        self.couplings.entry(key).or_default().push(coupled);
        self.count(|report| report.couplings_made += 1);
        true
    }

    /// Makes the joint of a coupling in the body world of a frame: a ball at the middle of the two faces, and for both ships the extra substeps of the settings and no sleep.
    fn join_bodies(
        &mut self,
        settings: &JointSettings,
        frame_key: FrameKey,
        key: CouplingKey,
        coupled: &Coupled,
    ) -> bool {
        let Some(frame) = self.frames.get_mut(&frame_key) else {
            return false;
        };
        let (first, second) = (BodyId(key.0.get()), BodyId(key.1.get()));
        let voxels = |point: QuarterPoint| point.map(|part| part as f64 / 4.0);
        let pivots: Vec<PivotPair> =
            pivots_of(coupled.holding, coupled.first_end, coupled.second_end)
                .into_iter()
                .map(|(first, second)| PivotPair {
                    first: voxels(first),
                    second: voxels(second),
                })
                .collect();
        // (Contacts between the two ships stay on: the owner, 2026-11-09.)
        if frame
            .bodies
            .couple(
                coupled.id,
                first,
                second,
                &pivots,
                CouplingOptions::default(),
            )
            .is_err()
        {
            return false;
        }
        for body in [first, second] {
            let _ = frame.bodies.set_solver_dials(
                body,
                SolverDials {
                    extra_substeps: settings.extra_substeps,
                    extra_passes: 0,
                },
            );
            let _ = frame.bodies.set_can_sleep(body, false);
        }
        true
    }

    /// Whether a pull of these ends moves a ship: its group can move, or, for further ends of two ships that are coupled, the ship itself can (a car coupled to the ground is moved against the ground).
    fn is_moved_by_a_pull(
        &self,
        frame_key: FrameKey,
        groups: &Groups,
        pair: &JointPair,
        id: GridId,
    ) -> bool {
        if pair.further {
            self.frames
                .get(&frame_key)
                .and_then(|frame| frame.ships.get(&id))
                .is_some_and(|record| record.kind != BodyKind::Fixed)
        } else {
            groups.mass_moved_by_a_pull_on(id).is_some()
        }
    }

    /// Pulls two ends toward each other: each of the two ships whose group can move gets the same force, the other way, at its end (as docking's is, owner, 2026-11-09), whatever
    /// it weighs; the group that weighs less moves more. A pull at an end that is away from the centre of mass swings the ship, and two ends side by side swing the two ships
    /// against each other, so the spin of the ships against each other is slowed by a torque against it (equal and opposite, `damping_torque_limit` at most): without it
    /// that spin stays (more than the 0.2 radians a second a coupling allows) and the pair is never coupled (found by the test of two pairs of ends between two cars,
    /// `tests/joint_coupling.rs`). Nothing turns the ships into line. A ball turns however it is.
    fn pull(
        &mut self,
        world: &ServerWorld,
        settings: &JointSettings,
        frame_key: FrameKey,
        pair: &JointPair,
        mass: f64,
        groups: &Groups,
    ) {
        let on_second = settings.pull_on_second(pair.how.gap, pair.relative_velocity, mass);
        // The inertia that the spin is slowed against: each ship's own tensor, about its centre of mass, in the world's axes.
        let moved = [pair.first, pair.second]
            .map(|id| self.is_moved_by_a_pull(frame_key, groups, pair, id));
        let inertia_of = |id: GridId| -> Option<Inertia> {
            if !self.is_moved_by_a_pull(frame_key, groups, pair, id) {
                return None;
            }
            let record = self.frames.get(&frame_key)?.ships.get(&id)?;
            let ship = world.data().grids().get(id)?;
            record.inertia_in_the_worlds_axes(ship.pose.rotation_matrix())
        };
        let damping = settings.spin_damping_between(
            pair.relative_spin,
            inertia_of(pair.first),
            inertia_of(pair.second),
        );
        let Some(frame) = self.frames.get_mut(&frame_key) else {
            return;
        };
        for (id, arm, sign, moves) in [
            (pair.first, pair.first_arm, -1.0, moved[0]),
            (pair.second, pair.second_arm, 1.0, moved[1]),
        ] {
            if !moves {
                continue;
            }
            let force = on_second.map(|component| component * sign);
            let lever = cross(arm, force);
            let torque = [0, 1, 2].map(|axis| lever[axis] + damping[axis] * sign);
            let body = BodyId(id.get());
            let _ = frame.bodies.apply_force(body, force, None);
            let _ = frame.bodies.apply_torque(body, torque);
        }
    }
}
