//! Blocks that break under what they carry, in the world: how much each takes (`engine:strength`), and taking out of the world those that had more. What carries what is the
//! bodies' business (`physics`, `bodies/breaking.rs`). A block that breaks leaves nothing behind (the owner, 2026-12-08): it becomes air, of a ship, of the ground of a planet, whose
//! generator's ground it is written over as digging is, or of the terrain of a level.

use std::collections::HashMap;

use physics::{BodyWorld, Breaker, Part};
use server::{GridView, ServerWorld};
use voxel_grid::ChannelIndex;
use voxel_space::{BrickCoordinate, GridId, LevelIndex, VoxelCoordinate};

use crate::collision::{BlockCollisions, LastBrick, WorldTerrain};

/// The channels of a game's blocks, and which block is air.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BlockChannels {
    pub block: ChannelIndex,
    pub state: ChannelIndex,
    pub orientation: Option<ChannelIndex>,
    pub air: u32,
}

/// What says how much the blocks of one frame take through a tick, and takes the broken ones out of the world.
pub(crate) struct WorldBreaker<'a> {
    world: &'a mut ServerWorld,
    collisions: &'a BlockCollisions,
    channels: BlockChannels,
    /// The level the frame is in, whose terrain its bodies may press on.
    level: LevelIndex,
    /// How long a tick is, in seconds: a strength is a force, and a voxel takes it for one tick.
    time_step: f64,
    weakest: u32,
    /// What was asked about already.
    known: HashMap<Part, Option<f64>>,
    pub broken: u64,
}

impl<'a> WorldBreaker<'a> {
    /// For a table whose weakest block takes `weakest` kilonewtons.
    pub fn new(
        world: &'a mut ServerWorld,
        collisions: &'a BlockCollisions,
        channels: BlockChannels,
        level: LevelIndex,
        time_step: f64,
        weakest: u32,
    ) -> Self {
        Self {
            world,
            collisions,
            channels,
            level,
            time_step,
            weakest,
            known: HashMap::new(),
            broken: 0,
        }
    }

    /// What a force of so many kilonewtons gives in a tick.
    fn in_a_tick(&self, kilonewtons: u32) -> f64 {
        f64::from(kilonewtons) * 1000.0 * self.time_step
    }

    fn place(&self, part: Part) -> (GridId, VoxelCoordinate) {
        match part {
            Part::Body(id, voxel) => (GridId::new(id.0), voxel),
            Part::Terrain(voxel) => (GridId::root(self.level), voxel),
        }
    }

    fn look_up(&mut self, part: Part) -> Option<f64> {
        let (grid, voxel) = self.place(part);
        let mut view = self.world.grid(grid).ok()?;
        let block = view.get(self.channels.block, voxel).ok()?;
        if block == self.channels.air {
            return None;
        }
        let state = view.get(self.channels.state, voxel).ok()?;
        let strength = self.collisions.strength_of(block, state)?;
        Some(self.in_a_tick(strength))
    }
}

impl Breaker for WorldBreaker<'_> {
    fn weakest(&self) -> f64 {
        self.in_a_tick(self.weakest)
    }

    fn takes(&mut self, part: Part) -> Option<f64> {
        if let Some(&takes) = self.known.get(&part) {
            return takes;
        }
        let takes = self.look_up(part);
        self.known.insert(part, takes);
        takes
    }

    fn broke(&mut self, part: Part) {
        let (grid, voxel) = self.place(part);
        self.known.insert(part, None);
        // (Terrain this server cannot generate cannot be changed; it is not there to break.)
        let Ok(mut view) = self.world.grid(grid) else {
            return;
        };
        if view.set(self.channels.state, voxel, 0).is_err() {
            return;
        }
        if let Some(orientation) = self.channels.orientation {
            let _ = view.set(orientation, voxel, 0);
        }
        if view
            .set(self.channels.block, voxel, self.channels.air)
            .is_ok()
        {
            self.broken += 1;
        }
    }

    fn remake_terrain(&mut self, bodies: &mut BodyWorld, brick: BrickCoordinate) {
        let mut source = WorldTerrain {
            world: self.world,
            level: self.level,
            block_channel: self.channels.block,
            state_channel: self.channels.state,
            orientation_channel: self.channels.orientation,
            air: self.channels.air,
            collisions: self.collisions,
            last: LastBrick::default(),
        };
        bodies.set_terrain_brick(brick, &mut source);
    }
}
