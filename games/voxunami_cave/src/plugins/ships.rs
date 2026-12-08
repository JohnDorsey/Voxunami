//! `/ship`: a player makes a ship of what they built, and pushes it, holds it still, and pilots it. (Ships are made by the engine from
//! voxels of the terrain; which voxels, and what a pilot's keys do, are Cave's. `/ship pilot` is the hover controls and `/ship sit` flies from a
//! dev command seat (`seat.rs`). See `docs/specs/moving-grids-spec.md`, 2.7.)

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use block_models::{BlockTable, SharedBlockTable};
use game_shell::GameContent;
use grid_bodies::collision::BlockCollisions;
use grid_bodies::{DockedPair, Docking, JointDesk, UndockError};
use namespaced_id::NamespacedId;
use physics::Collision;
use player_presence::{Presence, SharedPresence, lock};
use plugin_host::{
    Argument, Arguments, CommandClass, CommandSpec, Datum, HandlerSpec, Phase, PlayerLeft, Plugin,
    Registrar, ScriptAttribute, Subject, SystemSpec, Thing,
};
use protocol::ClientId;
use server::{GridView, LogoutPolicy, ServerWorld, ShipSettings};
use voxel_grid::ChannelIndex;
use voxel_space::{
    BrickCoordinate, GridId, GridPose, LevelIndex, Orientation, VoxelCoordinate, WorldPosition,
};
use world_storage::PilotLogout;
use world_view::cast_ray;

mod seat;

use super::movement::{SharedMovement, locked};
use crate::aboard::{Extent, in_voxels};
use crate::content::CaveContent;
use crate::renaming::successor;
use crate::ships::{
    LOOK_REACH, MAXIMUM_BLOCKS, NEAR, PilotKeys, TICK_SECONDS, connected_blocks, pilot_force,
};

/// How long a joint is braked over before it is made rigid, when the player does not say (owner, 2026-11-24).
const DEFAULT_BRAKING_SECONDS: f64 = 1.0;
/// A distance in a command: a number of voxels that is not below zero, or `everywhere` (or `nowhere`) for none.
fn distance_word(word: &str) -> Option<f64> {
    match word {
        "everywhere" | "nowhere" => Some(f64::INFINITY),
        _ => word
            .parse::<f64>()
            .ok()
            .filter(|value| !value.is_nan() && *value >= 0.0),
    }
}

/// What the server's settings say of how far ships are simulated and kept.
fn describe(settings: &ShipSettings) -> String {
    let simulated = if settings.simulation_distance.is_infinite() {
        "everywhere".to_owned()
    } else {
        format!("within {} voxels of a player", settings.simulation_distance)
    };
    let kept = if settings.unload_distance.is_infinite() {
        "nowhere".to_owned()
    } else {
        format!("beyond {}", settings.unload_distance)
    };
    format!("ships are simulated {simulated}, and put in files {kept}")
}

/// `/ship distance`: shows, or changes, how far from every player a ship is simulated (and, if said, put in a file): the server's setting, from now on.
/// One distance changes the simulation distance, and the other with it only if it would be less. `usage` is how the command is typed.
fn distance(world: &mut ServerWorld, words: &[&str], usage: &str) -> Result<String, String> {
    let current = *world.ship_settings();
    let refused = || {
        Err(format!(
            "usage: {usage}; a distance is a number of voxels that is not below zero, or everywhere"
        ))
    };
    let (simulation, unload) = match words {
        [] => return Ok(describe(&current)),
        [one] => (distance_word(one), None),
        [one, other] => (distance_word(one), Some(distance_word(other))),
        _ => return refused(),
    };
    let Some(simulation) = simulation else {
        return refused();
    };
    let unload = match unload {
        Some(Some(unload)) => unload,
        Some(None) => return refused(),
        None => current.unload_distance.max(simulation),
    };
    match ShipSettings::new(simulation, unload) {
        Ok(settings) => {
            let settings = settings.with_logout_policy(current.logout_policy);
            world.set_ship_settings(settings);
            Ok(describe(&settings))
        }
        Err(error) => Err(error.to_string()),
    }
}

/// What `/ship` can be told.
fn ship_command() -> CommandSpec {
    let on_or_off = || Argument::choice("state", &["on", "off"]);
    CommandSpec::new(
        "ship",
        "makes ships of what you built, and pushes, holds, pilots and puts them away",
    )
    .class(CommandClass::Change)
    .subcommand(
        CommandSpec::new(
            "create",
            "makes a ship of the blocks you built that are joined to the one you look at; with all, of ground and all",
        )
        .argument(Argument::choice("what", &["all"]).optional()),
    )
    .subcommand(
        CommandSpec::new("push", "changes the ship's speed by this much, in voxels a second")
            .argument(Argument::number("x"))
            .argument(Argument::number("y"))
            .argument(Argument::number("z")),
    )
    .subcommand(
        CommandSpec::new("hold", "holds the ship where it is, or lets it go").argument(on_or_off()),
    )
    .subcommand(CommandSpec::new(
        "pilot",
        "flies the ship you are aboard with your keys, until you say so again or leave it",
    ))
    .subcommand(CommandSpec::new(
        "sit",
        "sits in the command seat you look at, or gets up",
    ))
    .subcommand(CommandSpec::new(
        "buckle",
        "holds you where you stand in the ship you are aboard",
    ))
    .subcommand(CommandSpec::new("unbuckle", "lets you go"))
    .subcommand(CommandSpec::new(
        "undock",
        "cuts apart the nearest docked pair of ports, so that the ship becomes two",
    ))
    .subcommand(
        CommandSpec::new(
            "vanish",
            "says whether the ship goes away with its pilot when they log out, and comes back with them",
        )
        .argument(on_or_off()),
    )
    .subcommand(
        CommandSpec::new(
            "distance",
            "says, or changes, how far from every player ships are simulated and put in files (voxels, or everywhere)",
        )
        .argument(Argument::rest("distances").optional())
        .shown_as(&["", "SIMULATE [UNLOAD]"]),
    )
}

/// What `/joint` can be told.
fn joint_command() -> CommandSpec {
    let seconds = || Argument::number("seconds").optional();
    CommandSpec::new(
        "joint",
        "locks, unlocks, stiffens, frees and parts cars that are coupled by their joints",
    )
    .class(CommandClass::Change)
    .subcommand(CommandSpec::new(
        "lock",
        "turns the nearest two coupled cars into line and makes them one ship",
    ))
    .subcommand(CommandSpec::new(
        "unlock",
        "takes the lock of the nearest cars away",
    ))
    .subcommand(
        CommandSpec::new(
            "mobilize",
            "lets a rigid joint turn again, after this many seconds (none)",
        )
        .argument(seconds()),
    )
    .subcommand(
        CommandSpec::new(
            "immobilize",
            "brakes the nearest joint over this many seconds (one) and makes it rigid",
        )
        .argument(seconds()),
    )
    .subcommand(CommandSpec::new(
        "decouple",
        "parts the nearest two coupled cars",
    ))
}

/// The `/ship` command, and the system that flies the ships that have pilots.
#[derive(Debug)]
pub struct ShipCommandsPlugin {
    ships: Arc<Ships>,
}

#[derive(Debug)]
struct Ships {
    presence: SharedPresence,
    movement: SharedMovement,
    /// Who pilots which ship.
    pilots: Mutex<BTreeMap<ClientId, GridId>>,
    /// Who of them sits in a command seat (they are in `pilots` too, and fly by the rules of the seat and not by the hover controls).
    seats: Mutex<BTreeMap<ClientId, seat::Seated>>,
    /// The numbers of the blocks the seat and the engines are, and of air.
    seat_block: u32,
    engine_block: u32,
    air: u32,
    block_channel: ChannelIndex,
    state_channel: ChannelIndex,
    orientation_channel: ChannelIndex,
    table: SharedBlockTable,
    /// How ships dock, shared with the plugin that moves them.
    docking: Docking,
    /// Which cars are coupled where, and the cars to be parted, shared with the plugin that moves them.
    joint_desk: JointDesk,
}

impl ShipCommandsPlugin {
    pub fn new(
        content: &CaveContent,
        table: &SharedBlockTable,
        players: SharedPresence,
        movement: SharedMovement,
        docking: Docking,
        joint_desk: JointDesk,
    ) -> Self {
        Self {
            ships: Arc::new(Ships {
                presence: players,
                movement,
                docking,
                joint_desk,
                pilots: Mutex::new(BTreeMap::new()),
                seats: Mutex::new(BTreeMap::new()),
                seat_block: content.registries()[0]
                    .1
                    .raw_id_of(&crate::content::dev_command_seat_id())
                    .expect("Cave has a command seat"),
                engine_block: content.registries()[0]
                    .1
                    .raw_id_of(&crate::content::dev_rocket_engine_id())
                    .expect("Cave has a rocket engine"),
                air: content.blocks.air,
                block_channel: content.block_channel(),
                state_channel: content.state_channel(),
                orientation_channel: content.orientation_channel(),
                table: table.clone(),
            }),
        }
    }
}

/// What scripts read of who pilots what.
fn declare_script_data(registrar: &mut Registrar<'_>, ships: &Arc<Ships>) {
    let record = Arc::clone(ships);
    registrar.script_attribute(
        ScriptAttribute::new(
            Subject::Player,
            "piloting",
            "the ship their keys fly, or None",
        ),
        move |reading, thing| {
            let Thing::Player(key) = thing else {
                unreachable!("declared for players");
            };
            let client = reading
                .client_of(key)
                .ok_or_else(|| "that player is not here".to_owned())?;
            Ok(record
                .pilots()
                .get(&client)
                .map_or(Datum::None, |&ship| Datum::Thing(Thing::Ship(ship))))
        },
    );
    let record = Arc::clone(ships);
    registrar.script_attribute(
        ScriptAttribute::new(
            Subject::Ship,
            "pilot",
            "the player whose keys fly it, or None",
        ),
        move |reading, thing| {
            let Thing::Ship(ship) = thing else {
                unreachable!("declared for ships");
            };
            let pilot = record
                .pilots()
                .iter()
                .find(|(_, piloted)| **piloted == ship)
                .and_then(|(&client, _)| reading.world().player_key(client));
            Ok(pilot.map_or(Datum::None, |key| Datum::Thing(Thing::Player(key))))
        },
    );
}

/// What a ship is called to a player: its number in the order ships were made.
fn number(ship: GridId) -> u64 {
    ship.get() - GridId::FIRST_ALLOCATED
}

/// The first block that is something bodies cannot pass through along the look of a player, within `reach` voxels, in the terrain of their level or in any ship of it (a planet too): the ray
/// is cast in each grid's own coordinates. `channels` are the block, state and orientation channels. What to tell the player if there is none.
pub(super) fn block_looked_at(
    world: &mut ServerWorld,
    presence: &Presence,
    client: ClientId,
    table: &Arc<BlockTable>,
    channels: [ChannelIndex; 3],
    reach: f64,
) -> Result<world_view::RayHit, &'static str> {
    let [block_channel, state_channel, orientation_channel] = channels;
    let Some((eyes, view)) = presence.view_in_the_world(world.data(), client) else {
        return Err("you have not joined yet");
    };
    let level = presence.level_of(world.data(), client);
    let nowhere = WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]);
    let direction = GridPose::new(nowhere, view).direction_to_world([0.0, 0.0, -1.0]);
    let collisions = BlockCollisions::new(
        Arc::clone(table),
        Some(crate::block_properties::passable(table)),
    );
    let solid = |world: &mut ServerWorld, grid: GridId, voxel: VoxelCoordinate| -> Option<bool> {
        let mut terrain = world.grid(grid).ok()?;
        let block = terrain.get(block_channel, voxel).ok()?;
        let state = terrain.get(state_channel, voxel).ok()?;
        let orientation = terrain.get(orientation_channel, voxel).ok()?;
        Some(collisions.of(block, state, orientation) != Collision::Empty)
    };
    let mut grids: Vec<(GridId, WorldPosition, [f64; 3])> =
        vec![(GridId::root(level), eyes, direction)];
    for (id, ship) in world.data().grids().iter() {
        if ship.level != level {
            continue;
        }
        if let Some(here) = ship.pose.world_to_local(eyes) {
            grids.push((id, here, ship.pose.direction_to_local(direction)));
        }
    }
    let mut nearest: Option<world_view::RayHit> = None;
    for (grid, start, direction) in grids {
        let hit = cast_ray(grid, start, direction, reach, |voxel| {
            solid(world, grid, voxel)
        });
        if let Some(hit) = hit
            && nearest.is_none_or(|best| hit.distance < best.distance)
        {
            nearest = Some(hit);
        }
    }
    nearest.ok_or("you are not looking at a block")
}

impl Plugin for ShipCommandsPlugin {
    fn id(&self) -> NamespacedId {
        "voxunami_cave:ships"
            .parse()
            .expect("constant identifier is valid")
    }

    fn depends_on(&self) -> Vec<NamespacedId> {
        [
            "player_presence:players",
            "voxunami_cave:movement",
            "engine:grid_bodies",
        ]
        .map(|id| id.parse().expect("constant identifier is valid"))
        .to_vec()
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        declare_script_data(registrar, &self.ships);

        let ships = Arc::clone(&self.ships);
        registrar.command(ship_command(), move |context, client, arguments| {
            let outcome = ships.command(context.world(), client, arguments);
            context.answer(client, outcome);
        });

        let ships = Arc::clone(&self.ships);
        registrar.command(joint_command(), move |context, client, arguments| {
            let outcome = ships.joint_command(context.world(), client, arguments);
            context.answer(client, outcome);
        });

        // The pilots' keys push their ships before the ships move, so that this tick's keys are in this tick's motion.
        let ships = Arc::clone(&self.ships);
        registrar.system(
            SystemSpec::new("voxunami_cave:pilots_fly_ships", Phase::Physics)
                .before("engine:grid_bodies_move"),
            move |context| {
                let world = context.world();
                ships.fly(world);
                ships.fly_seated(world);
            },
        );

        // A pilot who leaves stops piloting, and their ship may go with them. (After the players' own handler has taken the pilot out of the record
        // of who is where, so that the ship finds only the others who are aboard.)
        let ships = Arc::clone(&self.ships);
        registrar.declares_message::<crate::messages::FlightReadoutIs>();
        registrar.declares_message::<crate::messages::FlightNumbersAre>();
        registrar.on::<PlayerLeft>(
            HandlerSpec::new("voxunami_cave:a_player_who_leaves_stops_piloting")
                .after("player_presence:hide_players_who_leave"),
            move |event, context| {
                ships.seats().remove(&event.client);
                let piloted = ships.pilots().remove(&event.client);
                if let Some(ship) = piloted {
                    ships.pilot_left(context.world(), ship);
                }
            },
        );
    }
}

impl Ships {
    fn pilots(&self) -> MutexGuard<'_, BTreeMap<ClientId, GridId>> {
        self.pilots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn command(
        &self,
        world: &mut ServerWorld,
        client: ClientId,
        arguments: &Arguments<'_>,
    ) -> Result<String, String> {
        // (`/ship` does not run alone, so a call that got here went down to one of its subcommands.)
        let action = arguments.subcommand()[0];
        // A planet stays where it is and nobody flies it: what moves, holds or steers a ship is not for it.
        if matches!(action, "push" | "hold" | "pilot" | "vanish")
            && let Ok(ship) = self.target(world, &lock(&self.presence), client)
            && world
                .data()
                .grids()
                .get(ship)
                .is_some_and(|ship| ship.terrain.is_some())
        {
            return Err(format!(
                "ship {} is a planet: it stays where it is, and nobody flies it",
                number(ship)
            ));
        }
        match action {
            "create" => self.create(world, client, arguments.present(0)),
            "push" => {
                let change = [0, 1, 2].map(|axis| arguments.number(axis));
                self.push(world, client, change)
            }
            "distance" => distance(world, arguments.rest(0), arguments.usage()),
            "hold" => self.hold(world, client, arguments.word(0) == "on"),
            "pilot" => self.pilot(world, client),
            "sit" => self.sit(world, client),
            "buckle" => self.buckle(world, client),
            "unbuckle" => Ok(self.unbuckle(client)),
            "undock" => self.undock(world, client),
            "vanish" => {
                let wish = if arguments.word(0) == "on" {
                    PilotLogout::Vanish
                } else {
                    PilotLogout::Stay
                };
                self.vanish(world, client, wish)
            }
            other => unreachable!("/ship has no subcommand {other}"),
        }
    }

    /// Whether a voxel of a grid (the terrain of a level, or a ship, a planet too) is something a ship is made of: a block bodies cannot pass through.
    /// `None` where the world cannot say.
    fn solid(
        &self,
        world: &mut ServerWorld,
        grid: GridId,
        collisions: &BlockCollisions,
        voxel: VoxelCoordinate,
    ) -> Option<bool> {
        let mut terrain = world.grid(grid).ok()?;
        let block = terrain.get(self.block_channel, voxel).ok()?;
        let state = terrain.get(self.state_channel, voxel).ok()?;
        let orientation = terrain.get(self.orientation_channel, voxel).ok()?;
        Some(collisions.of(block, state, orientation) != Collision::Empty)
    }

    /// Whether the block at a voxel of a grid is not what its terrain made there: someone built it (every block of a ship that has none is).
    fn built(&self, world: &mut ServerWorld, grid: GridId, voxel: VoxelCoordinate) -> bool {
        let Ok(mut terrain) = world.grid(grid) else {
            return false;
        };
        match (
            terrain.get(self.block_channel, voxel),
            terrain.generated(self.block_channel, voxel),
        ) {
            (Ok(now), Ok(made)) => now != made,
            _ => false,
        }
    }

    /// `/ship create`: the blocks joined to the one the player looks at, in the terrain of the level or in a ship (a planet too), that they built (or any, with
    /// `all`), become a ship where they are.
    fn create(
        &self,
        world: &mut ServerWorld,
        client: ClientId,
        everything: bool,
    ) -> Result<String, String> {
        let hit = {
            let presence = lock(&self.presence);
            block_looked_at(
                world,
                &presence,
                client,
                &self.table.current(),
                [
                    self.block_channel,
                    self.state_channel,
                    self.orientation_channel,
                ],
                LOOK_REACH,
            )
        };
        let hit = match hit {
            Ok(hit) => hit,
            Err(problem) => return Err(problem.to_owned()),
        };
        let grid = hit.grid;
        let table = self.table.current();
        let collisions = BlockCollisions::new(
            Arc::clone(&table),
            Some(crate::block_properties::passable(&table)),
        );
        let blocks = connected_blocks(hit.voxel, MAXIMUM_BLOCKS, |voxel| {
            self.solid(world, grid, &collisions, voxel) == Some(true)
                && (everything || self.built(world, grid, voxel))
        });
        let Some(blocks) = blocks else {
            return Err(format!(
                "more than {MAXIMUM_BLOCKS} blocks are joined to that one{}",
                if everything {
                    ""
                } else {
                    " (counting only what has been built)"
                }
            ));
        };
        if blocks.is_empty() {
            return Err(
                "that was not built by anyone; /ship create all takes what is there, ground and all"
                    .to_owned(),
            );
        }
        match world.detach_blocks(grid, &blocks) {
            Ok(ship) => Ok(format!(
                "made ship {} of {} blocks (it falls unless you /ship hold on)",
                number(ship),
                blocks.len()
            )),
            Err(error) => Err(format!("could not make a ship: {error}")),
        }
    }

    /// The ship a command is about: the one the player is aboard, else the nearest to them within [`NEAR`].
    fn target(
        &self,
        world: &ServerWorld,
        presence: &Presence,
        client: ClientId,
    ) -> Result<GridId, String> {
        if let Some(frame) = presence.frame_of(world.data(), client)
            && frame.root_level().is_none()
        {
            return Ok(frame);
        }
        let Some((eyes, _)) = presence.view_in_the_world(world.data(), client) else {
            return Err("you have not joined yet".to_owned());
        };
        let level = presence.level_of(world.data(), client);
        let mut nearest: Option<(f64, GridId)> = None;
        for (id, ship) in world.data().grids().iter() {
            let (Some(extent), Some(here)) = (Extent::of(ship), ship.pose.world_to_local(eyes))
            else {
                continue;
            };
            let distance = extent.distance_to(in_voxels(here));
            if ship.level == level
                && distance <= NEAR
                && nearest.is_none_or(|(best, _)| distance < best)
            {
                nearest = Some((distance, id));
            }
        }
        nearest
            .map(|(_, id)| id)
            .ok_or_else(|| "no ship is near; /ship create makes one of what you look at".to_owned())
    }

    /// `/ship push`: changes the ship's speed by this much, with a force for one tick.
    fn push(
        &self,
        world: &mut ServerWorld,
        client: ClientId,
        change: [f64; 3],
    ) -> Result<String, String> {
        let ship = self.target(world, &lock(&self.presence), client)?;
        let Some(moving) = world.data().grids().get(ship) else {
            return Err("that ship is gone".to_owned());
        };
        if moving.held {
            return Err(format!(
                "ship {} is held; /ship hold off lets it go",
                number(ship)
            ));
        }
        let mass = moving.mass;
        if mass <= 0.0 {
            return Err(format!(
                "ship {} has no weight yet; try again in a moment",
                number(ship)
            ));
        }
        let force = change.map(|speed| mass * speed / TICK_SECONDS);
        match world.apply_grid_force(ship, force, None) {
            Ok(()) => Ok(format!("pushed ship {}", number(ship))),
            Err(_) => Err("that ship is gone".to_owned()),
        }
    }

    /// `/ship hold`: the ship stays where it is (on) or is let go to fall and fly (off).
    fn hold(
        &self,
        world: &mut ServerWorld,
        client: ClientId,
        held: bool,
    ) -> Result<String, String> {
        let ship = self.target(world, &lock(&self.presence), client)?;
        match world.set_grid_held(ship, held) {
            Ok(()) if held => Ok(format!("ship {} is held", number(ship))),
            Ok(()) => Ok(format!("ship {} is let go", number(ship))),
            Err(_) => Err("that ship is gone".to_owned()),
        }
    }

    /// `/joint lock|unlock|decouple`, each about the coupling or the lock nearest to the player's eyes (within [`NEAR`], in their level; the nearest of the *pivots*, not of the ships: a
    /// ship is as near as its bricks are, thirty-two voxels at a time, and two couplings of a chain of cars are often in the bricks of one).
    fn joint_command(
        &self,
        world: &mut ServerWorld,
        client: ClientId,
        arguments: &Arguments<'_>,
    ) -> Result<String, String> {
        // (`/joint` does not run alone, so a call that got here went down to one of its subcommands.)
        let action = arguments.subcommand()[0];
        // A time is for `immobilize` (to brake over; one second if none is said) and `mobilize` (to wait before the joint is let go; none if none is said), the two that take one:
        // a number that is not below zero.
        let seconds = if matches!(action, "immobilize" | "mobilize") && arguments.present(0) {
            let seconds = arguments.number(0);
            if seconds < 0.0 {
                return Err(format!(
                    "usage: {}; SECONDS is not below zero",
                    arguments.usage()
                ));
            }
            seconds
        } else if action == "mobilize" {
            0.0
        } else {
            DEFAULT_BRAKING_SECONDS
        };
        let (level, eyes) = {
            let presence = lock(&self.presence);
            let Some((eyes, _)) = presence.view_in_the_world(world.data(), client) else {
                return Err("you have not joined yet".to_owned());
            };
            (presence.level_of(world.data(), client), eyes)
        };
        match action {
            "decouple" => self.decouple_nearest(level, eyes),
            "lock" => self.lock_nearest(world, level, eyes),
            "mobilize" => self.mobilize_nearest(world, level, eyes, seconds),
            "immobilize" => self.immobilize_nearest(world, level, eyes, seconds),
            _ => self.unlock_nearest(world, level, eyes),
        }
    }

    /// The coupling whose pivot is nearest to a place, within [`NEAR`], and how far it is.
    fn nearest_coupling(
        &self,
        level: LevelIndex,
        eyes: WorldPosition,
    ) -> Option<(f64, (GridId, GridId))> {
        self.joint_desk
            .couplings_within(level, eyes, NEAR)
            .into_iter()
            .next()
    }

    /// `/joint decouple`: the coupling nearest the player is let go of: the two cars are parted, and are not drawn together or coupled again until they have been farther apart than
    /// their ends pull (and then are, if they are brought back). Nothing else is done to them. (A lock that was wanted of the pair is not wanted any more.)
    fn decouple_nearest(&self, level: LevelIndex, eyes: WorldPosition) -> Result<String, String> {
        let Some((_, (first, second))) = self.nearest_coupling(level, eyes) else {
            return Err(format!("nothing is coupled within {NEAR} voxels of you"));
        };
        self.joint_desk.decouple((first, second));
        Ok(format!(
            "decoupled ships {} and {}",
            number(first),
            number(second)
        ))
    }

    /// `/joint lock`: the coupling nearest the player is to be locked: its two cars are turned into line, if they are not, and made one ship. It is asked of the plugin that couples, which
    /// does it as soon as it can and tries again until it has, or the pair is parted or the lock is taken back (`/joint unlock`).
    fn lock_nearest(
        &self,
        world: &ServerWorld,
        level: LevelIndex,
        eyes: WorldPosition,
    ) -> Result<String, String> {
        let Some((_, (first, second))) = self.nearest_coupling(level, eyes) else {
            return Err(format!("nothing is coupled within {NEAR} voxels of you"));
        };
        // (A lock turns the cars into line, and a joint that is rigid, or is being made so, is held at the turn it has: mobilize first.)
        if world.immobilized_ships().contains(&(first, second))
            || self.joint_desk.is_braking((first, second))
        {
            return Err(format!(
                "ships {} and {} are immobilized: mobilize them first",
                number(first),
                number(second)
            ));
        }
        if self.joint_desk.is_lock_wanted((first, second)) {
            return Ok(format!(
                "ships {} and {} are already being locked",
                number(first),
                number(second)
            ));
        }
        self.joint_desk.lock((first, second));
        Ok(format!(
            "locking ships {} and {}",
            number(first),
            number(second)
        ))
    }

    /// `/joint immobilize [SECONDS]`: the coupling nearest the player is made rigid at the turn its cars have, after the swing has been braked over this many seconds (none: at
    /// once; one if the player says nothing), and is held so until `/joint mobilize` (or `/joint decouple`, which parts it). A lock that was asked of it is taken back. A locked pair of
    /// joint ends is rigid already, and is said to be.
    fn immobilize_nearest(
        &self,
        world: &ServerWorld,
        level: LevelIndex,
        eyes: WorldPosition,
        seconds: f64,
    ) -> Result<String, String> {
        let coupling = self.nearest_coupling(level, eyes);
        if let Some((distance, ship, _)) = self.nearest_locked_pair(world, level, eyes)
            && coupling.is_none_or(|(coupled, _)| distance < coupled)
        {
            return Ok(format!(
                "ship {} is locked there, which is rigid already; /joint unlock lets it turn",
                number(ship)
            ));
        }
        let Some((_, (first, second))) = coupling else {
            return Err(format!("nothing is coupled within {NEAR} voxels of you"));
        };
        if world.immobilized_ships().contains(&(first, second)) {
            // (A wait to let it go is taken back: asked to be immobile, it stays so.)
            if self.joint_desk.is_mobilizing((first, second)) {
                self.joint_desk.end_mobilization((first, second));
                return Ok(format!(
                    "ships {} and {} are already immobilized, and stay so",
                    number(first),
                    number(second)
                ));
            }
            return Ok(format!(
                "ships {} and {} are already immobilized",
                number(first),
                number(second)
            ));
        }
        let had_a_lock = self.joint_desk.is_lock_wanted((first, second));
        self.joint_desk.immobilize((first, second), seconds);
        let mut reply = if seconds == 0.0 {
            format!("immobilized ships {} and {}", number(first), number(second))
        } else {
            format!(
                "immobilizing ships {} and {} over {seconds} second{}",
                number(first),
                number(second),
                if seconds == 1.0 { "" } else { "s" }
            )
        };
        if had_a_lock {
            reply.push_str(", and the lock that was asked of them is taken back");
        }
        Ok(reply)
    }

    /// `/joint mobilize`: the coupling nearest the player that is rigid, being braked to be so, or has a lock asked of it is let turn again as a ball (what was asked of it and has
    /// not been done is taken back).
    fn mobilize_nearest(
        &self,
        world: &ServerWorld,
        level: LevelIndex,
        eyes: WorldPosition,
        seconds: f64,
    ) -> Result<String, String> {
        let found = self
            .joint_desk
            .couplings_within(level, eyes, NEAR)
            .into_iter()
            .find(|(_, pair)| {
                world.immobilized_ships().contains(pair)
                    || self.joint_desk.is_braking(*pair)
                    || self.joint_desk.is_lock_wanted(*pair)
            });
        let Some((_, pair)) = found else {
            return Err(match self.nearest_locked_pair(world, level, eyes) {
                Some((_, ship, _)) => format!(
                    "ship {} is locked there: /joint unlock lets it turn",
                    number(ship)
                ),
                None => format!("nothing is immobilized within {NEAR} voxels of you"),
            });
        };
        let (first, second) = pair;
        let (was_rigid, was_braking, had_a_lock) = (
            world.immobilized_ships().contains(&pair),
            self.joint_desk.is_braking(pair),
            self.joint_desk.is_lock_wanted(pair),
        );
        self.joint_desk.mobilize(pair, seconds);
        let (first, second) = (number(first), number(second));
        Ok(if was_rigid && seconds > 0.0 {
            format!(
                "mobilizing ships {first} and {second} in {seconds} second{}",
                if seconds == 1.0 { "" } else { "s" }
            )
        } else if was_rigid {
            format!("mobilized ships {first} and {second}")
        } else if was_braking {
            format!("ships {first} and {second} are not to be immobilized any more")
        } else {
            debug_assert!(had_a_lock);
            format!("ships {first} and {second} are not to be locked any more")
        })
    }

    /// `/joint unlock`: the lock nearest the player is undone: a locked pair of joint ends of a ship, which is cut into the two cars at them (and at every other pair between the same
    /// two), or a lock that is wanted of two coupled cars and has not been made, which is taken back. Cars that are unlocked are not set apart: their ends are together, and they are coupled.
    fn unlock_nearest(
        &self,
        world: &mut ServerWorld,
        level: LevelIndex,
        eyes: WorldPosition,
    ) -> Result<String, String> {
        let wanted = self
            .joint_desk
            .couplings_within(level, eyes, NEAR)
            .into_iter()
            .find(|(_, pair)| self.joint_desk.is_lock_wanted(*pair));
        let locked = self.nearest_locked_pair(world, level, eyes);
        match (wanted, locked) {
            (Some((wanted, (first, second))), locked)
                if locked.as_ref().is_none_or(|(locked, ..)| wanted <= *locked) =>
            {
                self.joint_desk.cancel_lock((first, second));
                Ok(format!(
                    "ships {} and {} are not to be locked any more",
                    number(first),
                    number(second)
                ))
            }
            (_, Some((_, ship, pair))) => match self.docking.unlock(world, ship, pair) {
                // (A planet keeps its number: the car that was cut out of its ground is the other.)
                Ok([first, second]) if first == ship || second == ship => Ok(format!(
                    "unlocked ship {}: ship {} is cut out of it, and is coupled to it",
                    number(ship),
                    number(if first == ship { second } else { first })
                )),
                Ok([first, second]) => Ok(format!(
                    "unlocked ship {} into ships {} and {}",
                    number(ship),
                    number(first),
                    number(second)
                )),
                Err(UndockError::Welded) => Err(format!(
                    "ship {} is welded there: solid blocks join the two cars besides their joint ends, and breaking them lets the cars come apart",
                    number(ship)
                )),
                Err(error) => Err(format!("could not unlock ship {}: {error}", number(ship))),
            },
            _ => Err(format!("nothing is locked within {NEAR} voxels of you")),
        }
    }

    /// The locked pair of joint ends, of any ship in a level, whose middle is nearest to a place, within [`NEAR`]: how far, the ship and the pair.
    fn nearest_locked_pair(
        &self,
        world: &ServerWorld,
        level: LevelIndex,
        eyes: WorldPosition,
    ) -> Option<(f64, GridId, DockedPair)> {
        let mut nearest: Option<(f64, GridId, DockedPair)> = None;
        for (id, ship) in world.data().grids().iter() {
            if ship.level != level {
                continue;
            }
            let (Some(extent), Some(here)) = (Extent::of(ship), ship.pose.world_to_local(eyes))
            else {
                continue;
            };
            if extent.distance_to(in_voxels(here)) > NEAR {
                continue;
            }
            for pair in self.docking.locked_pairs(ship) {
                let Some(place) = ship.pose.local_to_world(WorldPosition::new(
                    BrickCoordinate::ORIGIN,
                    pair.first.local_centre(),
                )) else {
                    continue;
                };
                let distance = place
                    .relative_to(eyes)
                    .iter()
                    .map(|component| component * component)
                    .sum::<f64>()
                    .sqrt();
                if distance <= NEAR && nearest.is_none_or(|(best, ..)| distance < best) {
                    nearest = Some((distance, id, pair));
                }
            }
        }
        nearest
    }

    /// `/ship undock`: the docked pair of ports nearest to the player, on the ship they are aboard or the one nearest, is cut apart: the ship becomes
    /// two ships that move apart, and do not pull on each other until they are out of range. Refused if something besides the ports joins the two
    /// sides (a weld).
    fn undock(&self, world: &mut ServerWorld, client: ClientId) -> Result<String, String> {
        let (ship, eyes) = {
            let presence = lock(&self.presence);
            let ship = self.target(world, &presence, client)?;
            let Some((eyes, _)) = presence.view_in_the_world(world.data(), client) else {
                return Err("you have not joined yet".to_owned());
            };
            (ship, eyes)
        };
        let Some(moving) = world.data().grids().get(ship) else {
            return Err("that ship is gone".to_owned());
        };
        // The pair whose ports are nearest to the player's eyes.
        let nearest = self
            .docking
            .docked_pairs(moving)
            .into_iter()
            .filter_map(|pair| {
                let centre = pair.first.local_centre().map(|component| component);
                let place = moving
                    .pose
                    .local_to_world(WorldPosition::new(BrickCoordinate::ORIGIN, centre))?;
                let arm = place.relative_to(eyes);
                let distance = arm
                    .iter()
                    .map(|component| component * component)
                    .sum::<f64>();
                Some((distance, pair))
            })
            .min_by(|(first, _), (second, _)| first.total_cmp(second));
        let Some((_, pair)) = nearest else {
            return Err(format!("ship {} has no ships docked to it", number(ship)));
        };
        match self.docking.undock(world, ship, pair) {
            Ok([first, second]) => Ok(format!(
                "ship {} came apart into ships {} and {}",
                number(ship),
                number(first),
                number(second)
            )),
            Err(UndockError::Welded) => Err(format!(
                "ship {} is welded there: solid blocks join the two sides besides the docking ports, and breaking them lets the ships come apart",
                number(ship)
            )),
            Err(error) => Err(format!("could not undock ship {}: {error}", number(ship))),
        }
    }

    /// `/ship vanish`: whether the ship goes away with its pilot when they log out, and is where it was when they come back. (Until there is a
    /// command chair, which will say this, this is how a ship is told.)
    fn vanish(
        &self,
        world: &mut ServerWorld,
        client: ClientId,
        wish: PilotLogout,
    ) -> Result<String, String> {
        let ship = self.target(world, &lock(&self.presence), client)?;
        if world.set_grid_on_pilot_logout(ship, wish).is_err() {
            return Err("that ship is gone".to_owned());
        }
        Ok(match wish {
            PilotLogout::Vanish => format!(
                "ship {} will go away with its pilot when they log out, and be where it was when they come back",
                number(ship)
            ),
            PilotLogout::Stay => format!(
                "ship {} will stay where it is when its pilot logs out",
                number(ship)
            ),
        })
    }

    /// The pilot of a ship has left (and is out of the record of who is where). The ship goes with them if the host says ships do, or leaves it
    /// to the ship and the ship says it does. If someone else is aboard, who would lose their floor, it stays, held, for the pilot to find.
    fn pilot_left(&self, world: &mut ServerWorld, ship: GridId) {
        let Some(moving) = world.data().grids().get(ship) else {
            return;
        };
        let (wish, linear, angular) = (
            moving.on_pilot_logout,
            moving.linear_velocity,
            moving.angular_velocity,
        );
        let goes = match world.ship_settings().logout_policy {
            LogoutPolicy::Chair => wish == PilotLogout::Vanish,
            LogoutPolicy::AlwaysStay => false,
            LogoutPolicy::AlwaysVanish => true,
        };
        if !goes {
            return;
        }
        let someone_else_is_aboard = {
            let presence = lock(&self.presence);
            presence
                .players(world.data())
                .into_iter()
                .any(|(client, ..)| presence.frame_of(world.data(), client) == Some(ship))
        };
        if someone_else_is_aboard {
            let _ = world.set_grid_held(ship, true);
            return;
        }
        // It stops, and waits in its file for whoever is aboard it (the pilot, whose place in it is kept). If it cannot be put in a file
        // (the world has nowhere to keep it, or the disk fails) it stays, as a ship that does not vanish does.
        let _ = world.set_grid_velocity(ship, [0.0; 3], [0.0; 3]);
        if world.park_ship(ship, true).is_err() {
            let _ = world.set_grid_velocity(ship, linear, angular);
        }
    }

    /// A ship that was cut apart, made one with another or given a new id is gone, and its pilot has the part (or the whole) that they are aboard (see [`crate::renaming`]);
    /// and so does a pilot's seat in it, at the voxel the seat is now (`fly_seated` stands them up if the seat is not there).
    pub(super) fn follow_ships_that_were_replaced(
        world: &ServerWorld,
        presence: &Presence,
        pilots: &mut BTreeMap<ClientId, GridId>,
        seats: &mut BTreeMap<ClientId, seat::Seated>,
    ) {
        let grids = world.data().grids();
        // (What they are aboard is a ship that is not a planet: nobody flies a planet, and a ship that was written into one is not a ship to follow.)
        let aboard = |client: &ClientId, old: GridId| {
            let frame = presence.frame_of(world.data(), *client)?;
            let (new, transform) = successor(grids, old, Some(frame))?;
            (new == frame && grids.get(new).is_some_and(|ship| ship.terrain.is_none()))
                .then_some((new, transform))
        };
        for (client, ship) in pilots.iter_mut() {
            if let Some((new, _)) = aboard(client, *ship) {
                *ship = new;
            }
        }
        for (client, seated) in seats.iter_mut() {
            if let Some((new, transform)) = aboard(client, seated.ship()) {
                seated.follow(new, transform);
            }
        }
    }

    /// `/ship buckle`: the player is held where they stand in the ship they are aboard, as they are turned, until `/ship unbuckle`; the ship carries them however it
    /// goes, and they can still look about, sit, and pilot.
    fn buckle(&self, world: &mut ServerWorld, client: ClientId) -> Result<String, String> {
        let presence = lock(&self.presence);
        let Some(ship) = presence
            .frame_of(world.data(), client)
            .filter(|frame| frame.root_level().is_none())
        else {
            return Err("stand on a ship to buckle to it".to_owned());
        };
        if world
            .data()
            .grids()
            .get(ship)
            .is_some_and(|ship| ship.terrain.is_some())
        {
            return Err(format!(
                "ship {} is a planet: there is nothing to be carried by",
                number(ship)
            ));
        }
        let mut movement = locked(&self.movement);
        if movement.buckled_to(client) == Some(ship) {
            return Ok(format!("you are buckled to ship {} already", number(ship)));
        }
        if !movement.buckle(client, ship) {
            return Err("you have no body to buckle".to_owned());
        }
        Ok(format!(
            "you are buckled to ship {}: it carries you however it goes and turns, and you do not move in it; /ship unbuckle lets you go",
            number(ship)
        ))
    }

    /// `/ship unbuckle`: the player is let go and stands in the ship, with gravity, as they did.
    fn unbuckle(&self, client: ClientId) -> String {
        match locked(&self.movement).unbuckle(client) {
            Some(ship) => format!("you are let go of ship {}", number(ship)),
            None => "you are not buckled".to_owned(),
        }
    }

    /// `/ship pilot`: the player's keys fly the ship they are aboard, until they say so again, leave it, or leave.
    fn pilot(&self, world: &mut ServerWorld, client: ClientId) -> Result<String, String> {
        let presence = lock(&self.presence);
        let mut pilots = self.pilots();
        let mut seats = self.seats();
        Self::follow_ships_that_were_replaced(world, &presence, &mut pilots, &mut seats);
        if seats.contains_key(&client) {
            return Err(
                "you are sitting in a command seat, not on the hover controls: /ship sit gets you up"
                    .to_owned(),
            );
        }
        if let Some(ship) = pilots.remove(&client) {
            locked(&self.movement).set_piloting(client, false);
            return Ok(format!(
                "you let go of the controls of ship {}",
                number(ship)
            ));
        }
        let Some(ship) = presence
            .frame_of(world.data(), client)
            .filter(|frame| frame.root_level().is_none())
        else {
            return Err("stand on a ship to pilot it".to_owned());
        };
        if pilots.values().any(|piloted| *piloted == ship) {
            return Err(format!("someone else is piloting ship {}", number(ship)));
        }
        pilots.insert(client, ship);
        locked(&self.movement).set_piloting(client, true);
        Ok(format!(
            "you pilot ship {}: W A S D fly it the way you look, space and shift go up and down, control goes faster; /ship pilot again lets go",
            number(ship)
        ))
    }

    /// Each tick: every pilot's keys push the ship. A pilot who is no longer aboard it, or whose ship is gone, stops piloting.
    fn fly(&self, world: &mut ServerWorld) {
        let presence = lock(&self.presence);
        let mut pilots = self.pilots();
        if pilots.is_empty() {
            return;
        }
        let mut seats = self.seats();
        let mut movement = locked(&self.movement);
        Self::follow_ships_that_were_replaced(world, &presence, &mut pilots, &mut seats);
        let mut finished = Vec::new();
        for (&client, &ship) in pilots.iter() {
            // (A pilot in a command seat flies by the seat: `fly_seated`.)
            if seats.contains_key(&client) {
                continue;
            }
            let aboard = presence.frame_of(world.data(), client) == Some(ship);
            let (Some(moving), true) = (world.data().grids().get(ship), aboard) else {
                finished.push(client);
                continue;
            };
            let (Some(request), Some((_, pose, orientation))) = (
                movement.request_of(client),
                presence.local_pose_of(world.data(), client),
            ) else {
                finished.push(client);
                continue;
            };
            // The way they look is what their keys say now, in the turn of the room they are in (the record of their view is a tick behind).
            let view = moving
                .pose
                .orientation
                .compose(pose.frame_rotation_of(orientation))
                .compose(Orientation::from_yaw_pitch(
                    request.input.yaw,
                    request.pitch,
                ));
            let (mass, velocity, level) = (moving.mass, moving.linear_velocity, moving.level);
            let centre = moving
                .pose
                .local_to_world(WorldPosition::new(
                    BrickCoordinate::ORIGIN,
                    moving.centre_of_mass,
                ))
                .unwrap_or(moving.pose.position);
            let gravity = world.gravity_at(level, centre);
            let keys = PilotKeys {
                forward: request.input.forward,
                strafe: request.input.strafe,
                vertical: request.input.vertical,
                sprint: request.input.sprint,
            };
            let force = pilot_force(mass, gravity, velocity, keys, view);
            let _ = world.apply_grid_force(ship, force, None);
        }
        for client in finished {
            pilots.remove(&client);
            movement.set_piloting(client, false);
        }
    }
}
