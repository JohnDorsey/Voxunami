//! What a command that parts coupled cars and the plugin that couples them tell each other (`docs/decisions/joints-and-cars.md`, "The command").
//!
//! The plugin that moves the ships lives behind a lock of its own and a command cannot ask it anything, as the command for docking asks [`crate::Docking`], which both share. The
//! joint desk is what the two share for joints: **the pivots of the joints** (the plugin tells them in each tick, so that a command can say which joint is the nearest the
//! player and answer at once), **the requests** to part a joint (the plugin takes them at the start of its next tick), and **what is held apart**, which is not drawn together
//! or coupled again while the ends are where they were, as the ships a docking command cut apart are not docked again (`Docking::released`): the two ends of a joint that was parted, and the two ships when it was
//! their last. And **the locks that are wanted**: a
//! player asked for two coupled cars to be turned into line and made one ship, which the plugin does when it can, and goes on trying until it has, the pair is parted or the lock is
//! taken back; a lock that is wanted is told to the plugin by the desk and not taken by it, as a request is. A clone is the same desk.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use voxel_space::{GridId, LevelIndex, WorldPosition};

use crate::docking::BlockFace;

/// A pair of coupled cars, the lower identifier first.
pub type CoupledPair = (GridId, GridId);

/// One joint of a pair of cars, which may have several: named by the ends it is at, the end of the first car of the pair first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct JointName {
    pub pair: CoupledPair,
    pub ends: (BlockFace, BlockFace),
}

#[derive(Debug, Default)]
struct Desk {
    /// The places of the joints, one or more of a pair.
    pivots: Vec<(JointName, (LevelIndex, WorldPosition))>,
    requests: BTreeSet<JointName>,
    held_apart: BTreeSet<CoupledPair>,
    ends_held_apart: BTreeSet<JointName>,
    locks_wanted: BTreeSet<CoupledPair>,
    /// The pairs whose swing is being braked before they are made rigid, with the seconds left to brake over.
    brakes: BTreeMap<CoupledPair, f64>,
    /// The pairs that wait to be let turn again, with the seconds left to wait.
    mobilizations: BTreeMap<CoupledPair, f64>,
}

/// The record that a command for joints and the plugin that couples cars share (see the module).
#[derive(Clone, Debug, Default)]
pub struct JointDesk {
    desk: Arc<Mutex<Desk>>,
}

impl JointDesk {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Tells where the pivot of each joint there is now is, the places of the last tick replaced (the plugin does this in every tick).
    pub fn set_pivots(
        &self,
        pivots: impl IntoIterator<Item = (JointName, (LevelIndex, WorldPosition))>,
    ) {
        self.desk().pivots = pivots.into_iter().collect();
    }

    /// The pairs in `level` that have a pivot within `reach` voxels of `place`, nearest first (a tie is the pair that is first in order), each once with how far its nearest pivot is.
    pub fn couplings_within(
        &self,
        level: LevelIndex,
        place: WorldPosition,
        reach: f64,
    ) -> Vec<(f64, CoupledPair)> {
        let mut found = BTreeSet::new();
        self.joints_within(level, place, reach)
            .into_iter()
            .filter(|(_, joint)| found.insert(joint.pair))
            .map(|(distance, joint)| (distance, joint.pair))
            .collect()
    }

    /// The joints in `level` whose pivots are within `reach` voxels of `place`, nearest first (a tie is the joint that is first in order: of pair, then of ends), each with how far its pivot is.
    pub fn joints_within(
        &self,
        level: LevelIndex,
        place: WorldPosition,
        reach: f64,
    ) -> Vec<(f64, JointName)> {
        let desk = self.desk();
        let mut near: Vec<(f64, JointName)> = desk
            .pivots
            .iter()
            .filter(|(_, (pivot_level, _))| *pivot_level == level)
            .map(|(joint, (_, pivot))| {
                let arm = pivot.relative_to(place);
                (
                    arm.iter().map(|part| part * part).sum::<f64>().sqrt(),
                    *joint,
                )
            })
            .filter(|(distance, _)| *distance <= reach)
            .collect();
        near.sort_by(|(near, one), (far, other)| near.total_cmp(far).then(one.cmp(other)));
        near
    }

    /// How many joints a pair has, as the plugin last told.
    pub fn joints_of(&self, pair: CoupledPair) -> usize {
        self.desk()
            .pivots
            .iter()
            .filter(|(joint, _)| joint.pair == pair)
            .count()
    }

    /// Asks for a joint to be parted: the plugin lets go of it in its next tick and holds its ends apart (see [`JointDesk::are_ends_held_apart`]), and the two ships too if it was their last. A lock that was
    /// wanted of the pair, and a brake or a wait, are not wanted any more.
    pub fn decouple(&self, joint: JointName) {
        let mut desk = self.desk();
        desk.locks_wanted.remove(&joint.pair);
        desk.brakes.remove(&joint.pair);
        desk.mobilizations.remove(&joint.pair);
        desk.requests.insert(joint);
    }

    /// Asks for a pair to be locked: the plugin turns the two cars into line and makes them one ship, and goes on trying until it is done, the pair is parted or the lock is
    /// [cancelled](JointDesk::cancel_lock).
    pub fn lock(&self, pair: CoupledPair) {
        self.desk().locks_wanted.insert(pair);
    }

    /// Whether a lock is wanted of a pair.
    pub fn is_lock_wanted(&self, pair: CoupledPair) -> bool {
        self.desk().locks_wanted.contains(&pair)
    }

    /// The pairs that are wanted locked, in order of pair (asking does not take them).
    pub fn locks_wanted(&self) -> BTreeSet<CoupledPair> {
        self.desk().locks_wanted.clone()
    }

    /// Takes back the lock that is wanted of a pair, if one is.
    pub fn cancel_lock(&self, pair: CoupledPair) {
        self.desk().locks_wanted.remove(&pair);
    }

    /// Asks for a pair to be made rigid at the turn it has, after its swing has been braked over `seconds` (none: at once): the plugin slows the cars' turn against each other, and
    /// makes the pair rigid when it has stopped or the time is up. A lock that was wanted of the pair is not wanted any more (a lock turns the cars, and this holds them); asking
    /// again for a pair that is braking says the new time.
    pub fn immobilize(&self, pair: CoupledPair, seconds: f64) {
        let mut desk = self.desk();
        desk.locks_wanted.remove(&pair);
        desk.mobilizations.remove(&pair);
        desk.brakes.insert(pair, seconds);
    }

    /// Whether a pair is being braked to be made rigid.
    pub fn is_braking(&self, pair: CoupledPair) -> bool {
        self.desk().brakes.contains_key(&pair)
    }

    /// The pairs that are being braked, in order of pair, with the seconds left (asking does not take them).
    pub fn brakes(&self) -> BTreeMap<CoupledPair, f64> {
        self.desk().brakes.clone()
    }

    /// Sets the seconds left of a pair that is braking (nothing for a pair that is not).
    pub fn set_brake_left(&self, pair: CoupledPair, seconds: f64) {
        if let Some(left) = self.desk().brakes.get_mut(&pair) {
            *left = seconds;
        }
    }

    /// Ends the braking of a pair, if it is braking.
    pub fn end_brake(&self, pair: CoupledPair) {
        self.desk().brakes.remove(&pair);
    }

    /// Keeps the brakes of the pairs that `still_there` says are, and ends the rest.
    pub fn keep_brakes_only(&self, still_there: impl Fn(CoupledPair) -> bool) {
        self.desk().brakes.retain(|pair, _| still_there(*pair));
    }

    /// Asks for a pair to be let turn again after `seconds` (none: at once): a brake it had and a lock that was wanted of it are taken back now, and the plugin lets the pair go when
    /// the time is up if it is rigid by then. Asking again for a pair that waits says the new time.
    pub fn mobilize(&self, pair: CoupledPair, seconds: f64) {
        let mut desk = self.desk();
        desk.locks_wanted.remove(&pair);
        desk.brakes.remove(&pair);
        desk.mobilizations.insert(pair, seconds);
    }

    /// Whether a pair waits to be let turn again.
    pub fn is_mobilizing(&self, pair: CoupledPair) -> bool {
        self.desk().mobilizations.contains_key(&pair)
    }

    /// The pairs that wait to be let turn again, in order of pair, with the seconds left (asking does not take them).
    pub fn mobilizations(&self) -> BTreeMap<CoupledPair, f64> {
        self.desk().mobilizations.clone()
    }

    /// Sets the seconds left of a pair that waits to be let turn again (nothing for a pair that does not).
    pub fn set_mobilization_left(&self, pair: CoupledPair, seconds: f64) {
        if let Some(left) = self.desk().mobilizations.get_mut(&pair) {
            *left = seconds;
        }
    }

    /// Ends the waiting of a pair, if it waits.
    pub fn end_mobilization(&self, pair: CoupledPair) {
        self.desk().mobilizations.remove(&pair);
    }

    /// Keeps the waiting of the pairs that `still_there` says are, and ends the rest.
    pub fn keep_mobilizations_only(&self, still_there: impl Fn(CoupledPair) -> bool) {
        self.desk()
            .mobilizations
            .retain(|pair, _| still_there(*pair));
    }

    /// Keeps the locks wanted of the pairs that `still_there` says are, and takes back the rest.
    pub fn keep_locks_only(&self, still_there: impl Fn(CoupledPair) -> bool) {
        self.desk().locks_wanted.retain(|pair| still_there(*pair));
    }

    /// The requests made since they were last taken, in order of pair; they are not asked for again.
    pub fn take_requests(&self) -> BTreeSet<JointName> {
        std::mem::take(&mut self.desk().requests)
    }

    /// A pair that is to be neither drawn together nor coupled until [`JointDesk::let_go_of`] it.
    pub fn hold_apart(&self, pair: CoupledPair) {
        self.desk().held_apart.insert(pair);
    }

    /// Whether a pair is held apart.
    pub fn is_held_apart(&self, pair: CoupledPair) -> bool {
        self.desk().held_apart.contains(&pair)
    }

    /// Lets a pair be drawn together and coupled again.
    pub fn let_go_of(&self, pair: CoupledPair) {
        self.desk().held_apart.remove(&pair);
    }

    /// Whether any pair is held apart (asked of every ship pair in every tick, so cheap).
    pub(crate) fn holds_any_apart(&self) -> bool {
        !self.desk().held_apart.is_empty()
    }

    /// The two ends of a joint that are to be neither drawn together nor coupled while they are where they could pull on each other.
    pub fn hold_ends_apart(&self, joint: JointName) {
        self.desk().ends_held_apart.insert(joint);
    }

    /// Whether the ends of a joint are held apart.
    pub fn are_ends_held_apart(&self, joint: JointName) -> bool {
        self.desk().ends_held_apart.contains(&joint)
    }

    /// The ends that are held apart, in order.
    pub(crate) fn ends_held_apart(&self) -> BTreeSet<JointName> {
        self.desk().ends_held_apart.clone()
    }

    /// Lets the ends of a joint be drawn together and coupled again.
    pub fn let_go_of_ends(&self, joint: JointName) {
        self.desk().ends_held_apart.remove(&joint);
    }

    /// Keeps the pairs held apart that `still_there` says are, and lets go of the rest.
    pub(crate) fn keep_held_apart_only(&self, still_there: impl Fn(CoupledPair) -> bool) {
        self.desk().held_apart.retain(|pair| still_there(*pair));
    }
}
