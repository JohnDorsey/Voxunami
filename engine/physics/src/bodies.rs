use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rapier3d::prelude::*;
use voxel_space::{
    BRICK_EDGE_LENGTH, BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition,
};

use crate::mass::BodyMass;
use crate::real::{array, matrix, vector, world_position};
use crate::sweep::{Reach, Sweep, SweptBricks, swept_bricks, visit_bricks_by_first_margin};
use crate::terrain::{BrickHint, Collision, CollisionSource, build_brick};
use region_octree::BrickCube;

mod bounce;
mod breaking;
mod buried_faces;
mod couplings;
mod first_touch;
mod ghost_support;
mod sleeping;
mod squish;
mod surfaces;
mod voxel_cast;
mod voxel_chunks;

use breaking::Breaking;
pub use breaking::{Breaker, Part};
use buried_faces::LevelTerrain;
use couplings::Coupling;
pub use couplings::{CouplingError, CouplingId, CouplingOptions, PivotPair, SolverDials};
use ghost_support::Piece;
pub use ghost_support::{Correction, StepPlan};
use squish::SquishMemory;
use surfaces::{BrickSurfaces, ContactHooks};
use voxel_chunks::set_brick_voxels;

const EDGE: usize = BRICK_EDGE_LENGTH;

/// The coefficient of friction of the colliders of a body: what a voxel of it rubs with that has no surface of its own (terrain's is Rapier's own, 0.5).
const BODY_FRICTION: Real = 0.6;

/// Which body: a number the caller chooses (for a ship, its grid's number).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId(pub u64);

/// How a body moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    /// Gravity, forces and collisions move it.
    Dynamic,
    /// It stays where it is, and everything else collides with it.
    Fixed,
    /// It goes at its velocity, whatever is on it or pushes it: gravity and collisions do not move it, and what rests on it is carried (a planet on a rail, a
    /// platform that is moved by hand). The velocities are the ones it is given with [`BodyWorld::set_state`] or when it is added.
    Kinematic,
}

/// Where a body is and how it moves, in the world: the position of its origin, its orientation, and its velocities (per second; the angular one
/// as an axis scaled by the turn in radians).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyState {
    pub position: WorldPosition,
    pub orientation: Orientation,
    pub linear_velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
}

/// The farthest, in voxels, that the fastest point of a body is let move in one solver step.
const MOST_A_STEP_MOVES: Real = 0.8;
/// The most solver steps a tick is cut into, which bounds the cost of a fast body: 24 keep a body to 0.8 voxels a step up to 384 voxels a second
/// (at 20 ticks a second); faster, a step is longer than that.
const MOST_STEPS: u32 = 24;

/// The passes over its constraints that the solver makes for every body in a piece that is solved as a hit, beyond its own: what makes a hit come out as momentum says and not as a chain of joints gives way. A
/// stranger on a rigid chain of four keeps 0.04 to 0.14 of its speed with none, where 0.2 is true; the 15 that this is were found by the study of `docs/history/loop-probe.md`,
/// section 18 (the rest noise of landing gear on a carrier, 113 mm/s, goes to nothing with them). The settling passes ([`SETTLING_PASSES`], section 20) do most of the same work
/// since: with them alone the chain keeps 0.1985 to 0.1994 and with these as well 0.1988 to 0.2000, and the turn of a head-on hit is theirs (two cubes that meet squarely turned at
/// 0.01 radians a second at 60 voxels a second with these and one settling pass, and under 5e-15 with the settling passes and none of these). Rapier runs the largest request of a
/// connected set of bodies (the contacts and the joints between them) on all of it, so what touches a chain is solved with it, and a body that touches nothing has no constraint to
/// make passes over. What they cost is paid by a body that is awake and touching (a ship at rest on the ground, awake, went from 15 to 35 microseconds a tick with them,
/// measured): a body that is asleep costs nothing, and they are made in a piece that is solved as a hit (the settling passes are), and in none between hits
/// (`BodySettings::solver_between_hits`; `docs/history/loop-probe.md`, section 22: an awake ship at rest costs what it cost before step 4c-5-A).
const HIT_PASSES: usize = 15;

/// How many settling passes the solver makes ([`BodySettings::settling_passes`]). Rapier solves each part of a step with a bias that pushes bodies out of each other, moves them,
/// and then takes that speed away again with a second solve, whose passes these are; its own is one. A contact is soft, so in a short piece of a step it lets a large part of the
/// speed through (0.09 of it in a piece of 5 milliseconds against terrain, 0.56 in one of 0.4), and one pass over the four points of a cube that lands leaves 0.04 of that as speed
/// up and as a turn: a cube that landed squarely at 150 voxels a second went up at up to 3.3 voxels a second and turned at up to 4.8 radians a second, by the moment of the step.
/// Each further pass leaves about 0.6 of what the one before left. With 16 the same landing leaves under 0.001 of each, two cubes that meet squarely turn by under 5e-15 radians a second,
/// and a ship on four legs does not bounce or turn at any speed from 5 to 150 voxels a second (`docs/history/loop-probe.md`, section 20; `engine_probe landing|landinggear|pairspin`
/// with `SETTLING=n`). A pass costs about two and a half times what one of the extra passes above does, for it solves friction as well, and it is paid in every piece of every tick by a
/// body that is awake and touching something: so they are made in the pieces that are solved as a hit ([`HIT_DURATION`]), and between hits the world makes
/// [`SETTLING_PASSES_BETWEEN_HITS`] (`docs/history/loop-probe.md`, section 21).
const SETTLING_PASSES: usize = 16;

/// How many settling passes the solver makes in a piece that is not solved as a hit ([`BodySettings::settling_passes_between_hits`]): Rapier's own, one. A body at rest has no speed of
/// approach for the solve after each part of a step to take away: a cube of 1 to 32 voxels, a ship on four legs and a stack of five cubes, at rest on terrain, go at under 1e-13
/// voxels a second and turn at under 1e-14 radians a second with one pass, as with sixteen (`engine_probe restnoise`); a stack of ten wobbles at 2.5e-3 voxels a second with one pass
/// everywhere and 3e-4 with sixteen, and is solved as a hit all the time (its wobble is over the floor of a hit, `HIT_SPEED_FLOOR` in `first_touch.rs`), so it has sixteen.
const SETTLING_PASSES_BETWEEN_HITS: usize = 1;

/// How long, in seconds, after a touch is found, or two shapes that touch are found going against each other, the pieces of a step are solved as a hit
/// ([`BodySettings::hit_duration`]): with [`SETTLING_PASSES`], and not the one pass between hits. A touch pushes the shapes into each other and the soft contact pushes them out again, with a time constant of about 0.1 seconds between two bodies and 0.05 against terrain
/// (30 and 60 hertz, damped ten times over: *read* in Rapier's solver, and the decay that `engine_probe pairspin` measured agrees), and the solve after each part of a step that
/// takes the push out speed away leaves 0.04 of it with one pass, as a bounce and a turn that add up over the whole push out. So the passes of a hit are needed until the push out is
/// gone, which is a time and not a number of steps. Two lone cubes that meet squarely turned at 1.5e-4 of their speed afterwards when the passes were made for 0.05 seconds, 4e-5
/// for 0.2, 1e-5 for 0.4, 3.5e-6 for 0.5 and 1.5e-6 for 0.6 (the largest over speeds of 2 to 60 voxels a second: `docs/history/loop-probe.md`, section 21).
const HIT_DURATION: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodySettings {
    /// How long one call to [`BodyWorld::step`] is, in seconds: a tick of the server.
    pub time_step: f64,
    /// How many steps of the solver a call is cut into. More are steadier (a body resting on another does not jitter) and cost more.
    pub substeps: u32,
    /// The acceleration of gravity, in voxels per second per second.
    pub gravity: [f64; 3],
    /// How hard the solver works on every body at the least, in a piece that is solved as a hit (see `settling_passes`): a body that is given more with
    /// [`BodyWorld::set_solver_dials`] gets that. Nothing extra is the solver's own work.
    pub solver: SolverDials,
    /// How hard the solver works on every body at the least in a piece that is not solved as a hit (the default is nothing extra, the solver's own work: the extra passes of a hit are
    /// what an impact needs, and a body at rest has none, while they are paid for in every piece by every body that is awake and touching). A world that has a coupling in it is
    /// solved as a hit all the time, so a coupling has them always. With `solver` here as well the world is what it was before this setting (`docs/history/loop-probe.md`, section 22).
    pub solver_between_hits: SolverDials,
    /// How many passes the solver makes over all the constraints, after each part of a step, to take away the speed it gave bodies to push them out of each other (Rapier's "solve
    /// without bias" and its `num_internal_stabilization_iterations`; at least 1, which is Rapier's own), in a piece that is solved as a hit: from when a touch is found, or two
    /// shapes that touch are found going against each other (see `cut_at_first_touch`), for `hit_duration`. A body that lands meets the ground at several points at once, and one pass leaves part of what the soft contact let through as a
    /// bounce and a turn, more in a shorter piece of a step; each further pass leaves about 0.6 of what the one before left (the default is 16: the comment of `SETTLING_PASSES` in
    /// `bodies.rs` says what that does). Without the cut the world is not told when a touch is found, and every piece is solved as a hit.
    pub settling_passes: usize,
    /// The settling passes of a piece that is not solved as a hit, which is all of the time that nothing has touched or moved against what it touches for `hit_duration` (at least 1; the default is Rapier's own,
    /// one: a body at rest has no speed of approach to take away, and the passes are paid for in every piece by every body that is awake and touching, whatever it does). A world
    /// that has a coupling in it is solved as a hit all the time: the hits of a mechanism are chaotic, and a chain swung at 70 and at 140 kilometres came to swings that differ by
    /// 0.018 (promise (a) of the joint plan, which holds to 5e-10) when the passes were the passes of a hit only some of the time. With as many passes between hits as in a hit the
    /// world is what it was before the cost was cut, to the bit (`docs/history/loop-probe.md`, section 21).
    pub settling_passes_between_hits: usize,
    /// How long, in seconds, after a touch is found, or shapes that touch are found going against each other, the pieces of a step are solved as a hit, with `settling_passes`: the soft contact pushes the shapes out of each other for as long
    /// as that takes (a time constant of about 0.1 seconds between two bodies and 0.05 against terrain), and what one pass leaves of it is a turn and a bounce that add up over the
    /// push out (two cubes that meet squarely turned at 1.5e-4 of their speed after 0.05 seconds, 1e-5 after 0.4 and 3.5e-6 after 0.5, the default: the comment of `HIT_DURATION` in
    /// `bodies.rs` has them). Each touch that is found begins the time again. It has no effect without the cut.
    pub hit_duration: f64,
    /// Whether a step of the solver is cut where two bodies, or a body and the terrain, first touch, so that a hit begins at the start of a piece whatever moment of the step it
    /// falls at, and no body goes a whole step's way into another before the solver sees the touch (0.7 voxels into terrain at 60 voxels a second without the cut, 0.013 with
    /// it: `docs/history/loop-probe.md`, sections 18 to 20). It costs a question to the broad phase for each body that moves, and a step in which nothing is about to touch is
    /// the same bit for bit. The question is also what tells the world that a hit has begun: the settling passes of a hit are made from the moment a touch is found, or shapes
    /// that touch are found going against each other.
    pub cut_at_first_touch: bool,
}

impl Default for BodySettings {
    /// A tick of a twentieth of a second solved at 60 steps a second, the gravity characters fall in, the passes that make a hit come out right (15 extra and 16 settling passes, for
    /// half a second after a touch is found and all the time in a world with a coupling; none extra and one settling pass between hits), and the cut of a step where two bodies first
    /// touch.
    fn default() -> Self {
        Self {
            time_step: 1.0 / 20.0,
            substeps: 3,
            gravity: [0.0, -5.0, 0.0],
            solver: SolverDials {
                extra_substeps: 0,
                extra_passes: HIT_PASSES,
            },
            solver_between_hits: SolverDials::default(),
            settling_passes: SETTLING_PASSES,
            settling_passes_between_hits: SETTLING_PASSES_BETWEEN_HITS,
            hit_duration: HIT_DURATION,
            cut_at_first_touch: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BodyError {
    #[error("there is no body {0:?}")]
    UnknownBody(BodyId),
    #[error("there already is a body {0:?}")]
    DuplicateBody(BodyId),
    #[error("a brick of a body is more than 2^31 voxels from its origin")]
    BrickOutOfRange,
}

/// A source in which there is nothing to touch.
struct Nothing;

impl CollisionSource for Nothing {
    fn collision_at(&mut self, _: VoxelCoordinate) -> Collision {
        Collision::Empty
    }

    fn brick_hint(&mut self, _: BrickCoordinate) -> BrickHint {
        BrickHint::Empty
    }
}

/// One row of 32 voxels of a brick, as bits.
type Rows = Box<[u32; EDGE * EDGE]>;

struct Body {
    handle: RigidBodyHandle,
    kind: BodyKind,
    /// The voxels of the body that are whole cubes, as one collider; made when the first one is set.
    voxels: Option<ColliderHandle>,
    /// The bits set in `voxels`, by brick, so that a brick changes only the voxels that differ.
    filled: HashMap<BrickCoordinate, Rows>,
    /// The collider of the blocks that do not fill their cells, one for each brick that has any.
    partial: HashMap<BrickCoordinate, ColliderHandle>,
    /// The surfaces of the bricks that have a voxel with a surface of its own.
    surfaces: HashMap<BrickCoordinate, BrickSurfaces>,
    /// Whether the caller asked that it never sleep ([`BodyWorld::set_can_sleep`]).
    kept_awake: bool,
    /// Whether Rapier is let put it to sleep now (see `sleeping.rs`): it is while the body touches something and is not kept awake.
    may_sleep: bool,
    /// How hard the solver was asked to work on it ([`BodyWorld::set_solver_dials`]); the solver is told the larger of this and the world's.
    dials: SolverDials,
    /// What the body was last given as a mass, if it was given one.
    mass: Option<BodyMass>,
    /// A number that goes up each time something about the body that a copy of it must follow changes (its colliders, its mass, its kind, its dials): see `ghost_support.rs`.
    version: u64,
    /// Which side of a contact ghost the body is on, if it is in one (see `ghost.rs`).
    side: Option<u32>,
}

/// The colliders of a body, taken out of its world with [`BodyWorld::take_colliders`] to be given to the same body in another with [`BodyWorld::give_colliders`]: what a ship
/// needs when it goes from one frame of the solver to the next, so that the 32,768 voxels of each of its bricks are not looked at again. A body that is given them acts, and is edited,
/// as one whose bricks were made again from the same voxels. (The shapes are reference-counted ones that are moved, not copied.)
#[derive(Default)]
pub struct BodyColliders {
    /// The body's one voxel collider, if it has one.
    voxels: Option<SharedShape>,
    /// The bits set in `voxels`, by brick.
    filled: HashMap<BrickCoordinate, Rows>,
    /// The compound of boxes of each brick that has one, in order of brick (the order they are given back in).
    partial: BTreeMap<BrickCoordinate, SharedShape>,
    /// The surfaces of the bricks that have a voxel with a surface of its own.
    surfaces: HashMap<BrickCoordinate, BrickSurfaces>,
}

impl std::fmt::Debug for BodyColliders {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BodyColliders")
            .field("has_voxel_collider", &self.voxels.is_some())
            .field("bricks_of_voxels", &self.filled.len())
            .field("bricks_of_boxes", &self.partial.len())
            .finish()
    }
}

/// Rigid bodies made of voxels, and the terrain they hit, in one Rapier world.
///
/// Everything is in a *local frame*: a brick of the level is the origin of it, which keeps the numbers small and the positions exact to a part in 10^16 of their distance
/// from it ([`BodyWorld::recentre`] moves it). A body's voxels are in the body's own coordinates;
/// terrain is in the frame's. Everything is stepped on one thread in the order bodies were made, with Rapier's `enhanced-determinism`,
/// so the same calls give the same bits on every machine.
pub struct BodyWorld {
    settings: BodySettings,
    origin: BrickCoordinate,
    pipeline: PhysicsPipeline,
    parameters: IntegrationParameters,
    islands: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    soft_bodies: SoftBodySet,
    ccd: CCDSolver,
    /// The bodies, in order of number.
    by_id: BTreeMap<BodyId, Body>,
    /// The collider of each brick of terrain that has any.
    terrain: HashMap<BrickCoordinate, ColliderHandle>,
    /// The surfaces of the bricks of terrain that have a voxel with a surface of its own.
    terrain_surfaces: HashMap<BrickCoordinate, BrickSurfaces>,
    /// What the contacts with voxels that give way keep from piece to piece (`squish.rs`).
    squish: SquishMemory,
    /// The pairs of things between which something broke lately, and for how many ticks more they are remembered (`breaking.rs`).
    holed: BTreeMap<(Option<BodyId>, Option<BodyId>), u8>,
    /// The bricks of terrain that ask about their contacts because something moves near them (`buried_faces.rs`).
    asked_bricks: BTreeSet<BrickCoordinate>,
    /// The bodies held together at pivots, in order of number (see `couplings.rs`).
    couplings: BTreeMap<CouplingId, Coupling>,
    /// How many steps were cut where two bodies first touched (see `first_touch.rs`).
    cuts: u64,
    /// How much longer, in seconds, the pieces of a step are solved as a hit: set to `BodySettings::hit_duration` when a touch is found and run down by each piece (see `first_touch.rs`).
    hit_time_left: Real,
    /// Whether the solver is told the world's `solver` (the last piece was solved as a hit) or its `solver_between_hits` for every body.
    dials_of_a_hit: bool,
    /// How many pieces of a step were solved as a hit.
    hit_pieces: u64,
    /// How many solver steps [`BodyWorld::step`] has cut its ticks into.
    steps: u64,
    /// The pieces that the step now being made is solved in, if it is being recorded (see [`BodyWorld::step_recording`]).
    recorder: Option<Vec<Piece>>,
    /// Whether any piece of the step being recorded had a contact between bodies on different sides.
    crossed: bool,
    /// Whether the piece being solved is a hit, when a step is being replayed: what the recorded step's piece was.
    forced_hit: Option<bool>,
}

impl std::fmt::Debug for BodyWorld {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BodyWorld")
            .field("origin", &self.origin)
            .field("bodies", &self.by_id.len())
            .field("terrain_bricks", &self.terrain.len())
            .finish_non_exhaustive()
    }
}

impl BodyWorld {
    /// An empty world whose frame has the corner of `origin` as its origin.
    pub fn new(origin: BrickCoordinate, settings: BodySettings) -> Self {
        let parameters = IntegrationParameters {
            dt: settings.time_step / Real::from(settings.substeps.max(1)),
            // No speed limit (the default is 400 metres a second). Past what `MOST_STEPS` can cut a tick for, a body may go through thin ground, and the
            // result is not promised to be the same on every machine; below it, it is.
            normalized_max_linear_velocity: Real::MAX,
            num_internal_stabilization_iterations: settings.settling_passes.max(1),
            ..IntegrationParameters::default()
        };
        Self {
            settings,
            origin,
            pipeline: PhysicsPipeline::new(),
            parameters,
            islands: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            soft_bodies: SoftBodySet::new(),
            ccd: CCDSolver::new(),
            by_id: BTreeMap::new(),
            terrain: HashMap::new(),
            terrain_surfaces: HashMap::new(),
            asked_bricks: BTreeSet::new(),
            holed: BTreeMap::new(),
            squish: SquishMemory::default(),
            couplings: BTreeMap::new(),
            cuts: 0,
            hit_time_left: 0.0,
            dials_of_a_hit: false,
            hit_pieces: 0,
            steps: 0,
            recorder: None,
            crossed: false,
            forced_hit: None,
        }
    }

    pub fn origin(&self) -> BrickCoordinate {
        self.origin
    }

    pub fn body_count(&self) -> usize {
        self.by_id.len()
    }

    pub fn terrain_brick_count(&self) -> usize {
        self.terrain.len()
    }

    /// Where a position is in the frame, in voxels from its origin.
    fn local(&self, position: WorldPosition) -> Vector {
        let (brick, offset) = (position.brick(), position.offset());
        let along = |brick: i128, origin: i128, offset: f64| {
            ((brick - origin) * EDGE as i128) as Real + offset
        };
        Vector::new(
            along(brick.x(), self.origin.x(), offset[0]),
            along(brick.y(), self.origin.y(), offset[1]),
            along(brick.z(), self.origin.z(), offset[2]),
        )
    }

    /// The position in the world of a place in the frame, or `None` if it is not finite.
    fn world(&self, local: Vector) -> Option<WorldPosition> {
        world_position(self.origin, local)
    }

    fn rotation_of(orientation: Orientation) -> Rotation {
        let [x, y, z, w] = orientation.components();
        Rotation::from_xyzw(x, y, z, w).normalize()
    }

    /// Adds a body with no voxels (give it some with [`BodyWorld::set_brick`] and a mass with [`BodyWorld::set_mass`]).
    pub fn add_body(
        &mut self,
        id: BodyId,
        state: BodyState,
        kind: BodyKind,
    ) -> Result<(), BodyError> {
        if self.by_id.contains_key(&id) {
            return Err(BodyError::DuplicateBody(id));
        }
        let builder = match kind {
            BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
            BodyKind::Fixed => RigidBodyBuilder::fixed(),
            BodyKind::Kinematic => RigidBodyBuilder::kinematic_velocity_based(),
        }
        .pose(Pose::from_parts(
            self.local(state.position),
            Self::rotation_of(state.orientation),
        ))
        .linvel(vector(state.linear_velocity))
        .angvel(vector(state.angular_velocity))
        // Until it is given a mass, it weighs one and turns like a ball.
        .additional_mass_properties(MassProperties::new(Vector::ZERO, 1.0, Vector::ONE));
        let handle = self.bodies.insert(builder);
        self.by_id.insert(
            id,
            Body {
                handle,
                kind,
                voxels: None,
                filled: HashMap::new(),
                partial: HashMap::new(),
                surfaces: HashMap::new(),
                kept_awake: false,
                may_sleep: true,
                dials: SolverDials::default(),
                mass: None,
                version: 0,
                side: None,
            },
        );
        self.apply_solver_dials(id);
        Ok(())
    }

    /// Removes a body and all its colliders.
    pub fn remove_body(&mut self, id: BodyId) -> Result<(), BodyError> {
        let body = self.by_id.remove(&id).ok_or(BodyError::UnknownBody(id))?;
        // (Rapier takes the joints of the body away with it; the couplings that held them go too, and the partner is free.)
        self.couplings
            .retain(|_, coupling| coupling.first != id && coupling.second != id);
        self.bodies.remove(
            body.handle,
            &mut self.islands,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.soft_bodies,
            true,
        );
        Ok(())
    }

    /// Whether a body moves, stays or is moved by its velocity alone; a fixed body made to move again starts from rest, and a kinematic one goes on at the speed
    /// it had.
    pub fn set_kind(&mut self, id: BodyId, kind: BodyKind) -> Result<(), BodyError> {
        let body = self.by_id.get_mut(&id).ok_or(BodyError::UnknownBody(id))?;
        if body.kind == kind {
            return Ok(());
        }
        body.kind = kind;
        body.version += 1;
        let rapier = &mut self.bodies[body.handle];
        match kind {
            BodyKind::Fixed => rapier.set_body_type(RigidBodyType::Fixed, true),
            BodyKind::Dynamic => rapier.set_body_type(RigidBodyType::Dynamic, true),
            BodyKind::Kinematic => {
                rapier.set_body_type(RigidBodyType::KinematicVelocityBased, true)
            }
        }
        Ok(())
    }

    /// Puts a body somewhere, with the velocities it has there.
    pub fn set_state(&mut self, id: BodyId, state: BodyState) -> Result<(), BodyError> {
        let handle = self
            .by_id
            .get(&id)
            .ok_or(BodyError::UnknownBody(id))?
            .handle;
        let pose = Pose::from_parts(
            self.local(state.position),
            Self::rotation_of(state.orientation),
        );
        let rapier = &mut self.bodies[handle];
        rapier.set_position(pose, true);
        rapier.set_linvel(vector(state.linear_velocity), true);
        rapier.set_angvel(vector(state.angular_velocity), true);
        Ok(())
    }

    /// Gives a body its mass, centre of mass (in the body's coordinates) and tensor of inertia.
    pub fn set_mass(&mut self, id: BodyId, mass: BodyMass) -> Result<(), BodyError> {
        let handle = self
            .by_id
            .get(&id)
            .ok_or(BodyError::UnknownBody(id))?
            .handle;
        let tensor = matrix(&mass.inertia);
        if let Some(found) = self.by_id.get_mut(&id) {
            found.mass = Some(mass);
            found.version += 1;
        }
        let body = &mut self.bodies[handle];
        body.set_additional_mass_properties(
            MassProperties::with_inertia_matrix(vector(mass.centre_of_mass), mass.mass, tensor),
            true,
        );
        // Rapier works out the centre of mass in the world from this at the start of the next step (with this very call), and a force at a point is turned about the centre it
        // has until then: the one before the mass was set, which for a body just made is its origin, or the origin of the frame. A ship that was taken to another frame and pushed
        // by its engines in the tick it was made turned at 0.6 radians a second for that tick, and a body with no collider yet at hundreds. So it is worked out now.
        body.recompute_mass_properties_from_colliders(&self.colliders);
        Ok(())
    }

    /// Where a body is and how it moves, or `None` if there is no such body or the solver has made it not a number.
    pub fn state(&self, id: BodyId) -> Option<BodyState> {
        let body = self.bodies.get(self.by_id.get(&id)?.handle)?;
        Some(BodyState {
            position: self.world(body.translation())?,
            orientation: Orientation::from_components(body.rotation().normalize().to_array())?,
            linear_velocity: array(body.linvel()),
            angular_velocity: array(body.angvel()),
        })
    }

    /// How fast the body goes at a place, in voxels a second: its speed and its turn about its centre of mass (a planet's ground goes faster the farther the place is from
    /// its axis). `None` if the body is not there.
    pub fn velocity_at(&self, id: BodyId, place: WorldPosition) -> Option<[f64; 3]> {
        let body = self.bodies.get(self.by_id.get(&id)?.handle)?;
        Some(array(body.velocity_at_point(self.local(place))))
    }

    /// Whether two bodies touch, as the last step found them: a contact between a collider of the one and a collider of the other that the solver works on. `false` if either
    /// is not there.
    pub fn touches(&self, first: BodyId, second: BodyId) -> bool {
        let (Some(first), Some(second)) = (self.by_id.get(&first), self.by_id.get(&second)) else {
            return false;
        };
        let Some(body) = self.bodies.get(first.handle) else {
            return false;
        };
        body.colliders().iter().any(|&collider| {
            self.narrow_phase.contact_pairs_with(collider).any(|pair| {
                pair.has_any_active_contact()
                    && [pair.collider1, pair.collider2].into_iter().any(|other| {
                        self.colliders.get(other).and_then(Collider::parent) == Some(second.handle)
                    })
            })
        })
    }

    pub fn is_asleep(&self, id: BodyId) -> bool {
        self.by_id
            .get(&id)
            .and_then(|body| self.bodies.get(body.handle))
            .is_some_and(RigidBody::is_sleeping)
    }

    /// Makes the colliders of one brick of a body (in the body's own coordinates) from what `source` says of its voxels: whole cubes
    /// are voxels of the body's one voxel collider, and blocks that fill part of their cell are boxes. Only what differs from before is
    /// changed. `source` must answer for the body's own coordinates, with an empty voxel where the body has nothing.
    pub fn set_brick(
        &mut self,
        id: BodyId,
        brick: BrickCoordinate,
        source: &mut impl CollisionSource,
    ) -> Result<(), BodyError> {
        let first = brick.origin();
        let key = |x: usize, y: usize, z: usize| -> Result<IVector, BodyError> {
            let voxel = first
                .checked_offset(x as i128, y as i128, z as i128)
                .ok_or(BodyError::BrickOutOfRange)?;
            let component =
                |value: i128| i32::try_from(value).map_err(|_| BodyError::BrickOutOfRange);
            Ok(IVector::new(
                i64::from(component(voxel.x())?),
                i64::from(component(voxel.y())?),
                i64::from(component(voxel.z())?),
            ))
        };
        // Look first, so a brick that is out of range changes nothing (its far corner is the one that is out: bricks start on multiples of 32).
        key(EDGE - 1, EDGE - 1, EDGE - 1)?;
        let hint = source.brick_hint(brick);
        // An empty brick where the body has nothing is nothing to do, and is left alone at once: a server asks for the colliders of some thousands of bricks of air a tick
        // round a fast ship, and going over the 32,768 places of each took 19 microseconds (35 of the 50 milliseconds of a tick at 6 kilometres a second). It is left alone in
        // Rapier too: a call on an empty brick changed the bits of the next step of a body with a voxel collider (a test; the likely reason is that a mutable borrow of the collider marks it changed).
        if hint == BrickHint::Empty {
            let body = self.by_id.get(&id).ok_or(BodyError::UnknownBody(id))?;
            if !body.filled.contains_key(&brick) && !body.partial.contains_key(&brick) {
                return Ok(());
            }
        }
        let surfaces = BrickSurfaces::read(source, brick);
        // (What rubs with a body, or lies on it, is woken when what it rubs with changes: the shapes may be the same.)
        let body = self.by_id.get(&id).ok_or(BodyError::UnknownBody(id))?;
        if body.surfaces.get(&brick) != surfaces.as_ref() {
            self.wake_what_touches(id);
        }
        let mut wanted: Rows = Box::new([0; EDGE * EDGE]);
        let mut boxes: Vec<(Pose, SharedShape)> = Vec::new();
        if hint != BrickHint::Empty {
            // A source that knows which voxels of the brick may collide is asked about those, in the order the loops go in (so that the boxes are made in the same order).
            let listed = if hint == BrickHint::Unknown {
                source.voxels_that_may_collide(brick)
            } else {
                None
            };
            let mut consider = |x: usize, y: usize, z: usize| {
                let voxel = VoxelCoordinate::new(
                    first.x() + x as i128,
                    first.y() + y as i128,
                    first.z() + z as i128,
                );
                match if hint == BrickHint::Solid {
                    Collision::Full
                } else {
                    source.collision_at(voxel)
                } {
                    Collision::Empty => {}
                    Collision::Full => wanted[z * EDGE + y] |= 1 << x,
                    Collision::Partial(parts) => {
                        for part in parts.iter() {
                            let eighths = |value: u8| Real::from(value) / 8.0;
                            let min = part.min.map(eighths);
                            let max = part.max.map(eighths);
                            boxes.push((
                                Pose::from_translation(Vector::new(
                                    x as Real + (min[0] + max[0]) / 2.0,
                                    y as Real + (min[1] + max[1]) / 2.0,
                                    z as Real + (min[2] + max[2]) / 2.0,
                                )),
                                SharedShape::cuboid(
                                    (max[0] - min[0]) / 2.0,
                                    (max[1] - min[1]) / 2.0,
                                    (max[2] - min[2]) / 2.0,
                                ),
                            ));
                        }
                    }
                }
            };
            match listed {
                Some(listed) => {
                    for voxel in listed {
                        let place = |value: i128, origin: i128| {
                            usize::try_from(value - origin)
                                .ok()
                                .filter(|&offset| offset < EDGE)
                        };
                        if let (Some(x), Some(y), Some(z)) = (
                            place(voxel.x(), first.x()),
                            place(voxel.y(), first.y()),
                            place(voxel.z(), first.z()),
                        ) {
                            consider(x, y, z);
                        }
                    }
                }
                None => {
                    for z in 0..EDGE {
                        for y in 0..EDGE {
                            for x in 0..EDGE {
                                consider(x, y, z);
                            }
                        }
                    }
                }
            }
        }
        let body = self.by_id.get_mut(&id).ok_or(BodyError::UnknownBody(id))?;
        match surfaces {
            Some(surfaces) => body.surfaces.insert(brick, surfaces),
            None => body.surfaces.remove(&brick),
        };
        let before = body.filled.remove(&brick);
        // The voxel collider: edited in place if it exists, or made from the voxels of the first brick that has any.
        match body.voxels {
            Some(handle) => {
                if let Some(voxels) = self
                    .colliders
                    .get_mut(handle)
                    .and_then(|collider| collider.shape_mut().as_voxels_mut())
                {
                    set_brick_voxels(voxels, key(0, 0, 0)?, before.as_deref(), &wanted);
                }
            }
            None => {
                let mut keys = Vec::new();
                for (row, &filled) in wanted.iter().enumerate() {
                    for x in (0..EDGE).filter(|x| filled & (1 << x) != 0) {
                        keys.push(key(x, row % EDGE, row / EDGE)?);
                    }
                }
                if !keys.is_empty() {
                    let collider = ColliderBuilder::voxels(Vector::ONE, &keys)
                        .density(0.0)
                        .friction(BODY_FRICTION)
                        .user_data(surfaces::owner(id));
                    body.voxels = Some(self.colliders.insert_with_parent(
                        collider,
                        body.handle,
                        &mut self.bodies,
                    ));
                }
            }
        }
        body.version += 1;
        if wanted.iter().any(|row| *row != 0) {
            body.filled.insert(brick, wanted);
        }
        // A voxel collider with no voxel left has no bounds (its box is not a number), which Rapier takes for a fault: it puts the collider out of play for good (`quarantine`),
        // and a collider that is out of play keeps the place in the broad phase it had, so the voxels that are put in it later are not met where they are far from where
        // the old ones were (a thing thrown at the ground of a planet, thrown off it and let go of by the ground round it, came down through the ground made again: 5 of 9
        // throws in the game; `tests/emptied_ground.rs`). So the collider goes with its last voxel, and the next brick that has a voxel makes it again.
        if body.filled.is_empty()
            && let Some(handle) = body.voxels.take()
        {
            self.colliders.remove(
                handle,
                &mut self.islands,
                &mut self.bodies,
                &mut self.soft_bodies,
                true,
            );
        }
        // The boxes: the brick's one compound is made again.
        if let Some(old) = body.partial.remove(&brick) {
            self.colliders.remove(
                old,
                &mut self.islands,
                &mut self.bodies,
                &mut self.soft_bodies,
                true,
            );
        }
        if !boxes.is_empty() {
            let collider = ColliderBuilder::compound(boxes)
                .translation(Vector::new(
                    first.x() as Real,
                    first.y() as Real,
                    first.z() as Real,
                ))
                .density(0.0)
                .friction(BODY_FRICTION)
                .user_data(surfaces::owner(id))
                .active_hooks(surfaces::hooks_for(body.surfaces.contains_key(&brick)));
            body.partial.insert(
                brick,
                self.colliders
                    .insert_with_parent(collider, body.handle, &mut self.bodies),
            );
        }
        surfaces::set_hooks(&mut self.colliders, body.voxels, !body.surfaces.is_empty());
        Ok(())
    }

    /// Takes the colliders of one brick (in the body's own coordinates) from a body: it has nothing there any more.
    pub fn remove_brick(&mut self, id: BodyId, brick: BrickCoordinate) -> Result<(), BodyError> {
        self.set_brick(id, brick, &mut Nothing)
    }

    /// Takes all the colliders (the voxels and the boxes of every brick) out of a body and out of this world, and gives them back to be put on a body in another with
    /// [`BodyWorld::give_colliders`]. The body stays, with none.
    pub fn take_colliders(&mut self, id: BodyId) -> Result<BodyColliders, BodyError> {
        let body = self.by_id.get_mut(&id).ok_or(BodyError::UnknownBody(id))?;
        body.version += 1;
        let (voxels, partial) = (body.voxels.take(), std::mem::take(&mut body.partial));
        let mut taken = BodyColliders {
            filled: std::mem::take(&mut body.filled),
            surfaces: std::mem::take(&mut body.surfaces),
            ..BodyColliders::default()
        };
        taken.voxels = voxels.and_then(|handle| self.remove_collider(handle));
        // In order of brick: the order in which colliders are removed is the order in which Rapier hands their places out again, which later colliders of this world are given,
        // and a `HashMap` is in another order in each run of the program.
        let mut partial: Vec<(BrickCoordinate, ColliderHandle)> = partial.into_iter().collect();
        partial.sort_by_key(|(brick, _)| *brick);
        for (brick, handle) in partial {
            if let Some(shape) = self.remove_collider(handle) {
                taken.partial.insert(brick, shape);
            }
        }
        Ok(taken)
    }

    /// Puts colliders taken from a body with [`BodyWorld::take_colliders`] on a body of this world, whatever it had before being gone. The body then acts, and is edited with
    /// [`BodyWorld::set_brick`], as one whose bricks had been made from the same voxels, and its colliders are put in the world in the order in which that would have made them
    /// (by brick, the voxel collider at the first brick that has a voxel), so the order inside the solver does not depend on how the body came to be here.
    pub fn give_colliders(
        &mut self,
        id: BodyId,
        colliders: BodyColliders,
    ) -> Result<(), BodyError> {
        self.take_colliders(id)?;
        let BodyColliders {
            voxels,
            filled,
            partial,
            surfaces,
        } = colliders;
        let body = self.by_id.get_mut(&id).ok_or(BodyError::UnknownBody(id))?;
        let mut bricks: Vec<BrickCoordinate> =
            filled.keys().chain(partial.keys()).copied().collect();
        bricks.sort();
        bricks.dedup();
        let mut voxels = voxels;
        let mut partial = partial;
        for brick in bricks {
            if filled.contains_key(&brick)
                && let Some(shape) = voxels.take()
            {
                let collider = ColliderBuilder::new(shape)
                    .density(0.0)
                    .friction(BODY_FRICTION)
                    .user_data(surfaces::owner(id))
                    .active_hooks(surfaces::hooks_for(!surfaces.is_empty()));
                body.voxels = Some(self.colliders.insert_with_parent(
                    collider,
                    body.handle,
                    &mut self.bodies,
                ));
            }
            if let Some(shape) = partial.remove(&brick) {
                let first = brick.origin();
                let collider = ColliderBuilder::new(shape)
                    .translation(Vector::new(
                        first.x() as Real,
                        first.y() as Real,
                        first.z() as Real,
                    ))
                    .density(0.0)
                    .friction(BODY_FRICTION)
                    .user_data(surfaces::owner(id))
                    .active_hooks(surfaces::hooks_for(surfaces.contains_key(&brick)));
                body.partial.insert(
                    brick,
                    self.colliders
                        .insert_with_parent(collider, body.handle, &mut self.bodies),
                );
            }
        }
        body.filled = filled;
        body.surfaces = surfaces;
        Ok(())
    }

    /// Takes a collider out of the world, and its shape.
    fn remove_collider(&mut self, handle: ColliderHandle) -> Option<SharedShape> {
        self.colliders
            .remove(
                handle,
                &mut self.islands,
                &mut self.bodies,
                &mut self.soft_bodies,
                true,
            )
            .map(|collider| collider.shared_shape().clone())
    }

    /// Makes the collider of one brick of the terrain (in the frame's coordinates) from what `source` says of it, replacing the one it had.
    pub fn set_terrain_brick(&mut self, brick: BrickCoordinate, source: &mut impl CollisionSource) {
        self.remove_terrain_brick(brick);
        if let Some(mut collider) = build_brick(source, brick, self.origin).terrain {
            if let Some(surfaces) = BrickSurfaces::read(source, brick) {
                collider.set_active_hooks(surfaces::hooks_for(true));
                self.terrain_surfaces.insert(brick, surfaces);
            }
            let handle = self.colliders.insert(collider);
            self.terrain.insert(brick, handle);
        }
    }

    /// The bricks of the level, in the world, that a body's colliders come within `margin` voxels of, as they stand now (the box around the
    /// turned body, so a little more than it fills if it is turned), or `None` for a body with no blocks yet or one that is not there. It
    /// is what terrain a body needs colliders of, as far ahead as it can get in the time that is wanted.
    pub fn bricks_near(&self, id: BodyId, margin: f64) -> Option<voxel_space::BrickBox> {
        let (low, high) = self.bounds_of(id)?;
        Self::bricks_between(low, high, margin, self.origin)
    }

    /// The same bricks, but of another body's own coordinates (the bricks of a planet that a ship is near, however the planet is placed and turned), or
    /// `None` if either body is not there or `id` has no blocks yet. The box is the one around the turned bounds of `id`, seen from `frame`, so it
    /// takes in a little more than it needs if the two are turned against each other.
    pub fn bricks_near_in(
        &self,
        id: BodyId,
        margin: f64,
        frame: BodyId,
    ) -> Option<voxel_space::BrickBox> {
        let (low, high, _) = self.bounds_seen_from(id, frame)?;
        Self::bricks_between(low, high, margin, BrickCoordinate::ORIGIN)
    }

    /// The bricks that a body will reach, in the world: those within `margin` voxels of it, as [`BodyWorld::bricks_near`] has them, while the margin is no more than `cap`, and past
    /// it the cube of `cap` carried along `direction` (a way, in the frame's axes, of any length) as far as the margin is past the cap. See [`SweptBricks`]. `None` for a body with no
    /// blocks yet or one that is not there.
    pub fn bricks_ahead(
        &self,
        id: BodyId,
        margin: f64,
        cap: f64,
        direction: [f64; 3],
    ) -> Option<SweptBricks> {
        let (low, high) = self.bounds_of(id)?;
        swept_bricks(low, high, margin, cap, vector(direction), self.origin)
    }

    /// The same bricks, but of another body's own coordinates, as [`BodyWorld::bricks_near_in`] has them. `direction` is in the frame's axes, as for [`BodyWorld::bricks_ahead`], and is
    /// turned into the other body's.
    pub fn bricks_ahead_in(
        &self,
        id: BodyId,
        margin: f64,
        cap: f64,
        direction: [f64; 3],
        frame: BodyId,
    ) -> Option<SweptBricks> {
        let (low, high, turn) = self.bounds_seen_from(id, frame)?;
        swept_bricks(
            low,
            high,
            margin,
            cap,
            turn * vector(direction),
            BrickCoordinate::ORIGIN,
        )
    }

    /// The bricks that a body will reach for each of some `margins` (in order, the least first), as [`BodyWorld::bricks_ahead`] has them, without making the bricks of all but the last: calls `visit` with
    /// each brick of the last, and the position in `margins` of the first whose bricks have it (a brick that is in more than one box of the tube more than once: the least position it is given is its
    /// first). See `visit_bricks_by_first_margin` in the sweep module for why, and for `skip`, which says of a cube that nothing in it need be visited. `None` for a body with no blocks yet or one that is not there.
    pub fn visit_bricks_ahead(
        &self,
        id: BodyId,
        reach: Reach<'_>,
        skip: impl FnMut(BrickCube) -> bool,
        visit: impl FnMut(BrickCoordinate, usize),
    ) -> Option<()> {
        let (low, high) = self.bounds_of(id)?;
        let sweep = Sweep {
            low,
            high,
            cap: reach.cap,
            direction: vector(reach.direction),
            origin: self.origin,
        };
        visit_bricks_by_first_margin(sweep, reach.margins, skip, visit);
        Some(())
    }

    /// The same bricks, but of another body's own coordinates, as [`BodyWorld::bricks_ahead_in`] has them for each margin.
    pub fn visit_bricks_ahead_in(
        &self,
        id: BodyId,
        reach: Reach<'_>,
        frame: BodyId,
        skip: impl FnMut(BrickCube) -> bool,
        visit: impl FnMut(BrickCoordinate, usize),
    ) -> Option<()> {
        let (low, high, turn) = self.bounds_seen_from(id, frame)?;
        let sweep = Sweep {
            low,
            high,
            cap: reach.cap,
            direction: turn * vector(reach.direction),
            origin: BrickCoordinate::ORIGIN,
        };
        visit_bricks_by_first_margin(sweep, reach.margins, skip, visit);
        Some(())
    }

    /// The box around the turned bounds of a body, seen from the coordinates of another, in voxels, and the turn that takes a way in the frame to a way in those coordinates; `None` if
    /// either body is not there or `id` has no blocks yet. It takes in a little more than the body needs if the two are turned against each other.
    fn bounds_seen_from(&self, id: BodyId, frame: BodyId) -> Option<(Vector, Vector, Rotation)> {
        let (low, high) = self.bounds_of(id)?;
        let frame = self.bodies.get(self.by_id.get(&frame)?.handle)?;
        let (translation, turn) = (frame.translation(), frame.rotation().inverse());
        let mut seen_low = Vector::splat(Real::INFINITY);
        let mut seen_high = Vector::splat(Real::NEG_INFINITY);
        for corner in 0..8u8 {
            let point = Vector::new(
                if corner & 1 == 0 { low.x } else { high.x },
                if corner & 2 == 0 { low.y } else { high.y },
                if corner & 4 == 0 { low.z } else { high.z },
            );
            let seen = turn * (point - translation);
            seen_low = seen_low.min(seen);
            seen_high = seen_high.max(seen);
        }
        Some((seen_low, seen_high, turn))
    }

    /// The box around the bounds of all the colliders of a body, in the frame, or `None` for a body that is not there or has none.
    fn bounds_of(&self, id: BodyId) -> Option<(Vector, Vector)> {
        let body = self.by_id.get(&id)?;
        let mut low = Vector::splat(Real::INFINITY);
        let mut high = Vector::splat(Real::NEG_INFINITY);
        for &handle in self.bodies[body.handle].colliders() {
            let bounds = self.colliders[handle].compute_aabb();
            low = low.min(bounds.mins);
            high = high.max(bounds.maxs);
        }
        (low.x <= high.x && low.y <= high.y && low.z <= high.z).then_some((low, high))
    }

    /// The bricks that a box, widened by `margin`, reaches, in coordinates whose origin is the corner of `origin`.
    fn bricks_between(
        low: Vector,
        high: Vector,
        margin: f64,
        origin: BrickCoordinate,
    ) -> Option<voxel_space::BrickBox> {
        let brick = |value: Real, origin: i128| {
            origin.saturating_add((value / EDGE as Real).floor() as i128)
        };
        let margin = Vector::splat(margin);
        let (low, high) = (low - margin, high + margin);
        voxel_space::BrickBox::new(
            BrickCoordinate::new(
                brick(low.x, origin.x()),
                brick(low.y, origin.y()),
                brick(low.z, origin.z()),
            ),
            BrickCoordinate::new(
                brick(high.x, origin.x()),
                brick(high.y, origin.y()),
                brick(high.z, origin.z()),
            ),
        )
    }

    pub fn remove_terrain_brick(&mut self, brick: BrickCoordinate) {
        self.terrain_surfaces.remove(&brick);
        self.asked_bricks.remove(&brick);
        if let Some(handle) = self.terrain.remove(&brick) {
            self.colliders.remove(
                handle,
                &mut self.islands,
                &mut self.bodies,
                &mut self.soft_bodies,
                true,
            );
        }
    }

    /// Pushes a body with a force (voxel masses times voxels per second per second) for the next [`BodyWorld::step`] only, as if applied at
    /// a place on the body in the body's own coordinates, or at its centre of mass if none is given. A force off the centre also turns it.
    pub fn apply_force(
        &mut self,
        id: BodyId,
        force: [f64; 3],
        at: Option<[f64; 3]>,
    ) -> Result<(), BodyError> {
        let handle = self
            .by_id
            .get(&id)
            .ok_or(BodyError::UnknownBody(id))?
            .handle;
        let body = &mut self.bodies[handle];
        let force = vector(force);
        match at {
            None => body.add_force(force, true),
            Some(place) => {
                let point = body.position() * vector(place);
                body.add_force_at_point(force, point, true);
            }
        }
        Ok(())
    }

    /// Turns a body with a torque (an axis scaled by voxel masses times voxels squared per second per second, in the world's axes) about its
    /// centre of mass, for the next [`BodyWorld::step`] only.
    pub fn apply_torque(&mut self, id: BodyId, torque: [f64; 3]) -> Result<(), BodyError> {
        let handle = self
            .by_id
            .get(&id)
            .ok_or(BodyError::UnknownBody(id))?
            .handle;
        self.bodies[handle].add_torque(vector(torque), true);
        Ok(())
    }

    /// Pushes a body with a force for the next [`BodyWorld::step`] only, like [`BodyWorld::apply_force`] at its centre of mass, except that it
    /// does not wake a body that is asleep. It is for forces that are always there, such as gravity, which a body at rest has no need to be
    /// woken by: if something else wakes it, the force is on it again.
    pub fn apply_steady_force(&mut self, id: BodyId, force: [f64; 3]) -> Result<(), BodyError> {
        let handle = self
            .by_id
            .get(&id)
            .ok_or(BodyError::UnknownBody(id))?
            .handle;
        self.bodies[handle].add_force(vector(force), false);
        Ok(())
    }

    /// Moves everything one tick: gravity and the forces applied since the last call, then collisions, in
    /// [`BodySettings::substeps`] steps. The forces are then forgotten.
    pub fn step(&mut self) {
        self.step_with(&mut None);
    }

    /// Moves everything one tick like [`BodyWorld::step`], and breaks the voxels that carry more than `breaker` says they take, as the tick goes (`bodies/breaking.rs`).
    pub fn step_breaking(&mut self, breaker: &mut dyn Breaker) {
        self.step_with(&mut Some(Breaking::new(breaker)));
    }

    fn step_with(&mut self, breaking: &mut Option<Breaking<'_>>) {
        self.apply_sleep_rule();
        self.forget_old_holes();
        let steps = self.steps_for_this_tick();
        self.steps += u64::from(steps);
        let length = self.settings.time_step / Real::from(steps);
        for _ in 0..steps {
            // (A step is cut in pieces where two bodies first touch: `first_touch.rs`.)
            self.solve_in_pieces(length, breaking);
        }
        self.forget_forces();
    }

    /// How many solver steps the ticks of [`BodyWorld::step`] have been cut into, since this world was made (a world that was stepped by a recording or a replay of another's
    /// is not counted: they are steps of a ghost). It counts what a tick costs and not the time it took, so that what is simulated, and what is asked of it, does not depend on how
    /// fast a machine is.
    pub fn steps_taken(&self) -> u64 {
        self.steps
    }

    /// One step of the solver, `time` seconds long.
    fn solve(&mut self, time: Real, breaking: &mut Option<Breaking<'_>>) {
        self.parameters.dt = time;
        // Without the cut the world is not told when a touch is met, so any piece may be a hit; and a mechanism, whose hits are chaotic, is solved as a hit all the time (the
        // comment of `BodySettings::settling_passes_between_hits` says why).
        let as_a_hit = self.forced_hit.unwrap_or(
            self.hit_time_left > 0.0
                || !self.settings.cut_at_first_touch
                || !self.couplings.is_empty(),
        );
        if as_a_hit != self.dials_of_a_hit {
            self.dials_of_a_hit = as_a_hit;
            self.apply_all_solver_dials();
        }
        let passes = if as_a_hit {
            self.hit_pieces += 1;
            self.settings.settling_passes
        } else {
            self.settings.settling_passes_between_hits
        };
        self.parameters.num_internal_stabilization_iterations = passes.max(1);
        if let Some(recorder) = self.recorder.as_mut() {
            recorder.push(Piece {
                length: time,
                without_margin: self.parameters.normalized_prediction_distance == 0.0,
                as_a_hit,
            });
        }
        self.ask_about_terrain_near_what_moves(time);
        let springs = self.push_with_springs(time, breaking.is_some());
        // (Found now, while the bodies are where the springs found them.)
        let pressed_by_springs = self.spring_presses(&springs.loads);
        // (Asked only of the pairs with a brick of terrain that something moves near, and those in which a collider has a voxel with a surface of its own.)
        let level = LevelTerrain {
            bricks: &self.terrain,
            origin: self.origin,
        };
        let hooks = ContactHooks::new(&self.by_id, &self.terrain_surfaces, level);
        // (Only a world that has a voxel that bounces, or may break, keeps the speeds from before the piece.)
        let before =
            (self.has_bouncy_voxels() || breaking.is_some()).then(|| self.speeds_before_a_piece());
        self.pipeline.step(
            vector(self.settings.gravity),
            &self.parameters,
            &mut self.islands,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.soft_bodies,
            &mut self.ccd,
            &hooks,
            &(),
        );
        self.take_springs_back(&springs);
        // (What breaks does not bounce as well: it is taken out of what it touched.)
        let broke = match (breaking, &before) {
            (Some(breaking), Some(before)) => {
                self.carry_and_break(breaking, time, before, pressed_by_springs)
            }
            _ => HashSet::new(),
        };
        if let Some(before) = before {
            self.bounce(&before, &broke);
        }
        self.hit_time_left = (self.hit_time_left - time).max(0.0);
        if self.recorder.is_some() && self.contact_across_sides() {
            self.crossed = true;
        }
    }

    /// How many contact manifolds the pairs of colliders hold now, with a point in them or none: what the narrow phase goes over in each step, which is what a large body that is deep
    /// in a ground of many boxes costs (a manifold for each pair of one of its voxels and one box that they could touch), and not the points that touch. The solver takes none of the
    /// manifolds that have no point.
    pub fn contact_manifold_count(&self) -> usize {
        self.narrow_phase
            .contact_pairs()
            .map(|pair| pair.manifolds().len())
            .sum()
    }

    /// How many times a step has been cut where two bodies first touched, since this world was made.
    pub fn cuts_made(&self) -> u64 {
        self.cuts
    }

    /// How many pieces of a step have been solved as a hit, with [`BodySettings::settling_passes`] and not [`BodySettings::settling_passes_between_hits`], since this world was
    /// made. A touch is found by the question that the cut asks, so a world in which nothing touches, and that has no coupling in it, has made none.
    pub fn hit_pieces_made(&self) -> u64 {
        self.hit_pieces
    }

    /// How many solver steps this tick is cut into: the settings' number, or more when a body is fast enough to cross [`MOST_A_STEP_MOVES`] voxels in
    /// one of them, since a body that moves farther than the ground is thick goes through it. (Rapier's own continuous detection leaves out the voxel
    /// colliders that ships are made of.) At most [`MOST_STEPS`]. A tick in which nothing is fast is cut as the settings say, bit for bit.
    ///
    /// **A body that moves counts at the speed it closes on another, not only at its own:** a kinematic body that has ground made (a planet in the frame of a group that
    /// is in free fall, whose ground comes at the group at the speed it closes on it, step 4c-5-3) is as fast as the dynamic bodies it comes at are against it. (Ran, before:
    /// a slab of stone that came at a cube at rest from 300 voxels a second on went through it.) A kinematic body with no ground made can touch nothing and counts for nothing.
    fn steps_for_this_tick(&self) -> u32 {
        let base = self.settings.substeps.max(1);
        let mut fastest: Real = 0.0;
        for (_, body) in self.bodies.iter() {
            if !body.is_dynamic() {
                continue;
            }
            let mut speed = body.linvel().length();
            let turn = body.angvel().length();
            if turn > 0.0 {
                speed += turn * self.reach_of(body);
            }
            fastest = fastest.max(speed);
        }
        fastest = fastest.max(self.fastest_ground_closing_on_a_body());
        let needed = (fastest * self.settings.time_step / MOST_A_STEP_MOVES).ceil();
        (needed as u32).clamp(base, MOST_STEPS.max(base))
    }

    /// The fastest that a kinematic body that has colliders goes against a dynamic body: its speed at the place of the body less the body's own, and the body's turn times its
    /// reach. Nothing if there is no such pair.
    fn fastest_ground_closing_on_a_body(&self) -> Real {
        let mut fastest: Real = 0.0;
        for (_, ground) in self.bodies.iter() {
            if !ground.is_kinematic() || ground.colliders().is_empty() {
                continue;
            }
            for (_, body) in self.bodies.iter() {
                if !body.is_dynamic() {
                    continue;
                }
                let mut speed =
                    (ground.velocity_at_point(body.translation()) - body.linvel()).length();
                let turn = body.angvel().length();
                if turn > 0.0 {
                    speed += turn * self.reach_of(body);
                }
                fastest = fastest.max(speed);
            }
        }
        fastest
    }

    /// Moves the frame's origin to the corner of another brick, keeping everything where it is in the world. Positions near the new origin
    /// are more exact than they were.
    pub fn recentre(&mut self, origin: BrickCoordinate) {
        let shift = Vector::new(
            ((origin.x() - self.origin.x()) * EDGE as i128) as Real,
            ((origin.y() - self.origin.y()) * EDGE as i128) as Real,
            ((origin.z() - self.origin.z()) * EDGE as i128) as Real,
        );
        for (_, body) in self.bodies.iter_mut() {
            let pose = *body.position();
            body.set_position(
                Pose::from_parts(pose.translation - shift, pose.rotation),
                false,
            );
        }
        for (_, collider) in self.colliders.iter_mut() {
            // Only the colliders that have no body (the terrain's) are placed in the frame.
            if collider.parent().is_none() {
                let pose = *collider.position();
                collider.set_position(Pose::from_parts(pose.translation - shift, pose.rotation));
            }
        }
        self.origin = origin;
    }

    /// Moves every body that moves (a dynamic one) by `by` voxels and changes its velocity by `faster`, the same for all, and leaves what turns them, what holds them together
    /// (joints go with the bodies), and everything that does not move, as they are. It is what a frame does that is held with its point on the centre of mass of what is in it:
    /// the bodies are put back, together, when the sum of their motion has drifted from it by the rounding of the steps, or by an edit that moved the centre of mass (the group of
    /// ships on a rail in `docs/decisions/joints-and-cars.md`, 4c-3). A sleeping body stays asleep.
    pub fn shift_bodies(&mut self, by: [f64; 3], faster: [f64; 3]) {
        let (by, faster) = (vector(by), vector(faster));
        for (_, body) in self.bodies.iter_mut() {
            if !body.is_dynamic() {
                continue;
            }
            let pose = *body.position();
            body.set_position(
                Pose::from_parts(pose.translation + by, pose.rotation),
                false,
            );
            let velocity = body.linvel();
            body.set_linvel(velocity + faster, false);
        }
    }

    /// A hash of every body's place and motion, bit for bit, in order of number: two runs of the same calls on any machines must agree.
    pub fn state_hash(&self) -> u64 {
        let mut state: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |value: u64| {
            for byte in value.to_le_bytes() {
                state ^= u64::from(byte);
                state = state.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        feed(self.origin.x() as u64);
        feed(self.origin.y() as u64);
        feed(self.origin.z() as u64);
        for (id, body) in &self.by_id {
            feed(id.0);
            let rapier = &self.bodies[body.handle];
            for value in rapier
                .translation()
                .to_array()
                .into_iter()
                .chain(rapier.rotation().to_array())
                .chain(rapier.linvel().to_array())
                .chain(rapier.angvel().to_array())
            {
                feed(value.to_bits());
            }
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use block_models::ShapeBox;

    use super::*;
    use crate::mass::MassMoments;

    /// Ground: every voxel below `top` is a whole cube.
    struct Ground {
        top: i128,
    }

    impl CollisionSource for Ground {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            if voxel.y() < self.top {
                Collision::Full
            } else {
                Collision::Empty
            }
        }

        fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
            let low = brick.y() * EDGE as i128;
            if low + EDGE as i128 <= self.top {
                BrickHint::Solid
            } else if low >= self.top {
                BrickHint::Empty
            } else {
                BrickHint::Unknown
            }
        }
    }

    /// The voxels of a ship, by coordinates; nothing where it has none.
    #[derive(Clone, Default)]
    struct Hull(HashMap<VoxelCoordinate, Collision>);

    impl Hull {
        fn cube(size: i128) -> Self {
            let mut hull = Self::default();
            for x in 0..size {
                for y in 0..size {
                    for z in 0..size {
                        hull.0
                            .insert(VoxelCoordinate::new(x, y, z), Collision::Full);
                    }
                }
            }
            hull
        }

        fn mass(&self, density: f64) -> BodyMass {
            let mut voxels: Vec<&VoxelCoordinate> = self.0.keys().collect();
            voxels.sort();
            MassMoments::sum(
                voxels
                    .into_iter()
                    .map(|v| MassMoments::of_voxel([v.x(), v.y(), v.z()], density)),
            )
            .properties()
            .expect("the hull has mass")
        }
    }

    impl CollisionSource for &Hull {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            self.0.get(&voxel).cloned().unwrap_or(Collision::Empty)
        }
    }

    fn at(x: f64, y: f64, z: f64) -> WorldPosition {
        WorldPosition::new(BrickCoordinate::ORIGIN, [x, y, z])
    }

    fn resting_at(position: WorldPosition) -> BodyState {
        BodyState {
            position,
            orientation: Orientation::IDENTITY,
            linear_velocity: [0.0; 3],
            angular_velocity: [0.0; 3],
        }
    }

    /// Flat ground with its top at 0, as colliders of the bricks around the origin.
    /// A planet that pulls at 32 metres a second a second, six times as hard as the default (5): most of these tests were written for falls that
    /// are fast, to see that bodies are stopped by thin ground and rest on what they land on, and they are about bodies and not about the planet.
    fn heavy_planet() -> BodySettings {
        BodySettings {
            gravity: [0.0, -32.0, 0.0],
            ..BodySettings::default()
        }
    }

    fn world_with_ground() -> BodyWorld {
        world_with_ground_and(heavy_planet())
    }

    fn world_with_ground_and(settings: BodySettings) -> BodyWorld {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings);
        for x in -1..=1 {
            for z in -1..=1 {
                world.set_terrain_brick(BrickCoordinate::new(x, -1, z), &mut Ground { top: 0 });
            }
        }
        world
    }

    /// A floor `thickness` voxels thick with its top at 0, as the colliders of the bricks around the origin.
    struct Floor {
        thickness: i128,
    }

    impl CollisionSource for Floor {
        fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
            if voxel.y() < 0 && voxel.y() >= -self.thickness {
                Collision::Full
            } else {
                Collision::Empty
            }
        }
    }

    #[test]
    fn a_body_that_falls_faster_than_the_floor_is_thick_still_stops_on_it() {
        for thickness in [1, 3] {
            for size in [1, 4] {
                for speed in [100.0f64, 250.0, 400.0] {
                    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, heavy_planet());
                    for x in -1..=1 {
                        for z in -1..=1 {
                            world.set_terrain_brick(
                                BrickCoordinate::new(x, -1, z),
                                &mut Floor { thickness },
                            );
                        }
                    }
                    let hull = Hull::cube(size);
                    let mut state = resting_at(at(2.0, 20.0, 2.0));
                    state.linear_velocity = [0.0, -speed, 0.0];
                    ship_of(&mut world, 1, &hull, state, BodyKind::Dynamic);
                    run(&mut world, 40);
                    let height = world.state(BodyId(1)).unwrap().position.offset()[1]
                        + world.state(BodyId(1)).unwrap().position.brick().y() as f64 * 32.0;
                    // On top of the floor: its corner is on the floor or, if it came to rest on another face, a cube's width above (not below the top).
                    assert!(
                        (-0.2..=size as f64 + 0.2).contains(&height),
                        "a cube of {size} at {speed} on a floor of {thickness} ended at {height}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_tick_in_which_nothing_is_fast_is_cut_as_the_settings_say() {
        let mut world = world_with_ground();
        let hull = Hull::cube(2);
        let mut state = resting_at(at(2.0, 20.0, 2.0));
        state.linear_velocity = [0.0, -40.0, 0.0];
        ship_of(&mut world, 1, &hull, state, BodyKind::Dynamic);
        assert_eq!(world.steps_for_this_tick(), 3);
        let mut faster = state;
        faster.linear_velocity = [0.0, -100.0, 0.0];
        world.set_state(BodyId(1), faster).unwrap();
        assert_eq!(world.steps_for_this_tick(), 7);
        faster.linear_velocity = [0.0, -4000.0, 0.0];
        world.set_state(BodyId(1), faster).unwrap();
        assert_eq!(world.steps_for_this_tick(), 24);
    }

    #[test]
    fn no_speed_is_clamped() {
        // Rapier clamps a body at 400 metres a second by default; a ship in free fall, with the ground far below, keeps any speed it is given.
        for speed in [399.0f64, 401.0, 2_000.0, 20_000.0] {
            let mut world = BodyWorld::new(
                BrickCoordinate::ORIGIN,
                BodySettings {
                    gravity: [0.0; 3],
                    ..BodySettings::default()
                },
            );
            let mut state = resting_at(at(2.0, 20.0, 2.0));
            state.linear_velocity = [speed, 0.0, 0.0];
            ship_of(&mut world, 1, &Hull::cube(2), state, BodyKind::Dynamic);
            world.step();
            assert_eq!(
                world.state(BodyId(1)).unwrap().linear_velocity[0],
                speed,
                "a ship given {speed} metres a second"
            );
        }
    }

    fn ship_of(world: &mut BodyWorld, id: u64, hull: &Hull, state: BodyState, kind: BodyKind) {
        world.add_body(BodyId(id), state, kind).unwrap();
        world
            .set_brick(BodyId(id), BrickCoordinate::ORIGIN, &mut &*hull)
            .unwrap();
        world.set_mass(BodyId(id), hull.mass(1.0)).unwrap();
    }

    fn run(world: &mut BodyWorld, ticks: usize) {
        for _ in 0..ticks {
            world.step();
        }
    }

    fn height_of(world: &BodyWorld, id: u64) -> f64 {
        let state = world.state(BodyId(id)).unwrap();
        let (brick, offset) = (state.position.brick(), state.position.offset());
        brick.y() as f64 * 32.0 + offset[1]
    }

    fn speed_of(world: &BodyWorld, id: u64) -> f64 {
        let [x, y, z] = world.state(BodyId(id)).unwrap().linear_velocity;
        (x * x + y * y + z * z).sqrt()
    }

    #[test]
    fn the_bricks_near_a_body_are_those_its_colliders_come_within_a_margin_of() {
        use voxel_space::BrickBox;
        let bricks = |low: [i128; 3], high: [i128; 3]| {
            Some(
                BrickBox::new(
                    BrickCoordinate::new(low[0], low[1], low[2]),
                    BrickCoordinate::new(high[0], high[1], high[2]),
                )
                .unwrap(),
            )
        };
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        // A body with no blocks yet has no bounds.
        world
            .add_body(
                BodyId(1),
                resting_at(at(10.0, 10.0, 10.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        assert_eq!(world.bricks_near(BodyId(1), 5.0), None);
        // A cube of 4 with its corner at (10, 10, 10) is inside the brick (0, 0, 0), and the margin takes in the bricks beside it only when it
        // reaches them: the cube is from 10 to 14, the brick from 0 to 32. (Within the voxels of a collider a little: its bounds are of
        // the cells of its grid.)
        let hull = Hull::cube(4);
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &hull)
            .unwrap();
        assert_eq!(world.bricks_near(BodyId(1), 0.0), bricks([0; 3], [0; 3]));
        assert_eq!(world.bricks_near(BodyId(1), 4.0), bricks([0; 3], [0; 3]));
        // 10 away from 10 is the corner of the brick, 11 is past it; 14 and 18 away is 25, not yet the next brick, and 19 away is 33.
        assert_eq!(world.bricks_near(BodyId(1), 10.0), bricks([0; 3], [0; 3]));
        assert_eq!(world.bricks_near(BodyId(1), 11.0), bricks([-1; 3], [0; 3]));
        assert_eq!(world.bricks_near(BodyId(1), 19.0), bricks([-1; 3], [1; 3]));
        // 33 below the corner of the cube's 10 is -33: two bricks down.
        assert_eq!(world.bricks_near(BodyId(1), 43.0), bricks([-2; 3], [1; 3]));
        // No body of that number.
        assert_eq!(world.bricks_near(BodyId(7), 5.0), None);
    }

    #[test]
    fn the_bricks_near_a_body_are_in_the_world_whatever_the_frame_and_follow_its_turn() {
        use voxel_space::BrickBox;
        // The frame's origin is the brick (2, 0, 0); the body is in the brick (3, 0, 1).
        let mut world = BodyWorld::new(BrickCoordinate::new(2, 0, 0), BodySettings::default());
        let hull = Hull::cube(4);
        world
            .add_body(
                BodyId(1),
                resting_at(WorldPosition::new(
                    BrickCoordinate::new(3, 0, 1),
                    [10.0, 10.0, 10.0],
                )),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &hull)
            .unwrap();
        let only = BrickBox::new(BrickCoordinate::new(3, 0, 1), BrickCoordinate::new(3, 0, 1));
        assert_eq!(world.bricks_near(BodyId(1), 2.0), only);
        // A long body turned a quarter about the vertical axis lies where it is turned to, not where it was: a bar of 10 along x from (40, 5, 36)
        // goes along -z, to z from 26 to 36, and is in the bricks z = 0 and 1 and not only 1.
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        let mut bar = Hull::default();
        for x in 0..10 {
            bar.0.insert(VoxelCoordinate::new(x, 0, 0), Collision::Full);
        }
        world
            .add_body(
                BodyId(1),
                BodyState {
                    position: at(40.0, 5.0, 36.0),
                    orientation: Orientation::from_yaw_pitch(std::f64::consts::FRAC_PI_2, 0.0),
                    linear_velocity: [0.0; 3],
                    angular_velocity: [0.0; 3],
                },
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &bar)
            .unwrap();
        let turned = world.bricks_near(BodyId(1), 0.0).unwrap();
        assert_eq!(
            (
                turned.min().x(),
                turned.max().x(),
                turned.min().z(),
                turned.max().z()
            ),
            (1, 1, 0, 1)
        );
    }

    #[test]
    fn the_bricks_near_a_body_in_the_coordinates_of_another_follow_the_place_and_the_turn_of_both()
    {
        use voxel_space::BrickBox;
        let bricks = |low: [i128; 3], high: [i128; 3]| {
            Some(
                BrickBox::new(
                    BrickCoordinate::new(low[0], low[1], low[2]),
                    BrickCoordinate::new(high[0], high[1], high[2]),
                )
                .unwrap(),
            )
        };
        // The frame's origin is the brick (2, 0, 0). A cube of 4 with its corner at (110, 10, 10) in the world is, for a body at (100, 0, 0) that is not
        // turned, at (10, 10, 10) in that body's own coordinates: in its brick (0, 0, 0), though the world brick of the cube is (3, 0, 0).
        let mut world = BodyWorld::new(BrickCoordinate::new(2, 0, 0), BodySettings::default());
        let hull = Hull::cube(4);
        world
            .add_body(
                BodyId(1),
                resting_at(at(110.0, 10.0, 10.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &hull)
            .unwrap();
        world
            .add_body(BodyId(2), resting_at(at(100.0, 0.0, 0.0)), BodyKind::Fixed)
            .unwrap();
        assert_eq!(
            world.bricks_near_in(BodyId(1), 0.0, BodyId(2)),
            bricks([0; 3], [0; 3])
        );
        assert_eq!(
            world.bricks_near(BodyId(1), 0.0),
            bricks([3, 0, 0], [3, 0, 0])
        );
        // A margin takes in the bricks of that body beside it: 10 from the corner of the cube to the brick's, so 11 reaches the one below, and 19 the one above.
        assert_eq!(
            world.bricks_near_in(BodyId(1), 11.0, BodyId(2)),
            bricks([-1; 3], [0; 3])
        );
        assert_eq!(
            world.bricks_near_in(BodyId(1), 19.0, BodyId(2)),
            bricks([-1; 3], [1; 3])
        );
        // A body that is not there, either way, and a body with no blocks yet.
        assert_eq!(world.bricks_near_in(BodyId(1), 0.0, BodyId(7)), None);
        assert_eq!(world.bricks_near_in(BodyId(7), 0.0, BodyId(2)), None);
        assert_eq!(world.bricks_near_in(BodyId(2), 0.0, BodyId(1)), None);

        // A body at the origin turned a quarter about the vertical axis takes its +x to the world's -z and its +z to the world's +x, so that a place at
        // (10, 10, -50) in the world is at (50, 10, 10) in its coordinates: the brick (1, 0, 0), and not the (0, 0, -2) of the world.
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        world
            .add_body(
                BodyId(1),
                resting_at(at(10.0, 10.0, -50.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &Hull::cube(1))
            .unwrap();
        world
            .add_body(
                BodyId(2),
                BodyState {
                    orientation: Orientation::from_yaw_pitch(std::f64::consts::FRAC_PI_2, 0.0),
                    ..resting_at(at(0.0, 0.0, 0.0))
                },
                BodyKind::Fixed,
            )
            .unwrap();
        assert_eq!(
            world.bricks_near_in(BodyId(1), 0.0, BodyId(2)),
            bricks([1, 0, 0], [1, 0, 0])
        );
        assert_eq!(
            world.bricks_near(BodyId(1), 0.0),
            bricks([0, 0, -2], [0, 0, -2])
        );
    }

    /// The corners of all the boxes of some bricks: the lowest brick and the highest of any of them.
    fn extent_of(bricks: &SweptBricks) -> ([i128; 3], [i128; 3]) {
        let (mut low, mut high) = ([i128::MAX; 3], [i128::MIN; 3]);
        for each in bricks.boxes() {
            let (min, max) = (each.min(), each.max());
            for (axis, (lowest, highest)) in
                [(min.x(), max.x()), (min.y(), max.y()), (min.z(), max.z())]
                    .into_iter()
                    .enumerate()
            {
                low[axis] = low[axis].min(lowest);
                high[axis] = high[axis].max(highest);
            }
        }
        (low, high)
    }

    #[test]
    fn the_bricks_a_body_will_reach_are_ahead_of_it_in_the_world_and_in_the_coordinates_of_a_body_it_is_turned_against()
     {
        // A cube of a voxel at (10, 10, 10), going along +x, with a margin of 1,000 voxels past a cap of 128: the bricks within 128 of it every way (-118 to 139: bricks -4 to 4), and
        // along +x for the 872 more (to 1,011: brick 31), and no farther any other way.
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        world
            .add_body(
                BodyId(1),
                resting_at(at(10.0, 10.0, 10.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &Hull::cube(1))
            .unwrap();
        let ahead = world
            .bricks_ahead(BodyId(1), 1000.0, 128.0, [1.0, 0.0, 0.0])
            .unwrap();
        assert_eq!(extent_of(&ahead), ([-4, -4, -4], [31, 4, 4]));
        // Going along -z (a way of any length) it is that way: -118 - 872 = -990, brick -31. A margin within the cap is the cube whatever the way.
        let behind = world
            .bricks_ahead(BodyId(1), 1000.0, 128.0, [0.0, 0.0, -2.0])
            .unwrap();
        assert_eq!(extent_of(&behind), ([-4, -4, -31], [4, 4, 4]));
        let cube = world.bricks_near(BodyId(1), 100.0).unwrap();
        let near = world
            .bricks_ahead(BodyId(1), 100.0, 128.0, [1.0, 0.0, 0.0])
            .unwrap();
        assert_eq!(near.boxes(), &[cube]);
        // Nothing for a body that is not there, or has no blocks yet.
        assert_eq!(world.bricks_ahead(BodyId(7), 1000.0, 128.0, [1.0; 3]), None);

        // Seen from a body at the origin turned a quarter about the vertical axis (its +x is the world's -z, its +z the world's +x), the same cube at (10, 10, -50) is at (49 to
        // 50, 10 to 11, 10 to 11): bricks -3 to 5 for the 128 every way in x, and -4 to 4 in the others. Going along the world's -z it goes along that body's +x, for 872 more
        // (to 1,050: brick 32).
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        world
            .add_body(
                BodyId(1),
                resting_at(at(10.0, 10.0, -50.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &Hull::cube(1))
            .unwrap();
        world
            .add_body(
                BodyId(2),
                BodyState {
                    orientation: Orientation::from_yaw_pitch(std::f64::consts::FRAC_PI_2, 0.0),
                    ..resting_at(at(0.0, 0.0, 0.0))
                },
                BodyKind::Fixed,
            )
            .unwrap();
        let turned = world
            .bricks_ahead_in(BodyId(1), 1000.0, 128.0, [0.0, 0.0, -1.0], BodyId(2))
            .unwrap();
        assert_eq!(extent_of(&turned), ([-3, -4, -4], [32, 4, 4]));
        assert_eq!(
            world.bricks_ahead_in(BodyId(1), 1000.0, 128.0, [0.0, 0.0, -1.0], BodyId(7)),
            None
        );
    }

    /// The first of some margins whose bricks ahead have each brick of the last, by making the bricks of each margin (the way the rings of a ship's terrain were first found).
    fn first_margins_by_making_each(
        ahead: impl Fn(f64) -> Option<SweptBricks>,
        margins: &[f64],
    ) -> std::collections::BTreeMap<BrickCoordinate, usize> {
        let mut first = std::collections::BTreeMap::new();
        for (position, &margin) in margins.iter().enumerate() {
            for brick in ahead(margin).expect("the body is there").bricks() {
                first.entry(brick).or_insert(position);
            }
        }
        first
    }

    fn first_margins_by_one_pass(
        visit_all: impl FnOnce(&mut dyn FnMut(BrickCoordinate, usize)) -> Option<()>,
    ) -> std::collections::BTreeMap<BrickCoordinate, usize> {
        let mut first: std::collections::BTreeMap<BrickCoordinate, usize> =
            std::collections::BTreeMap::new();
        visit_all(&mut |brick, position| {
            first
                .entry(brick)
                .and_modify(|seen| *seen = (*seen).min(position))
                .or_insert(position);
        })
        .expect("the body is there");
        first
    }

    #[test]
    fn the_first_margin_of_each_brick_ahead_is_that_of_making_the_bricks_of_each_in_the_world_and_in_a_body_it_is_turned_against()
     {
        let margins = [40.0, 128.0, 129.0, 300.0, 1000.0, 1000.0, 1300.5];
        let way = [0.3, -0.2, -1.0];
        let mut world = BodyWorld::new(BrickCoordinate::new(2, -1, 3), BodySettings::default());
        world
            .add_body(
                BodyId(1),
                resting_at(at(10.0, 10.0, -50.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &Hull::cube(3))
            .unwrap();
        world
            .add_body(
                BodyId(2),
                BodyState {
                    orientation: Orientation::from_yaw_pitch(0.7, 0.2),
                    ..resting_at(at(5.0, -7.0, 1.0))
                },
                BodyKind::Fixed,
            )
            .unwrap();
        let reach = Reach {
            margins: &margins,
            cap: 128.0,
            direction: way,
        };
        assert_eq!(
            first_margins_by_one_pass(|visit| world.visit_bricks_ahead(
                BodyId(1),
                reach,
                |_| false,
                visit
            )),
            first_margins_by_making_each(
                |margin| world.bricks_ahead(BodyId(1), margin, 128.0, way),
                &margins
            )
        );
        assert_eq!(
            first_margins_by_one_pass(|visit| world.visit_bricks_ahead_in(
                BodyId(1),
                reach,
                BodyId(2),
                |_| false,
                visit
            )),
            first_margins_by_making_each(
                |margin| world.bricks_ahead_in(BodyId(1), margin, 128.0, way, BodyId(2)),
                &margins
            )
        );
        // What is said to be air is not visited, in the world and in a body's coordinates.
        let mut visited = 0;
        world
            .visit_bricks_ahead(BodyId(1), reach, |_| true, |_, _| visited += 1)
            .unwrap();
        world
            .visit_bricks_ahead_in(BodyId(1), reach, BodyId(2), |_| true, |_, _| visited += 1)
            .unwrap();
        assert_eq!(visited, 0);
        // A body that is not there, or a frame that is not, has none.
        assert_eq!(
            world.visit_bricks_ahead(BodyId(7), reach, |_| false, |_, _| {}),
            None
        );
        assert_eq!(
            world.visit_bricks_ahead_in(BodyId(1), reach, BodyId(7), |_| false, |_, _| {}),
            None
        );
    }

    #[test]
    fn a_brick_taken_from_a_fixed_body_lets_what_sleeps_on_it_fall_and_one_that_is_not_there_changes_nothing()
     {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings::default());
        ship_of(
            &mut world,
            1,
            &Hull::cube(8),
            resting_at(at(0.0, 0.0, 0.0)),
            BodyKind::Fixed,
        );
        ship_of(
            &mut world,
            2,
            &Hull::cube(2),
            resting_at(at(3.0, 10.0, 3.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 80);
        assert!((height_of(&world, 2) - 8.0).abs() < 0.02);
        assert!(world.is_asleep(BodyId(2)));
        // Nothing to take from a brick the body has no voxels in, or from a body that is not there.
        assert_eq!(
            world.remove_brick(BodyId(1), BrickCoordinate::new(1, 0, 0)),
            Ok(())
        );
        assert_eq!(
            world.remove_brick(BodyId(9), BrickCoordinate::ORIGIN),
            Err(BodyError::UnknownBody(BodyId(9)))
        );
        run(&mut world, 20);
        assert!(world.is_asleep(BodyId(2)));
        assert!((height_of(&world, 2) - 8.0).abs() < 0.02);
        // The brick it rests on goes, and it is woken and falls.
        world
            .remove_brick(BodyId(1), BrickCoordinate::ORIGIN)
            .unwrap();
        run(&mut world, 40);
        // (Free fall at 5 for two seconds is 10 voxels.)
        let fallen = height_of(&world, 2);
        assert!((fallen - (8.0 - 10.0)).abs() < 0.1, "{fallen}");
        // And the place is empty, not filled: another that is let go over it falls through where the brick was.
        ship_of(
            &mut world,
            3,
            &Hull::cube(2),
            resting_at(at(3.0, 40.0, 3.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 120);
        assert!(height_of(&world, 3) < 0.0, "{}", height_of(&world, 3));
    }

    #[test]
    fn a_ship_falls_by_gravity_comes_to_rest_on_the_ground_and_goes_to_sleep() {
        // On the planet of the default, 5 metres a second a second.
        let mut world = world_with_ground_and(BodySettings::default());
        let hull = Hull::cube(4);
        ship_of(
            &mut world,
            1,
            &hull,
            resting_at(at(8.0, 6.0, 8.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 2);
        // After a tenth of a second in a gravity of 5 it is falling at about half a metre a second.
        let velocity = world.state(BodyId(1)).unwrap().linear_velocity;
        assert!((velocity[1] + 0.5).abs() < 0.02, "{velocity:?}");
        assert!(velocity[0].abs() < 1e-4 && velocity[2].abs() < 1e-4);
        run(&mut world, 98);
        let height = height_of(&world, 1);
        assert!(
            height.abs() < 0.02,
            "it rests on the ground, not in it: {height}"
        );
        assert!(speed_of(&world, 1) < 0.01);
        assert!(world.is_asleep(BodyId(1)), "a body at rest sleeps");
        let state = world.state(BodyId(1)).unwrap();
        let offset = state.position.offset();
        // Landing on a face may slide it a few hundredths of a voxel.
        assert!(
            (offset[0] - 8.0).abs() < 0.05 && (offset[2] - 8.0).abs() < 0.05,
            "{offset:?}"
        );
        let [x, y, z, w] = state.orientation.components();
        assert!(x.abs() < 1e-3 && y.abs() < 1e-3 && z.abs() < 1e-3 && w > 0.9999);
    }

    #[test]
    fn a_force_accelerates_a_ship_by_its_mass_for_one_tick_only_and_one_off_centre_turns_it() {
        let mut world = BodyWorld::new(
            BrickCoordinate::ORIGIN,
            BodySettings {
                gravity: [0.0; 3],
                ..BodySettings::default()
            },
        );
        // A 2 by 2 by 2 ship of density 5: a mass of 40.
        let hull = Hull::cube(2);
        ship_of(
            &mut world,
            1,
            &hull,
            resting_at(at(0.0, 0.0, 0.0)),
            BodyKind::Dynamic,
        );
        world.set_mass(BodyId(1), hull.mass(5.0)).unwrap();
        world
            .apply_force(BodyId(1), [400.0, 0.0, 0.0], None)
            .unwrap();
        world.step();
        let velocity = world.state(BodyId(1)).unwrap().linear_velocity;
        // 400 / 40 = 10 voxels a second a second, for a twentieth of a second.
        assert!((velocity[0] - 0.5).abs() < 1e-3, "{velocity:?}");
        // The force was for that step alone.
        world.step();
        assert!((world.state(BodyId(1)).unwrap().linear_velocity[0] - 0.5).abs() < 1e-3);
        assert_eq!(world.state(BodyId(1)).unwrap().angular_velocity, [0.0; 3]);
        // The same push at a place further along z than the centre (z = 1) turns the ship about y, counter-clockwise seen from above.
        world
            .set_state(BodyId(1), resting_at(at(0.0, 0.0, 0.0)))
            .unwrap();
        world
            .apply_force(BodyId(1), [400.0, 0.0, 0.0], Some([1.0, 1.0, 2.0]))
            .unwrap();
        world.step();
        let turning = world.state(BodyId(1)).unwrap().angular_velocity;
        assert!(turning[1] > 0.1, "{turning:?}");
        assert!(turning[0].abs() < 1e-4 && turning[2].abs() < 1e-4);
    }

    #[test]
    fn a_torque_turns_a_ship_by_its_inertia_for_one_tick_only_and_moves_its_centre_nowhere() {
        let mut world = BodyWorld::new(
            BrickCoordinate::ORIGIN,
            BodySettings {
                gravity: [0.0; 3],
                ..BodySettings::default()
            },
        );
        // A 2 by 2 by 2 ship of density 5: a mass of 40, and about any axis through its middle 40 * (4 + 4) / 12.
        let hull = Hull::cube(2);
        ship_of(
            &mut world,
            1,
            &hull,
            resting_at(at(0.0, 0.0, 0.0)),
            BodyKind::Dynamic,
        );
        world.set_mass(BodyId(1), hull.mass(5.0)).unwrap();
        world.apply_torque(BodyId(1), [0.0, 100.0, 0.0]).unwrap();
        world.step();
        let state = world.state(BodyId(1)).unwrap();
        // 100 / (80 / 3) = 3.75 radians a second a second, for a twentieth of a second.
        assert!(
            (state.angular_velocity[1] - 3.75 / 20.0).abs() < 1e-3,
            "{:?}",
            state.angular_velocity
        );
        assert!(state.angular_velocity[0].abs() < 1e-5 && state.angular_velocity[2].abs() < 1e-5);
        assert_eq!(state.linear_velocity, [0.0; 3], "a torque does not push");
        // The torque was for that step alone.
        world.step();
        assert!((world.state(BodyId(1)).unwrap().angular_velocity[1] - 3.75 / 20.0).abs() < 1e-3);
    }

    #[test]
    fn taking_the_blocks_under_a_ship_away_lets_it_sink_by_that_much() {
        let mut world = world_with_ground();
        let mut hull = Hull::cube(4);
        ship_of(
            &mut world,
            1,
            &hull,
            resting_at(at(8.0, 0.0, 8.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 40);
        assert!(height_of(&world, 1).abs() < 0.02);
        // The bottom layer goes: the ship is made again of what is left, and settles a voxel lower.
        for x in 0..4 {
            for z in 0..4 {
                hull.0.remove(&VoxelCoordinate::new(x, 0, z));
            }
        }
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &hull)
            .unwrap();
        run(&mut world, 80);
        let height = height_of(&world, 1);
        assert!((height + 1.0).abs() < 0.02, "{height}");
    }

    #[test]
    fn blocks_that_fill_part_of_their_cell_are_boxes_that_bodies_rest_on() {
        let mut world = world_with_ground();
        let mut hull = Hull::default();
        // The upper half of the one voxel: its underside is half way up the voxel.
        hull.0.insert(
            VoxelCoordinate::new(0, 0, 0),
            Collision::Partial(Arc::from(vec![ShapeBox {
                min: [0, 4, 0],
                max: [8, 8, 8],
            }])),
        );
        world
            .add_body(BodyId(1), resting_at(at(8.0, 3.0, 8.0)), BodyKind::Dynamic)
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &hull)
            .unwrap();
        world
            .set_mass(
                BodyId(1),
                MassMoments::of_voxel([0, 0, 0], 1.0).properties().unwrap(),
            )
            .unwrap();
        run(&mut world, 80);
        let height = height_of(&world, 1);
        assert!(
            (height + 0.5).abs() < 0.02,
            "the ship origin is half a voxel under the ground: {height}"
        );
        // Taking the block away takes the box away: nothing is left to rest on.
        hull.0.clear();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &hull)
            .unwrap();
        run(&mut world, 20);
        assert!(
            height_of(&world, 1) < -3.0,
            "it fell through where it had nothing"
        );
    }

    #[test]
    fn a_ship_lands_on_a_fixed_one_and_a_fixed_one_made_to_move_again_starts_from_rest() {
        let mut world = world_with_ground();
        ship_of(
            &mut world,
            1,
            &Hull::cube(4),
            resting_at(at(0.0, 0.0, 0.0)),
            BodyKind::Fixed,
        );
        ship_of(
            &mut world,
            2,
            &Hull::cube(2),
            resting_at(at(1.0, 10.0, 1.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 80);
        assert_eq!(height_of(&world, 1), 0.0, "a fixed body does not move");
        let height = height_of(&world, 2);
        assert!(
            (height - 4.0).abs() < 0.02,
            "it rests on top of the fixed one: {height}"
        );
        // Fixed, a falling ship stops where it is; dynamic again, it falls from rest.
        ship_of(
            &mut world,
            3,
            &Hull::cube(2),
            resting_at(at(20.0, 20.0, 20.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 4);
        world.set_kind(BodyId(3), BodyKind::Fixed).unwrap();
        let held = height_of(&world, 3);
        run(&mut world, 10);
        assert_eq!(height_of(&world, 3), held);
        world.set_kind(BodyId(3), BodyKind::Dynamic).unwrap();
        assert_eq!(speed_of(&world, 3), 0.0);
        run(&mut world, 2);
        assert!(height_of(&world, 3) < held);
    }

    // ---- kinematic bodies: ones that go where their velocity says, whatever is on them ----

    /// A world with gravity and no ground, in which a body can be shown to move or not.
    fn world_without_ground() -> BodyWorld {
        BodyWorld::new(BrickCoordinate::ORIGIN, heavy_planet())
    }

    fn place_of(world: &BodyWorld, id: u64) -> [f64; 3] {
        let state = world.state(BodyId(id)).unwrap();
        let (brick, offset) = (state.position.brick(), state.position.offset());
        [
            brick.x() as f64 * 32.0 + offset[0],
            brick.y() as f64 * 32.0 + offset[1],
            brick.z() as f64 * 32.0 + offset[2],
        ]
    }

    fn moving(position: WorldPosition, linear: [f64; 3], angular: [f64; 3]) -> BodyState {
        BodyState {
            position,
            orientation: Orientation::IDENTITY,
            linear_velocity: linear,
            angular_velocity: angular,
        }
    }

    #[test]
    fn a_kinematic_body_goes_at_its_velocity_and_gravity_does_not_move_it() {
        let mut world = world_without_ground();
        ship_of(
            &mut world,
            1,
            &Hull::cube(4),
            moving(at(0.0, 100.0, 0.0), [3.0, 0.0, -1.0], [0.0; 3]),
            BodyKind::Kinematic,
        );
        run(&mut world, 100);
        // Five seconds at (3, 0, -1) a second, and not a bit fallen.
        let [x, y, z] = place_of(&world, 1);
        assert!(
            (x - 15.0).abs() < 1e-3 && (y - 100.0).abs() < 1e-3 && (z + 5.0).abs() < 1e-3,
            "{x} {y} {z}"
        );
        assert_eq!(
            world.state(BodyId(1)).unwrap().linear_velocity,
            [3.0, 0.0, -1.0]
        );
    }

    #[test]
    fn a_kinematic_body_that_turns_keeps_turning_at_its_angular_velocity() {
        let mut world = world_without_ground();
        ship_of(
            &mut world,
            1,
            &Hull::cube(4),
            moving(at(0.0, 100.0, 0.0), [0.0; 3], [0.0, 0.5, 0.0]),
            BodyKind::Kinematic,
        );
        run(&mut world, 40);
        // Two seconds at half a radian a second is a radian: the quaternion of a turn about y by one radian is (0, sin 1/2, 0, cos 1/2).
        let [x, y, z, w] = world.state(BodyId(1)).unwrap().orientation.components();
        assert!(x.abs() < 1e-6 && z.abs() < 1e-6, "{x} {z}");
        assert!(
            (y - libm::sin(0.5)).abs() < 1e-4 && (w - libm::cos(0.5)).abs() < 1e-4,
            "{y} {w}"
        );
    }

    #[test]
    fn a_ship_resting_on_a_kinematic_body_that_moves_is_carried_with_it_and_does_not_slide_off() {
        let mut world = world_without_ground();
        // A slab of 16 by 2 by 16, moving along x at 4 metres a second, with a cube of 2 on it.
        let mut slab = Hull::default();
        for x in 0..16 {
            for y in 0..2 {
                for z in 0..16 {
                    slab.0
                        .insert(VoxelCoordinate::new(x, y, z), Collision::Full);
                }
            }
        }
        ship_of(
            &mut world,
            1,
            &slab,
            moving(at(0.0, 100.0, 0.0), [4.0, 0.0, 0.0], [0.0; 3]),
            BodyKind::Kinematic,
        );
        ship_of(
            &mut world,
            2,
            &Hull::cube(2),
            moving(at(7.0, 102.01, 7.0), [4.0, 0.0, 0.0], [0.0; 3]),
            BodyKind::Dynamic,
        );
        run(&mut world, 120);
        // Six seconds: the slab is 24 along, and the cube is still on it (above its top at 102, over its middle) and has gone as far.
        let slab_at = place_of(&world, 1);
        let cube_at = place_of(&world, 2);
        assert!((slab_at[0] - 24.0).abs() < 1e-3, "{slab_at:?}");
        assert!(
            (cube_at[0] - slab_at[0] - 7.0).abs() < 0.2,
            "{cube_at:?} on {slab_at:?}"
        );
        assert!((cube_at[1] - 102.0).abs() < 0.05, "{cube_at:?}");
        assert!((cube_at[2] - 7.0).abs() < 0.2, "{cube_at:?}");
    }

    #[test]
    fn a_ship_resting_on_a_kinematic_body_that_turns_is_carried_round_with_it() {
        let mut world = world_without_ground();
        // A slab of 16 by 2 by 16 turning about the vertical line through its middle (8, 8) at a fifth of a radian a second, with a cube 6 voxels from the middle.
        let mut slab = Hull::default();
        for x in 0..16 {
            for y in 0..2 {
                for z in 0..16 {
                    slab.0
                        .insert(VoxelCoordinate::new(x, y, z), Collision::Full);
                }
            }
        }
        let middle = BodyMass {
            centre_of_mass: [8.0, 1.0, 8.0],
            ..slab.mass(1.0)
        };
        world
            .add_body(
                BodyId(1),
                moving(at(0.0, 100.0, 0.0), [0.0; 3], [0.0, 0.2, 0.0]),
                BodyKind::Kinematic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &slab)
            .unwrap();
        world.set_mass(BodyId(1), middle).unwrap();
        ship_of(
            &mut world,
            2,
            &Hull::cube(2),
            resting_at(at(13.0, 102.01, 7.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 100);
        // Five seconds at 0.2 a second is a radian, about the middle of the slab (its centre of mass): the cube has turned the radian with it, still sits on it
        // (its height is the slab's top) and is about six voxels from its axis, where it was put.
        let [x, y, z, w] = world.state(BodyId(2)).unwrap().orientation.components();
        assert!(
            x.abs() < 0.02
                && z.abs() < 0.02
                && (y - libm::sin(0.5f64)).abs() < 0.03
                && (w - libm::cos(0.5f64)).abs() < 0.03,
            "{x} {y} {z} {w}"
        );
        let [cube_x, cube_y, cube_z] = place_of(&world, 2);
        assert!((cube_y - 102.0).abs() < 0.1, "{cube_y}");
        let apart = ((cube_x - 8.0) * (cube_x - 8.0) + (cube_z - 8.0) * (cube_z - 8.0)).sqrt();
        assert!(
            (3.0..9.0).contains(&apart),
            "{apart} from the axis at {cube_x} {cube_z}"
        );
        // And it has moved round: it began at x = 13 on the +x side.
        assert!(cube_x < 12.0, "{cube_x}");
    }

    #[test]
    fn a_body_can_be_made_kinematic_and_made_to_move_again_and_set_state_gives_it_a_place_and_a_velocity()
     {
        let mut world = world_without_ground();
        ship_of(
            &mut world,
            1,
            &Hull::cube(2),
            resting_at(at(0.0, 100.0, 0.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 4);
        let fallen = height_of(&world, 1);
        assert!(fallen < 100.0);
        world.set_kind(BodyId(1), BodyKind::Kinematic).unwrap();
        world
            .set_state(
                BodyId(1),
                moving(at(10.0, 50.0, 0.0), [0.0, 2.0, 0.0], [0.0; 3]),
            )
            .unwrap();
        run(&mut world, 20);
        // One second at 2 a second up, from where it was put.
        assert!((height_of(&world, 1) - 52.0).abs() < 1e-3);
        // Made to move by forces again, it goes on at the speed it had (a fixed body has none, and starts from rest), and then gravity has it.
        world.set_kind(BodyId(1), BodyKind::Dynamic).unwrap();
        assert_eq!(
            world.state(BodyId(1)).unwrap().linear_velocity,
            [0.0, 2.0, 0.0]
        );
        run(&mut world, 40);
        assert!(
            speed_of(&world, 1) > 20.0,
            "falling at 32 a second a second"
        );
        // The same kind twice changes nothing.
        world.set_kind(BodyId(1), BodyKind::Dynamic).unwrap();
    }

    #[test]
    fn a_ship_is_held_up_by_the_terrain_colliders_that_exist_and_falls_where_they_do_not() {
        let mut world = world_with_ground();
        assert_eq!(world.terrain_brick_count(), 9);
        let hull = Hull::cube(2);
        ship_of(
            &mut world,
            1,
            &hull,
            resting_at(at(8.0, 3.0, 8.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 60);
        assert!(height_of(&world, 1).abs() < 0.02);
        // The brick under it goes, and so does the ground there.
        world.remove_terrain_brick(BrickCoordinate::new(0, -1, 0));
        assert_eq!(world.terrain_brick_count(), 8);
        world
            .set_state(BodyId(1), resting_at(at(8.0, 3.0, 8.0)))
            .unwrap();
        run(&mut world, 40);
        assert!(height_of(&world, 1) < -10.0);
        // And back: made again, it holds.
        world.set_terrain_brick(BrickCoordinate::new(0, -1, 0), &mut Ground { top: 0 });
        world
            .set_state(BodyId(1), resting_at(at(8.0, 3.0, 8.0)))
            .unwrap();
        run(&mut world, 60);
        assert!(height_of(&world, 1).abs() < 0.02);
        // A brick that has nothing to touch makes no collider.
        world.set_terrain_brick(BrickCoordinate::new(5, 5, 5), &mut Ground { top: 0 });
        assert_eq!(world.terrain_brick_count(), 9);
    }

    #[test]
    fn a_box_of_a_brick_far_along_the_ship_is_where_that_brick_is() {
        let mut world = world_with_ground();
        // The same half block as before, in the voxel (40, 0, 0), which is in the brick (1, 0, 0).
        let mut hull = Hull::default();
        hull.0.insert(
            VoxelCoordinate::new(40, 0, 0),
            Collision::Partial(Arc::from(vec![ShapeBox {
                min: [0, 4, 0],
                max: [8, 8, 8],
            }])),
        );
        world
            .add_body(
                BodyId(1),
                resting_at(at(-32.0, 3.0, 8.0)),
                BodyKind::Dynamic,
            )
            .unwrap();
        world
            .set_brick(BodyId(1), BrickCoordinate::new(1, 0, 0), &mut &hull)
            .unwrap();
        world
            .set_mass(
                BodyId(1),
                MassMoments::of_voxel([40, 0, 0], 1.0).properties().unwrap(),
            )
            .unwrap();
        run(&mut world, 80);
        // The block is at x 40 of the ship, so at x 8 of the world, over the ground, where it holds the ship up half a voxel down.
        let height = height_of(&world, 1);
        assert!((height + 0.5).abs() < 0.02, "{height}");
    }

    #[test]
    fn a_removed_body_leaves_nothing_behind_and_a_terrain_brick_made_again_replaces_the_old_one() {
        let mut world = world_with_ground();
        ship_of(
            &mut world,
            1,
            &Hull::cube(6),
            resting_at(at(8.0, 0.0, 8.0)),
            BodyKind::Fixed,
        );
        world.remove_body(BodyId(1)).unwrap();
        // Where it was there is only the ground: a ship dropped there rests on that.
        ship_of(
            &mut world,
            2,
            &Hull::cube(2),
            resting_at(at(9.0, 10.0, 9.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 80);
        assert!(
            height_of(&world, 2).abs() < 0.02,
            "{}",
            height_of(&world, 2)
        );
        // The ground there made again from a source with nothing in it: nothing is left of the old one.
        struct Nothing;
        impl CollisionSource for Nothing {
            fn collision_at(&mut self, _: VoxelCoordinate) -> Collision {
                Collision::Empty
            }
        }
        world.set_terrain_brick(BrickCoordinate::new(0, -1, 0), &mut Nothing);
        world
            .set_state(BodyId(2), resting_at(at(9.0, 3.0, 9.0)))
            .unwrap();
        run(&mut world, 40);
        assert!(height_of(&world, 2) < -10.0);
    }

    #[test]
    fn a_turned_ship_falls_without_turning_and_lands_without_going_into_the_ground() {
        let mut world = world_with_ground();
        let hull = Hull::cube(4);
        let orientation = Orientation::from_yaw_pitch(0.5, 0.3);
        let state = BodyState {
            orientation,
            ..resting_at(at(8.0, 12.0, 8.0))
        };
        ship_of(&mut world, 1, &hull, state, BodyKind::Dynamic);
        run(&mut world, 5);
        // (The solver holds it as f64, and the turn is normalised again each time it is read: what was set stays, to rounding.)
        let held = world.state(BodyId(1)).unwrap().orientation.components();
        for (held, set) in held.into_iter().zip(orientation.components()) {
            assert!((held - set).abs() < 1e-12, "{held} against {set}");
        }
        run(&mut world, 120);
        assert!(world.is_asleep(BodyId(1)));
        // No corner of the hull is below the ground, to within the skin of a contact, and the lowest is on it.
        let final_state = world.state(BodyId(1)).unwrap();
        let [x, y, z, w] = final_state.orientation.components();
        let turn = Rotation::from_xyzw(x, y, z, w);
        let origin_height = height_of(&world, 1);
        let mut lowest = Real::MAX;
        for corner_x in [0.0, 4.0] {
            for corner_y in [0.0, 4.0] {
                for corner_z in [0.0, 4.0] {
                    let corner = turn * Vector::new(corner_x, corner_y, corner_z);
                    lowest = lowest.min(origin_height + corner.y);
                }
            }
        }
        assert!(lowest > -0.05, "{lowest}");
        assert!(lowest < 0.05, "it rests on the ground: {lowest}");
    }

    #[test]
    fn positions_far_from_the_origin_of_the_frame_and_moving_it_keep_a_ship_where_it_is() {
        let mut world = world_with_ground();
        let far = WorldPosition::new(BrickCoordinate::new(500, 3, -400), [1.0, 2.0, 3.0]);
        ship_of(
            &mut world,
            1,
            &Hull::cube(2),
            resting_at(far),
            BodyKind::Fixed,
        );
        let read = world.state(BodyId(1)).unwrap().position;
        assert_eq!(read.brick(), far.brick());
        for axis in 0..3 {
            assert!(
                (read.offset()[axis] - far.offset()[axis]).abs() < 0.002,
                "{read:?}"
            );
        }
        // A ship at rest on the ground, and the frame moved to a brick far away, with the terrain it stands on: it rests as before.
        ship_of(
            &mut world,
            2,
            &Hull::cube(2),
            resting_at(at(8.0, 3.0, 8.0)),
            BodyKind::Dynamic,
        );
        run(&mut world, 60);
        let before = world.state(BodyId(2)).unwrap().position;
        world.recentre(BrickCoordinate::new(3, 0, 3));
        assert_eq!(world.origin(), BrickCoordinate::new(3, 0, 3));
        let after = world.state(BodyId(2)).unwrap().position;
        assert_eq!(after.brick(), before.brick());
        for axis in 0..3 {
            assert!((after.offset()[axis] - before.offset()[axis]).abs() < 1e-3);
        }
        world
            .set_state(BodyId(2), resting_at(at(8.0, 3.0, 8.0)))
            .unwrap();
        run(&mut world, 60);
        assert!(
            height_of(&world, 2).abs() < 0.02,
            "the terrain moved with the frame"
        );
    }

    #[test]
    fn what_is_asked_of_a_body_that_is_not_there_or_a_brick_that_is_too_far_is_an_error_and_changes_nothing()
     {
        let mut world = world_with_ground();
        let ghost = BodyId(9);
        let state = resting_at(at(0.0, 0.0, 0.0));
        let unknown = Err(BodyError::UnknownBody(ghost));
        assert_eq!(world.remove_body(ghost), unknown);
        assert_eq!(world.set_kind(ghost, BodyKind::Fixed), unknown);
        assert_eq!(world.set_state(ghost, state), unknown);
        assert_eq!(world.apply_force(ghost, [1.0; 3], None), unknown);
        assert_eq!(world.apply_torque(ghost, [1.0; 3]), unknown);
        assert_eq!(world.set_mass(ghost, Hull::cube(1).mass(1.0)), unknown);
        assert_eq!(
            world.set_brick(ghost, BrickCoordinate::ORIGIN, &mut &Hull::cube(1)),
            unknown
        );
        assert_eq!(world.state(ghost), None);
        assert!(!world.is_asleep(ghost));

        world.add_body(BodyId(1), state, BodyKind::Dynamic).unwrap();
        assert_eq!(
            world.add_body(BodyId(1), state, BodyKind::Fixed),
            Err(BodyError::DuplicateBody(BodyId(1)))
        );
        // A brick 2^27 bricks along is 2^32 voxels: beyond what the coordinates of a collider hold.
        assert_eq!(
            world.set_brick(
                BodyId(1),
                BrickCoordinate::new(1 << 27, 0, 0),
                &mut &Hull::cube(1)
            ),
            Err(BodyError::BrickOutOfRange)
        );
        assert_eq!(world.body_count(), 1);
        world.remove_body(BodyId(1)).unwrap();
        assert_eq!(world.body_count(), 0);
        run(&mut world, 3);
    }

    /// A scene that uses most of what there is: ground, ships of different shapes (one turned), a fixed one, forces, an edit.
    fn busy_scene() -> BodyWorld {
        busy_scene_under(heavy_planet())
    }

    fn busy_scene_under(settings: BodySettings) -> BodyWorld {
        let mut world = world_with_ground_and(settings);
        let mut ell = Hull::cube(3);
        ell.0.remove(&VoxelCoordinate::new(2, 2, 2));
        ell.0.remove(&VoxelCoordinate::new(2, 2, 1));
        ship_of(
            &mut world,
            1,
            &ell,
            resting_at(at(8.0, 9.0, 8.0)),
            BodyKind::Dynamic,
        );
        ship_of(
            &mut world,
            2,
            &Hull::cube(4),
            BodyState {
                orientation: Orientation::from_yaw_pitch(0.7, -0.4),
                linear_velocity: [1.0, 0.0, 0.5],
                ..resting_at(at(-6.0, 14.0, 7.0))
            },
            BodyKind::Dynamic,
        );
        ship_of(
            &mut world,
            3,
            &Hull::cube(2),
            resting_at(at(9.0, 0.0, -9.0)),
            BodyKind::Fixed,
        );
        for tick in 0..120 {
            if tick % 7 == 0 {
                world
                    .apply_force(BodyId(1), [30.0, 0.0, -10.0], Some([1.0, 1.0, 1.0]))
                    .unwrap();
            }
            if tick == 60 {
                ell.0.remove(&VoxelCoordinate::new(0, 0, 0));
                world
                    .set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut &ell)
                    .unwrap();
            }
            world.step();
        }
        world
    }

    #[test]
    fn the_same_calls_give_the_same_bits_and_those_bits_are_the_same_on_every_machine() {
        let (first, second) = (busy_scene(), busy_scene());
        assert_eq!(first.state_hash(), second.state_hash());
        // Written down once; a change in it is a change in the simulation (and Windows and Linux must agree on it).
        // (Moved on purpose, Phase 38a: 8_592_658_610_343_128_269 before. Orientations are f64 (Phase 38a, 2026-10-23): a yaw and a pitch are turned into a quaternion in f64 and rounded once to the f32 the solver takes, which is not always the f32 the old arithmetic in f32 gave, to the last bit. Control: with `from_yaw_pitch` put back to the f32 arithmetic and nothing else changed, the old value came back; so this is the only thing that moved it.)
        // (Moved on purpose, 2026-11-01: 13_989_029_006_912_403_583 before. Rapier works in f64 now (`rapier3d-f64`, with `enhanced-determinism`), and a hash is of the bits of the numbers, so every one of them moved. Nothing else is claimed to be the same bit for bit. Control, in `docs/history/joint-probe.md`: the falling ship is the same to four places until its first hard
        // impact (25.6 metres a second, 0.43 of a metre a substep); the impact then resolves as the old f32 build resolves it with four times the substeps (about 6.2, -3.9, 7.1 metres a second after it, in both),
        // where the old f32 build with the usual three gave about 2.5, 5.0, 5.6. The same scene with 12 substeps agrees between the two to a fifth of a percent.)
        // (Moved on purpose, 2026-11-02: 17_811_401_868_764_439_420 before. The interface is `f64`, so the inputs are no longer rounded to `f32`: the time step 1/20, the yaw and pitch
        // 0.7 and -0.4, and the mass, centre of mass and inertia of a hull (worked out in `f64` and rounded to `f32` before). Control: with those three put back to what the `f32` gave
        // (the time step as `f64::from(1.0f32 / 20.0)`, the angles as `f64::from(0.7f32)` and `f64::from(-0.4f32)`, the three mass quantities rounded to `f32` and widened) and nothing
        // else changed, the old value came back bit for bit; so the three roundings are the only thing that moved it.)
        // (Moved on purpose, 2026-11-07: 5_759_799_545_177_561_133 before. `set_mass` brings the centre of mass in the world up to date at once, and a force at a point is turned about it; the
        // scene pushes a ship at a point in the tick its mass is set, which Rapier then turned about the ship's origin. Control: the same scene with the first force one tick later, so that no
        // force is in the tick the mass is set, hashes to 1_492_678_265_670_795_158 with and without the change.)
        // (Moved on purpose, 2026-11-14: 4_420_298_351_144_519_277 before. Every body is given 15 extra solver passes, and a step is cut where two bodies first touch (the ships
        // here land on the ground): step 4c-5-A of `docs/decisions/joints-and-cars.md`. Control: with `solver` set to nothing and the cut off the old value comes
        // back bit for bit, in the test next to this one; so those two are the only things that moved it.)
        // (Moved on purpose, 2026-11-14, the second time: 13_453_006_163_523_410_624 before. The solver makes 16 settling passes after each part of a step where Rapier makes one, and the
        // piece after a cut is what is left of the step, no longer a twelfth of a tick at most: `docs/history/loop-probe.md`, section 20. Control: with the one pass and the piece
        // of a twelfth of a tick put back, and nothing else changed, the old value came back bit for bit; so those two are the only things that moved it. The test next to this one
        // is the control of both: with `settling_passes` 1, no passes and no cut it is still what it was before step 4c-5-A.)
        // (Moved on purpose, 2026-11-14, the third time: 3_459_255_983_539_198_170 before. The 16 settling passes are made while a touch is found, or shapes that touch go against
        // each other, and for half a second after, and the world makes Rapier's one pass in between: `docs/history/loop-probe.md`, section 21. A touch is found at a closing speed
        // that is a speed (a millimetre a second), no longer what a step can take across the margin. Control, in the test after this one: with the 16 made between hits as well the old
        // value comes back bit for bit.)
        // (Moved on purpose, 2026-11-14, the fourth time: 8_652_255_924_237_869_372 before. The 15 extra passes are made in the pieces that are solved as a hit, as the settling
        // passes are, and no longer in every piece: `docs/history/loop-probe.md`, section 22. Control, in the test after this one: with them made between hits as well the old value
        // comes back bit for bit; ran at 367fa6b, as a test of its own that was removed when the next move made it no longer the world before.)
        // (Moved on purpose, 2026-11-14, the fifth time: 16_015_789_674_459_971_760 before. Whether two shapes that have a contact go against each other, which makes the pieces a hit,
        // is judged by the speeds of their bodies at the points of the contact, and no longer by a bound that has the whole reach of a turning body in it: the ground of a planet that
        // turns made a ship at rest on it a hit in every piece (`docs/history/loop-probe.md`, section 23). Control: with the rule as it was, and nothing else changed, the old value
        // comes back bit for bit (ran, with the file put back from a copy). The control of the third move, in the test after this one, makes every piece a hit and is not moved.)
        assert!(
            first.cuts_made() > 0,
            "no step was cut in the busy scene: the pin below is not about the cut"
        );
        // (Moved on purpose, 2026-12-08: 7_979_597_850_111_435_684 before, and in the two tests below 3_459_255_983_539_198_170 and 4_420_298_351_144_519_277. The terrain a body moves
        // near asks about its contacts, to leave out those on buried faces (`bodies/buried_faces.rs`), and Rapier does not reuse the contacts of a pair that is asked about. Controls,
        // ran: with no brick asking the three old values come back bit for bit; with bricks asking and nothing left out the three are the new ones, so no contact of this scene is
        // on a buried face.)
        assert_eq!(first.state_hash(), 4_826_837_498_423_192_267);
    }

    #[test]
    fn with_the_passes_of_a_hit_between_hits_as_well_the_busy_scene_is_what_it_was_bit_for_bit() {
        // The control of the move of 2026-11-14, the third time: the world as it was before the cost of the settling passes was cut (and the extra passes made for every body).
        let settings = BodySettings {
            solver_between_hits: BodySettings::default().solver,
            settling_passes_between_hits: BodySettings::default().settling_passes,
            ..heavy_planet()
        };
        assert_eq!(
            busy_scene_under(settings).state_hash(),
            15_903_850_541_067_372_136
        );
    }

    #[test]
    fn with_the_passes_and_the_cut_off_the_busy_scene_is_what_it_was_before_them_bit_for_bit() {
        let settings = BodySettings {
            solver: SolverDials::default(),
            settling_passes: 1,
            cut_at_first_touch: false,
            ..heavy_planet()
        };
        // (Moved on purpose, 2026-12-09: 4_985_089_979_288_730_800 before. A voxel of a body is tried against the boxes of the ground that are within a voxel of it and no others (Parry, our
        // copy, `docs/ship-terrain-cost.md`), and in this scene, with no cut at a first touch, Rapier took contacts that the old way made with boxes between one and two and a half voxels
        // away, which are not made now: a point that far is no use to the solver, but it was in the clusters that Rapier cuts to four points. Controls, ran: with the old Parry
        // (`5097faa`) the old value comes back bit for bit; with the boxes tried within two voxels, and not one, it does too, so those contacts are what moved it; the three other pins of this
        // scene, and the bounce one, did not move.)
        assert_eq!(
            busy_scene_under(settings).state_hash(),
            10_622_746_325_190_174_797
        );
    }
}
