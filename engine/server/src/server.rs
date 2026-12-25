use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use content_registry::IdentifierRegistry;
use identity::ChallengeSource;
use namespaced_id::NamespacedId;
use protocol::{
    ClientId, ClientMessage, GeneratorAssignment, PROTOCOL_VERSION, PlayerKey, RegistryAdditions,
    ServerMessage, Speaker, Tick, Welcome,
};
use region_octree::BrickCube;
use transport::{Connection, ConnectionClosed, Listener};
use voxel_grid::Grid;
use voxel_space::{BrickBox, BrickCoordinate, GridId, LevelIndex};
use world_storage::{MemoryShipFiles, SaveError, ShipFiles, ShipLoadError, WorldData, WorldSave};

use crate::config::ServerConfig;
use crate::game_logic::GameLogic;
use crate::grid_replication::{self, EditedBrick, KnownGrids};
use crate::interest::{Watch, newly_covered};
use crate::nicknames::unique_nickname;
use crate::packs::{PackTransfers, ServedPack};
use crate::planet_materials::{ToldMaterials, materials_met, planet_materials_near};
use crate::replication::{KnownEntities, ViewCache, entity_messages};
use crate::server_world::{Audience, ChatLine, OutgoingGameMessage, ServerWorld, WarpHolder};
use crate::ship_settings::ShipSettings;
use crate::structure_change::StructureChange;

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("the world cannot be described to clients: {0}")]
    CannotDescribeWorld(#[from] SaveError),
}

/// Why a client is no longer connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    /// The client said goodbye.
    Goodbye,
    /// The connection closed without a goodbye.
    ConnectionClosed,
    /// The server disconnected the client for breaking the protocol, with the reason it was told.
    Refused(String),
    /// The game sent the client away, with the reason it was told.
    SentAway(String),
}

/// What one tick changed about who is connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepReport {
    pub tick: Tick,
    pub joined: Vec<ClientId>,
    /// Every connection that ended, including ones that never finished saying hello.
    pub left: Vec<(ClientId, LeaveReason)>,
    /// The splits, merges, docks and detaches that were done since the end of the tick before, in order (see [`StructureChange`]).
    pub structure_changes: Vec<StructureChange>,
}

#[derive(Debug)]
enum Phase {
    AwaitingHello {
        ticks_waited: u32,
    },
    /// The client has said who it is, and has been challenged to prove it.
    AwaitingProof {
        ticks_waited: u32,
        key: PlayerKey,
        challenge: [u8; 32],
        /// What the player asked to be called, before the server has made a nickname of it.
        asked_nickname: String,
    },
    Joined {
        /// Chat is limited by when a player may next speak (the theoretical arrival time of a leaky bucket), in ticks.
        chat_arrival: u64,
        /// What the client has been told it watches.
        watched: Option<Watch>,
        /// The latest it asked for, not yet answered. (Boxed: it is mostly none, and a region is two coordinates of 128 bits each, which would make this variant
        /// much larger than the others.)
        requested: Option<Box<Watch>>,
        /// The entities it has been told of, and as what.
        known_entities: KnownEntities,
        /// The ships it has been told of.
        known_grids: KnownGrids,
        /// The packs it has asked for and is being sent.
        pack_transfers: PackTransfers,
        /// What it has been told of materials (it is told each thing once).
        told_materials: ToldMaterials,
    },
}

/// Where a session is, without what it carries.
#[derive(Clone, Copy)]
enum Stage {
    Hello,
    Proof,
    Joined,
}

#[derive(Debug)]
struct Session {
    connection: Box<dyn Connection>,
    phase: Phase,
}

/// The authoritative server: it owns the world, runs the game's ticks, and sends each client the
/// part of the world it watches.
///
/// A tick, in order: new connections are accepted; each client's messages are handled (clients in id
/// order, each client's messages in the order sent); the game's [`GameLogic::tick`] runs; then every
/// joined client is sent, in this order, the change of its watched region, the edits inside it, the
/// game messages meant for it, and `TickCompleted`. All of it is a pure function of the incoming
/// messages and the game logic, so a recording of what a client received can stand in for the
/// server.
///
/// Call [`Server::step`] at the game's tick rate. The server itself never looks at the clock.
#[derive(Debug)]
pub struct Server {
    config: ServerConfig,
    world: ServerWorld,
    logic: Box<dyn GameLogic>,
    listener: Box<dyn Listener>,
    world_description: Vec<u8>,
    sessions: BTreeMap<ClientId, Session>,
    next_client_id: u32,
    /// What clients are told of each entity, kept until it changes.
    entity_views: ViewCache,
    /// Where the challenges players prove their identity against come from.
    challenges: ChallengeSource,
    /// The identifiers in each registry, in order of their numbers, as a client that joins now is told them (`world_description` has them).
    described_tables: BTreeMap<NamespacedId, Vec<NamespacedId>>,
    /// The same as the clients that are playing were last told them: what the next replacement of the package appends is the difference.
    told_tables: BTreeMap<NamespacedId, Vec<NamespacedId>>,
    /// Whether the package was replaced since the last tick: the clients that were playing are told at the start of the next one.
    package_replaced: bool,
    /// The list of packs, and whether it is the whole of what the server runs, as the clients that are playing were last told: told again when it is not this.
    told_packs: (Vec<protocol::PackListing>, bool),
    /// The sky date at the end of the last tick, as the clients were told it: it goes a tick a tick, and a client is told when it does not (`SkyDateSet`). What a
    /// client that joins is welcomed with.
    sky_date_told: i64,
    /// The rate of time as the clients were told it: the sky date goes on by it a tick, and a client is told when it changes (`TimeRateSet`).
    rate_told: u64,
    /// What held the rate of time back as the players were told (`say_what_holds_the_warp`).
    holder_told: Option<WarpHolder>,
}

/// The list of packs the config has and whether it is the whole of what the server runs, as clients are told them.
fn told_packs_of(config: &ServerConfig) -> (Vec<protocol::PackListing>, bool) {
    (
        config
            .packs
            .iter()
            .map(|pack| pack.listing().clone())
            .collect(),
        config.packs_whole,
    )
}

/// Why a package was not replaced (see [`Server::replace_package`]).
#[derive(Debug, thiserror::Error)]
pub enum PackageReplacementError {
    #[error("the registry {registry} was not one that clients were told of, and cannot start now")]
    NewRegistry { registry: NamespacedId },
    #[error("the registry {registry} had {was} entries and has {now}: a registry only grows")]
    Shortened {
        registry: NamespacedId,
        was: usize,
        now: usize,
    },
    #[error(
        "the registry {registry} has {now} at number {number}, where it had {was}: an entry keeps its number"
    )]
    Renumbered {
        registry: NamespacedId,
        number: usize,
        was: NamespacedId,
        now: NamespacedId,
    },
    #[error("the world cannot be described to clients: {0}")]
    CannotDescribeWorld(#[from] SaveError),
}

impl Server {
    /// `registries` supplies the content tables clients are told, as `WorldData::save` takes them.
    pub fn new(
        config: ServerConfig,
        world: WorldData,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
        logic: Box<dyn GameLogic>,
        listener: Box<dyn Listener>,
    ) -> Result<Self, ServerError> {
        let mut world = world;
        // (What the plugins keep of the ships that a save writes the files of goes with the world, whoever saves it.)
        if let Some(maker) = logic.far_file_maker() {
            world.set_far_file_maker(maker);
        }
        let world_description = world.describe(registries)?;
        let described_tables = world.registry_tables(registries);
        let challenges = config
            .challenge_seed
            .map_or_else(ChallengeSource::random, ChallengeSource::counter);
        let format = world.ship_format(registries)?;
        let mut world = ServerWorld::new(world, logic.entity_catalog());
        world.set_gravity_settings(config.gravity);
        for (level, base) in &config.level_gravity {
            if let Some(index) = world.level_index(level) {
                world.set_level_gravity(index, *base);
            }
        }
        world.set_ship_settings(config.ships);
        world.set_rail_settings(config.rails);
        world.set_max_time_rate(config.max_time_rate);
        // (A server keeps the files of its ships in memory until it is told where; see `Server::with_ship_files`.)
        world.set_ship_storage(format, Box::new(MemoryShipFiles::new()));
        let told_packs = told_packs_of(&config);
        let sky_date_told = world.data().sky_date();
        Ok(Self {
            config,
            world,
            logic,
            listener,
            world_description,
            sessions: BTreeMap::new(),
            next_client_id: 1,
            entity_views: ViewCache::default(),
            challenges,
            told_tables: described_tables.clone(),
            described_tables,
            package_replaced: false,
            told_packs,
            sky_date_told,
            rate_told: 1,
            holder_told: None,
        })
    }

    /// Replaces the package of the game while the world runs: from the next tick on, a client that joins is welcomed with `package` and with the registries as
    /// they are in `registries`, and a client that was playing is told by a [`ServerMessage::PackageReplaced`] that is the first message it is sent in that tick
    /// (`docs/specs/package-replacement-spec.md`). Call it between ticks, never during one. The registries only grow: an entry keeps its number, and a registry that
    /// clients were not told of cannot start. A replacement that breaks that is refused and changes nothing. Several replacements before one tick are one message,
    /// with every entry appended and the last package.
    ///
    /// The server does not look at `package`: the game that made it has already given the parts of the server that read blocks (a shared table) the same one.
    pub fn replace_package(
        &mut self,
        package: Vec<u8>,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> Result<(), PackageReplacementError> {
        let tables = self.world.data().registry_tables(registries);
        for (registry, table) in &tables {
            let Some(described) = self.described_tables.get(registry) else {
                return Err(PackageReplacementError::NewRegistry {
                    registry: registry.clone(),
                });
            };
            if table.len() < described.len() {
                return Err(PackageReplacementError::Shortened {
                    registry: registry.clone(),
                    was: described.len(),
                    now: table.len(),
                });
            }
            if let Some((number, (was, now))) = described
                .iter()
                .zip(table)
                .enumerate()
                .find(|(_, (was, now))| was != now)
            {
                return Err(PackageReplacementError::Renumbered {
                    registry: registry.clone(),
                    number,
                    was: was.clone(),
                    now: now.clone(),
                });
            }
        }
        if let Some(registry) = self
            .described_tables
            .keys()
            .find(|registry| !tables.contains_key(*registry))
        {
            return Err(PackageReplacementError::Shortened {
                registry: registry.clone(),
                was: self.described_tables[registry].len(),
                now: 0,
            });
        }
        // (Everything that can fail is done before anything is kept.)
        let world_description = self.world.data().describe(registries)?;
        let ship_format = self.world.data().ship_format(registries)?;
        self.world.set_ship_format(ship_format);
        self.world_description = world_description;
        self.described_tables = tables;
        self.config.package = package;
        self.package_replaced = true;
        Ok(())
    }

    /// Replaces the list of packs clients keep as files: from the next tick on, a client that joins is told of these, and one that was playing is told if the list
    /// is not the one it was last told (after the replaced package, in the same tick). A pack a client was being sent goes on as it was asked for. Call it
    /// between ticks, with [`Server::replace_package`] when the packs changed the package.
    ///
    /// `whole` says whether `packs` is every pack the server runs besides the game's own ([`ServerConfig::packs_whole`]).
    pub fn replace_packs(&mut self, packs: Vec<ServedPack>, whole: bool) {
        self.config.packs = packs;
        self.config.packs_whole = whole;
    }

    pub fn world(&self) -> &WorldData {
        self.world.data()
    }

    /// Asks for a rate of time (see [`ServerWorld::set_time_rate`]), between ticks.
    pub fn set_time_rate(&mut self, rate: u64) {
        self.world.set_time_rate(rate);
    }

    /// The rate of time that was asked for (see [`ServerWorld::set_time_rate`]).
    pub fn time_rate(&self) -> u64 {
        self.world.time_rate()
    }

    /// The rate of time of the tick that last began: the one asked for, or 1 while something holds it back.
    pub fn time_rate_in_force(&self) -> u64 {
        self.world.time_rate_in_force()
    }

    /// Sets the sky to `date` (see [`ServerWorld::set_date`]), between ticks.
    pub fn set_date(&mut self, date: i64) {
        self.world.set_date(date);
    }

    /// Whether every level has its rails placed in every tick (see [`ServerWorld::set_placing_every_level`]). For a test that compares a world with the oracle.
    pub fn set_placing_every_level(&mut self, every_level: bool) {
        self.world.set_placing_every_level(every_level);
    }

    /// Puts the rails of every level where the world's clock says, as a level with something in it has them (see [`ServerWorld::catch_up_every_level`]). A save does it, so that
    /// a file is the same whoever has been where.
    pub fn catch_up_every_level(&mut self) {
        self.world.catch_up_every_level();
    }

    /// The same server, keeping its ships as these say (a test of what ships do uses [`ShipSettings::everywhere`]).
    pub fn with_ship_settings(mut self, settings: ShipSettings) -> Self {
        self.set_ship_settings(settings);
        self
    }

    /// Keeps the ships as these say from the next tick.
    pub fn set_ship_settings(&mut self, settings: ShipSettings) {
        self.config.ships = settings;
        self.world.set_ship_settings(settings);
    }

    /// The same server, keeping the files of its ships in these. The ships the world file names must be there: they are read from them.
    pub fn with_ship_files(mut self, files: Box<dyn ShipFiles>) -> Self {
        let format = self
            .world
            .ship_format()
            .expect("a server made with a ship format has one")
            .clone();
        self.world.set_ship_storage(format, files);
        self
    }

    /// Brings every ship that is in a file into memory. Returns the ones that could not be brought, with why; they stay in their files
    /// and the world file goes on naming them, so nothing is lost.
    pub fn load_parked_ships(&mut self) -> Vec<(voxel_space::GridId, ShipLoadError)> {
        let parked: Vec<_> = self
            .world
            .data()
            .grids()
            .parked()
            .map(|(id, _)| id)
            .collect();
        let mut problems = Vec::new();
        for id in parked {
            if let Err(error) = self.world.load_ship(id) {
                match error {
                    crate::ShipStorageError::Load(error) => problems.push((id, error)),
                    other => panic!("a server has somewhere to keep ships: {other}"),
                }
            }
        }
        problems
    }

    /// The files of this server's ships: for a save to write into, and to clean.
    pub fn ship_files_mut(&mut self) -> &mut (dyn ShipFiles + '_) {
        self.world
            .ship_files_mut()
            .expect("a server has somewhere to keep ships")
    }

    /// Whether a rule asked, in the ticks since this was last called, for the packs to be read again (`ServerWorld::request_reload`). The one who ticks the server
    /// asks it between ticks, and then reads them and calls [`Server::replace_package`].
    pub fn take_reload_request(&mut self) -> bool {
        self.world.take_reload_request()
    }

    /// The blocks rules asked to exist, in the ticks since this was last called (`ServerWorld::request_block`), in the order they were asked
    /// for. The one who ticks the server asks it between ticks, makes them and calls [`Server::replace_package`].
    pub fn take_requested_blocks(&mut self) -> Vec<NamespacedId> {
        self.world.take_requested_blocks()
    }

    /// The last tick completed.
    pub fn tick(&self) -> Tick {
        self.world.tick()
    }

    /// Who a joined client proved to be: the public key of its identity.
    pub fn player_key(&self, client: ClientId) -> Option<PlayerKey> {
        self.world.player_key(client)
    }

    pub fn connected_clients(&self) -> impl Iterator<Item = ClientId> + '_ {
        self.sessions.keys().copied()
    }

    /// Runs a line typed at the server's console, between ticks, and returns what to print. What it did reaches the players
    /// with the next tick.
    pub fn run_console_command(&mut self, command: &str) -> Vec<String> {
        self.logic.console_command(command, &mut self.world)
    }

    /// The world as a world file and the files of the ships that are in memory, as it is right now, with the game's own state in it.
    /// `registries` are the content tables, as for [`Server::new`]. The server keeps running; this is how a server that never stops saves
    /// its world. Writing the set is `WorldSave::write`, with this server's [`Server::ship_files_mut`], before the next tick.
    pub fn save(
        &mut self,
        registries: &[(NamespacedId, &dyn IdentifierRegistry)],
    ) -> Result<WorldSave, SaveError> {
        for section in self.logic.save_sections() {
            self.world.data_mut().set_opaque_section(section);
        }
        // (A level that nothing is in is not put in a tick: it is put now, so that the file is the same whoever has been where.)
        self.world.catch_up_every_level();
        self.world.data_mut().save_with_ships(registries)
    }

    /// Whether the game still has work in hand that a save should wait for ([`GameLogic::work_pending`]): nodes the coarse plugin is still making.
    pub fn work_pending(&self) -> bool {
        self.logic.work_pending()
    }

    /// Ends the server and returns its world, for saving, with the game's own state in its plugin
    /// sections.
    pub fn into_world(mut self) -> WorldData {
        let sections = self.logic.save_sections();
        self.world.catch_up_every_level();
        let mut world = self.world.into_data();
        for section in sections {
            world.set_opaque_section(section);
        }
        world
    }

    /// Tells everyone when something begins to hold a time warp at the pace of play, and when nothing does any more.
    fn say_what_holds_the_warp(&mut self) {
        let holder = self.world.warp_held_by();
        if holder == self.holder_told {
            return;
        }
        if holder.is_none() && self.world.time_rate() == 1 {
            // (The warp was ended while something held it: there is nothing to say of it.)
            self.holder_told = None;
            return;
        }
        let line = match (holder, self.holder_told) {
            (Some(WarpHolder::Ship(ship)), _) => format!(
                "the time warp is held at the pace of play: {ship} is free in space; it goes on a rail once it is left alone for a second"
            ),
            (Some(WarpHolder::Entity(_)), _) => {
                "the time warp is held at the pace of play: a player is out in space with nothing to carry them".to_owned()
            }
            (None, _) => format!("the time warp goes at {} again", self.world.time_rate()),
        };
        self.holder_told = holder;
        self.world.say_to_everyone(&line);
    }

    /// Runs one tick.
    pub fn step(&mut self) -> StepReport {
        let tick = self.world.tick().next();
        self.world.set_tick(tick);
        // (The time of the world, which is saved with it, passes a tick at the start of each: what runs in this tick sees it.)
        self.world.begin_tick();
        self.say_what_holds_the_warp();
        // (And what is on rails is where its rail says it is at that time, before anything in the tick looks at it.)
        self.world
            .apply_rails_before_the_step(self.config.ticks_per_second);
        let mut report = StepReport {
            tick,
            joined: Vec::new(),
            left: Vec::new(),
            structure_changes: Vec::new(),
        };
        self.accept_new_connections();
        self.receive_messages(&mut report);
        self.logic.tick(tick, &mut self.world);
        // (A ship that has been left alone is put on a rail, and one that has been disturbed is taken off its rail, where it is.)
        self.world.update_coasting(self.config.ticks_per_second);
        // (A ship that came into memory in this tick is on its rail before anyone is told where it is. Where a rail has put a ship already, this puts it again, and nothing changes.)
        self.world.apply_rails(self.config.ticks_per_second);
        self.send_away(&mut report);
        self.send_updates(tick, &mut report);
        // (Nothing in the server reads the records of what was restructured; they are handed on so that they never pile up, and so that a caller can.)
        report.structure_changes = self.world.take_structure_changes();
        self.world.edits.clear();
        self.world.outgoing.clear();
        self.world.replies.clear();
        self.world.chat.clear();
        self.world.shown.clear();
        report
    }

    fn accept_new_connections(&mut self) {
        while let Some(connection) = self.listener.accept() {
            let id = ClientId::new(self.next_client_id);
            self.next_client_id = self
                .next_client_id
                .checked_add(1)
                .expect("client ids ran out");
            self.sessions.insert(
                id,
                Session {
                    connection,
                    phase: Phase::AwaitingHello { ticks_waited: 0 },
                },
            );
        }
    }

    fn receive_messages(&mut self, report: &mut StepReport) {
        let ids: Vec<ClientId> = self.sessions.keys().copied().collect();
        for id in ids {
            if let Some(reason) = self.receive_from(id, report) {
                self.remove_session(id, reason, report);
            }
        }
    }

    /// Handles everything a client has sent. Returns why to drop it, if it should be dropped.
    fn receive_from(&mut self, id: ClientId, report: &mut StepReport) -> Option<LeaveReason> {
        loop {
            let session = self.sessions.get_mut(&id).expect("the session exists");
            match session.connection.receive() {
                Ok(Some(frame)) => {
                    if let Some(reason) = self.handle_frame(id, &frame, report) {
                        return Some(reason);
                    }
                }
                Ok(None) => break,
                Err(ConnectionClosed) => return Some(LeaveReason::ConnectionClosed),
            }
        }
        let limit = self.config.handshake_timeout_ticks;
        let session = self.sessions.get_mut(&id).expect("the session exists");
        let late = match &mut session.phase {
            Phase::AwaitingHello { ticks_waited } => {
                *ticks_waited += 1;
                (*ticks_waited > limit).then_some("no hello arrived in time")
            }
            Phase::AwaitingProof { ticks_waited, .. } => {
                *ticks_waited += 1;
                (*ticks_waited > limit).then_some("no proof of identity arrived in time")
            }
            Phase::Joined { .. } => None,
        };
        late.map(|reason| self.refuse(id, reason.to_owned()))
    }

    fn handle_frame(
        &mut self,
        id: ClientId,
        frame: &[u8],
        report: &mut StepReport,
    ) -> Option<LeaveReason> {
        let message = match ClientMessage::decode(frame) {
            Ok(message) => message,
            Err(error) => return Some(self.refuse(id, format!("malformed message: {error}"))),
        };
        let stage = match self.sessions.get(&id).expect("the session exists").phase {
            Phase::AwaitingHello { .. } => Stage::Hello,
            Phase::AwaitingProof { .. } => Stage::Proof,
            Phase::Joined { .. } => Stage::Joined,
        };
        match (stage, message) {
            (_, ClientMessage::Goodbye) => Some(LeaveReason::Goodbye),
            (
                Stage::Hello,
                ClientMessage::Hello {
                    protocol_version,
                    game,
                    player_key,
                    nickname,
                },
            ) => self.challenge(id, protocol_version, &game, player_key, nickname),
            (Stage::Hello, _) => {
                Some(self.refuse(id, "the first message must be hello".to_owned()))
            }
            (Stage::Proof, ClientMessage::Prove { signature }) => {
                self.welcome(id, &signature, report)
            }
            (Stage::Proof, _) => Some(self.refuse(
                id,
                "the proof of identity must follow the challenge".to_owned(),
            )),
            (Stage::Joined, ClientMessage::Hello { .. } | ClientMessage::Prove { .. }) => {
                Some(self.refuse(id, "hello was already sent".to_owned()))
            }
            (
                Stage::Joined,
                ClientMessage::SetInterest {
                    level,
                    region,
                    free,
                },
            ) => {
                if self.world.data().level(level).is_none() {
                    return Some(self.refuse(id, format!("the world has no {level}")));
                }
                if region.brick_count() > u128::from(self.config.maximum_watched_bricks) {
                    return Some(self.refuse(
                        id,
                        format!(
                            "watching {} bricks exceeds the limit of {}",
                            region.brick_count(),
                            self.config.maximum_watched_bricks
                        ),
                    ));
                }
                if free.len() > self.config.maximum_free_regions {
                    return Some(self.refuse(
                        id,
                        format!(
                            "watching {} free regions exceeds the limit of {}",
                            free.len(),
                            self.config.maximum_free_regions
                        ),
                    ));
                }
                let free_bricks = free.iter().fold(0u128, |total, region| {
                    total.saturating_add(region.brick_count())
                });
                if free_bricks > u128::from(self.config.maximum_free_bricks) {
                    return Some(self.refuse(
                        id,
                        format!(
                            "watching {free_bricks} bricks in free regions exceeds the limit of {}",
                            self.config.maximum_free_bricks
                        ),
                    ));
                }
                if let Phase::Joined { requested, .. } = &mut self
                    .sessions
                    .get_mut(&id)
                    .expect("the session exists")
                    .phase
                {
                    *requested = Some(Box::new(Watch {
                        level,
                        region,
                        free,
                    }));
                }
                None
            }
            (Stage::Joined, ClientMessage::GameMessage { kind, payload }) => {
                self.logic
                    .message_received(id, &kind, &payload, &mut self.world);
                None
            }
            (Stage::Joined, ClientMessage::Command { text }) => {
                self.logic.command_received(id, &text, &mut self.world);
                None
            }
            (Stage::Joined, ClientMessage::Chat { text }) => {
                self.chat(id, &text);
                None
            }
            (Stage::Joined, ClientMessage::RequestPacks { roots }) => {
                // (A root that is not in the list now is ignored: it may be a pack that a replacement has taken out since the client asked, and the client
                // that is told of the new list asks again for what it lacks.)
                if let Phase::Joined { pack_transfers, .. } = &mut self
                    .sessions
                    .get_mut(&id)
                    .expect("the session exists")
                    .phase
                {
                    for root in roots {
                        if let Some(pack) =
                            self.config.packs.iter().find(|pack| pack.root() == root)
                        {
                            pack_transfers.ask_for(pack);
                        }
                    }
                }
                None
            }
        }
    }

    /// The hello has arrived: checks the version and the game, and that nobody is playing as this key, and
    /// sends the challenge the client must sign.
    fn challenge(
        &mut self,
        id: ClientId,
        protocol_version: u32,
        game: &NamespacedId,
        key: PlayerKey,
        asked_nickname: String,
    ) -> Option<LeaveReason> {
        if protocol_version != PROTOCOL_VERSION {
            return Some(self.refuse(
                id,
                format!(
                    "this server speaks protocol version {PROTOCOL_VERSION}, not {protocol_version}"
                ),
            ));
        }
        if *game != self.config.game {
            return Some(self.refuse(
                id,
                format!("this server runs {}, not {game}", self.config.game),
            ));
        }
        let taken = self.sessions.iter().any(|(other, session)| {
            *other != id
                && match &session.phase {
                    Phase::AwaitingHello { .. } => false,
                    Phase::AwaitingProof { key: other_key, .. } => *other_key == key,
                    Phase::Joined { .. } => self.world.player_key(*other) == Some(key),
                }
        });
        if taken {
            return Some(self.refuse(id, "this identity is already playing".to_owned()));
        }
        let challenge = self.challenges.next_challenge();
        let session = self.sessions.get_mut(&id).expect("the session exists");
        if session
            .connection
            .send(ServerMessage::Challenge { nonce: challenge }.encode())
            .is_err()
        {
            return Some(LeaveReason::ConnectionClosed);
        }
        session.phase = Phase::AwaitingProof {
            ticks_waited: 0,
            key,
            challenge,
            asked_nickname,
        };
        None
    }

    /// A line of chat from a joined client: made plain (no control characters, no space at either end), dropped if nothing is left,
    /// and told to every client in this tick's updates unless the speaker has spoken too fast, who is told so instead.
    fn chat(&mut self, id: ClientId, text: &str) {
        let text: String = text
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let now = self.world.tick().get();
        let interval = u64::from(self.config.chat_ticks_between_lines);
        let latest_burst = (u64::from(self.config.chat_burst) - 1) * interval;
        let Some(Phase::Joined { chat_arrival, .. }) =
            self.sessions.get_mut(&id).map(|session| &mut session.phase)
        else {
            return;
        };
        let arrival = (*chat_arrival).max(now);
        if arrival - now > latest_burst {
            let told_already = self
                .world
                .chat
                .iter()
                .any(|line| line.only_for == Some(id) && line.speaker.is_none());
            if !told_already {
                self.world.chat.push(ChatLine {
                    only_for: Some(id),
                    speaker: None,
                    text: "you are chatting too fast".to_owned(),
                });
            }
            return;
        }
        *chat_arrival = arrival + interval;
        let (Some(key), Some(nickname)) = (self.world.player_key(id), self.world.nickname(id))
        else {
            return;
        };
        let speaker = Speaker {
            key,
            nickname: nickname.clone(),
        };
        self.world.chat.push(ChatLine {
            only_for: None,
            speaker: Some(speaker),
            text: text.to_owned(),
        });
    }

    /// The proof has arrived: if it is good, welcomes the client and lets the game know it has joined.
    fn welcome(
        &mut self,
        id: ClientId,
        signature: &[u8; 64],
        report: &mut StepReport,
    ) -> Option<LeaveReason> {
        let Phase::AwaitingProof {
            key,
            challenge,
            asked_nickname,
            ..
        } = &self.sessions.get(&id).expect("the session exists").phase
        else {
            unreachable!("only a client that was challenged is asked for its proof");
        };
        let (key, challenge, asked_nickname) = (*key, *challenge, asked_nickname.clone());
        if !identity::verify(&key, &self.config.game, &challenge, signature) {
            return Some(self.refuse(id, "the proof of identity was not good".to_owned()));
        }
        let nickname = unique_nickname(&asked_nickname, self.world.nicknames_in_use());
        let welcome = ServerMessage::Welcome(Welcome {
            protocol_version: PROTOCOL_VERSION,
            game: self.config.game.clone(),
            client: id,
            nickname: nickname.clone(),
            ticks_per_second: self.config.ticks_per_second,
            tick: Tick::new(self.world.tick().get() - 1),
            // (The clock went on at the start of this tick, which has not completed: the welcome has it as it was at the end of the last that did, as the others were told.)
            sky_date: self.sky_date_told,
            sky_calendar: self
                .world
                .data()
                .sky_calendar()
                .map(|good| [good.first, good.last]),
            world_description: self.world_description.clone(),
            package: self.config.package.clone(),
        });
        let session = self.sessions.get_mut(&id).expect("the session exists");
        if session.connection.send(welcome.encode()).is_err() {
            return Some(LeaveReason::ConnectionClosed);
        }
        // (A time warp that is going on: the welcome has the date and not the rate, which is told next.)
        if self.rate_told != 1 {
            let rate = ServerMessage::TimeRateSet {
                rate: self.rate_told,
            };
            if session.connection.send(rate.encode()).is_err() {
                return Some(LeaveReason::ConnectionClosed);
            }
        }
        // (A server that runs only the game's own content says nothing of packs: an empty list that is whole.)
        let (listings, whole) = told_packs_of(&self.config);
        if !listings.is_empty() || !whole {
            let list = ServerMessage::Packs { listings, whole };
            if session.connection.send(list.encode()).is_err() {
                return Some(LeaveReason::ConnectionClosed);
            }
        }
        session.phase = Phase::Joined {
            chat_arrival: 0,
            watched: None,
            requested: None,
            known_entities: KnownEntities::new(),
            known_grids: KnownGrids::new(),
            pack_transfers: PackTransfers::default(),
            told_materials: ToldMaterials::default(),
        };
        self.world.add_client(id, key, nickname);
        report.joined.push(id);
        self.logic.client_joined(id, &mut self.world);
        None
    }

    /// Tells the client why it is being dropped, as far as the connection still allows.
    fn refuse(&mut self, id: ClientId, reason: String) -> LeaveReason {
        if let Some(session) = self.sessions.get_mut(&id) {
            let _ = session.connection.send(
                ServerMessage::Disconnected {
                    reason: reason.clone(),
                }
                .encode(),
            );
        }
        LeaveReason::Refused(reason)
    }

    fn remove_session(&mut self, id: ClientId, reason: LeaveReason, report: &mut StepReport) {
        let session = self.sessions.remove(&id).expect("the session exists");
        if matches!(session.phase, Phase::Joined { .. }) {
            self.world.remove_client(id);
            self.logic.client_left(id, &mut self.world);
        }
        report.left.push((id, reason));
    }

    fn send_updates(&mut self, tick: Tick, report: &mut StepReport) {
        let changed = self.world.data_mut().entities_mut().take_changed();
        self.entity_views.invalidate(changed);
        let edited = self.edited_bricks();
        // (Only the ships of the levels that a client watches, or has asked to, are looked at: a client is told of the ships of its level only, so the others cost it nothing, and a
        // level that nobody watches, with however many bodies, costs the sending nothing: `docs/decisions/scale-charter.md`, rule 1.)
        let watched_levels: BTreeSet<LevelIndex> = self
            .sessions
            .values()
            .filter_map(|session| match &session.phase {
                Phase::Joined {
                    watched, requested, ..
                } => Some(
                    watched
                        .iter()
                        .map(|watch| watch.level)
                        .chain(requested.iter().map(|watch| watch.level)),
                ),
                _ => None,
            })
            .flatten()
            .collect();
        let ships = grid_replication::ship_views(
            &self.world,
            &watched_levels,
            self.config.rails_to_clients,
        );
        let ids: Vec<ClientId> = self
            .sessions
            .iter()
            .filter(|(_, session)| matches!(session.phase, Phase::Joined { .. }))
            .map(|(id, _)| *id)
            .collect();
        // The package replaced since the last tick comes first for those who were playing then (and the list of packs, if it changed, after it): the rest of this
        // tick is read with it. Those who were welcomed in this tick have them in the welcome.
        let replacement = self.take_replacement();
        // The sky date goes a tick a tick; when it does not (a date that is set, or a time warp) every client is told what it is at the end of this tick, those that joined
        // in it too (their welcome has the date of the end of the last).
        let date_now = self.world.data().sky_date();
        let rate_now = self.world.time_rate_in_force();
        let rate_set = (rate_now != self.rate_told)
            .then(|| ServerMessage::TimeRateSet { rate: rate_now }.encode());
        let date_set = (date_now != self.sky_date_told.saturating_add_unsigned(rate_now))
            .then(|| ServerMessage::SkyDateSet { sky_date: date_now }.encode());
        self.sky_date_told = date_now;
        self.rate_told = rate_now;
        let pack_bytes = self.config.pack_bytes_per_tick;
        let mut closed = Vec::new();
        for id in ids {
            let mut frames = self.frames_for(id, tick, &edited, &ships);
            // The pieces of the packs this client asked for go before the end of the tick, so that a tick is whole in a recording.
            let session = self.sessions.get_mut(&id).expect("the session exists");
            if let Phase::Joined { pack_transfers, .. } = &mut session.phase {
                let pieces = pack_transfers.frames(pack_bytes);
                let end = frames.len().saturating_sub(1);
                frames.splice(end..end, pieces);
            }
            if let Some(frame) = &rate_set {
                frames.insert(0, frame.clone());
            }
            if let Some(frame) = &date_set {
                frames.insert(0, frame.clone());
            }
            if !report.joined.contains(&id) {
                frames.splice(0..0, replacement.iter().cloned());
            }
            if frames
                .into_iter()
                .any(|frame| session.connection.send(frame).is_err())
            {
                closed.push(id);
            }
        }
        for id in closed {
            self.remove_session(id, LeaveReason::ConnectionClosed, report);
        }
    }

    /// The messages that tell the clients that were playing of what was replaced since the last tick, encoded once, in the order they are sent: the package, if it
    /// was replaced, and then the list of packs, if it is not the one they were last told. From now on they are told of the registries and the packs as they are.
    fn take_replacement(&mut self) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        if std::mem::take(&mut self.package_replaced) {
            // (Registries in order of their kinds, none empty; the tables are kept in that order.)
            let appended = self
                .described_tables
                .iter()
                .filter_map(|(registry, table)| {
                    let known = self.told_tables.get(registry).map_or(0, Vec::len);
                    (table.len() > known).then(|| RegistryAdditions {
                        registry: registry.clone(),
                        identifiers: table[known..].to_vec(),
                    })
                })
                .collect();
            self.told_tables = self.described_tables.clone();
            frames.push(
                ServerMessage::PackageReplaced {
                    appended,
                    package: self.config.package.clone(),
                }
                .encode(),
            );
        }
        let told = told_packs_of(&self.config);
        if told != self.told_packs {
            let (listings, whole) = told.clone();
            frames.push(ServerMessage::Packs { listings, whole }.encode());
            self.told_packs = told;
        }
        frames
    }

    /// Sends away the clients the game asked to send away, telling each why.
    fn send_away(&mut self, report: &mut StepReport) {
        for (id, reason) in self.world.take_disconnects() {
            if self.sessions.contains_key(&id) {
                let _ = self.refuse(id, reason.clone());
                self.remove_session(id, LeaveReason::SentAway(reason), report);
            }
        }
    }

    /// The updates this tick's edits need, once, whatever the number of clients.
    fn edited_bricks(&self) -> Vec<EditedBrick> {
        self.world
            .edits
            .iter()
            // A ship that was removed in the tick it was edited has nothing left to send.
            .filter_map(|(&(grid, brick), edits)| {
                let voxels = match grid.root_level() {
                    Some(level) => {
                        &self
                            .world
                            .data()
                            .level(level)
                            .expect("an edited level exists")
                            .overrides
                    }
                    None => &self.world.data().grids().get(grid)?.voxels,
                };
                let contents =
                    Arc::clone(voxels.brick(brick).expect("an edited brick has contents"));
                let update = if edits.created {
                    ServerMessage::BrickContents {
                        grid,
                        brick,
                        contents,
                    }
                } else {
                    ServerMessage::VoxelEdits {
                        grid,
                        brick,
                        changes: edits.changes.clone(),
                        resulting_digest: contents.content_digest(),
                    }
                };
                Some(EditedBrick {
                    grid,
                    brick,
                    update,
                })
            })
            .collect()
    }

    /// Everything one client is sent for this tick, in order.
    fn frames_for(
        &mut self,
        id: ClientId,
        tick: Tick,
        edited: &[EditedBrick],
        ships: &[grid_replication::ShipView],
    ) -> Vec<Vec<u8>> {
        let session = self.sessions.get_mut(&id).expect("the session exists");
        let Phase::Joined {
            watched, requested, ..
        } = &mut session.phase
        else {
            unreachable!("only joined clients are sent updates");
        };
        let previous = watched.clone();
        let current = match requested.take().map(|asked| *asked) {
            Some(asked) if previous.as_ref() != Some(&asked) => {
                *watched = Some(asked.clone());
                Some(asked)
            }
            _ => previous.clone(),
        };
        // What the body is told of besides the terrain (the entities, the ships and the messages of the game) is in the region round it only.
        let body = current.as_ref().map(Watch::body);

        let mut messages = Vec::new();
        if current != previous
            && let Some(now) = &current
        {
            // What the client watched of this level before: within the same level only what is newly watched is new; another level is new whole.
            let before = previous.as_ref().filter(|before| before.level == now.level);
            // The body's region is given generators where it has none, for the part of it that the body did not watch.
            let given = match before {
                Some(before) => now.region.without(before.region),
                None => vec![now.region],
            };
            let newly_watched = newly_covered(
                &now.regions(),
                &before.map(Watch::regions).unwrap_or_default(),
            );
            messages.push(ServerMessage::InterestChanged {
                level: now.level,
                region: now.region,
                free: now.free.clone(),
                assignments: self.assignments_covering(now.level, &given, &newly_watched),
            });
            let overrides = &self
                .world
                .data()
                .level(now.level)
                .expect("a watched level exists")
                .overrides;
            for slab in newly_watched {
                for brick in edited_bricks_in(overrides, slab) {
                    messages.push(ServerMessage::BrickContents {
                        grid: GridId::root(now.level),
                        brick,
                        contents: Arc::clone(
                            overrides.brick(brick).expect("the brick was just found"),
                        ),
                    });
                }
            }
        }
        // The materials of a planet come before the ship that is its ground, or the nearer ground of one the client knows already, is drawn with them.
        if let Phase::Joined { told_materials, .. } = &mut self
            .sessions
            .get_mut(&id)
            .expect("the session exists")
            .phase
        {
            messages.extend(planet_materials_near(
                &self.world,
                id,
                self.config.material_set_distance,
                told_materials,
            ));
        }
        // Bricks the client has just been sent are in their final state already: the edits are sent for those it had, and that it still has.
        if let (Some(before), Some(now)) = (&previous, &current)
            && before.level == now.level
        {
            messages.extend(
                edited
                    .iter()
                    .filter(|entry| {
                        entry.grid == GridId::root(now.level)
                            && before.covers(now.level, entry.brick)
                            && now.covers(now.level, entry.brick)
                    })
                    .map(|entry| entry.update.clone()),
            );
        }
        // Ships come after the terrain, entities after the voxels they stand in, and both before the messages of the game.
        let aboard = self.world.ship_of_client(id);
        let Phase::Joined {
            known_entities,
            known_grids,
            ..
        } = &mut self
            .sessions
            .get_mut(&id)
            .expect("the session exists")
            .phase
        else {
            unreachable!("only joined clients are sent updates");
        };
        messages.extend(grid_replication::grid_messages(
            &self.world,
            ships,
            known_grids,
            body,
            aboard,
            grid_replication::ShipLimits {
                maximum_bricks: self.config.maximum_ship_bricks,
                far: self.config.far_ships,
            },
            edited,
        ));
        messages.extend(entity_messages(
            &self.world,
            &mut self.entity_views,
            known_entities,
            body,
            known_grids,
        ));
        let far_ships: BTreeSet<GridId> = known_grids
            .iter()
            .filter(|(_, known)| known.far)
            .map(|(ship, _)| *ship)
            .collect();
        self.world.set_far_ships(id, far_ships);
        for outgoing in &self.world.outgoing {
            if reaches(outgoing, id, body) {
                messages.push(ServerMessage::GameMessage {
                    kind: outgoing.kind.clone(),
                    payload: outgoing.payload.clone(),
                });
            }
        }
        for (client, text) in &self.world.replies {
            if *client == id {
                messages.push(ServerMessage::CommandReply { text: text.clone() });
            }
        }
        for line in &self.world.chat {
            if line.only_for.is_none() || line.only_for == Some(id) {
                messages.push(ServerMessage::Chat {
                    speaker: line.speaker.clone(),
                    text: line.text.clone(),
                });
            }
        }
        messages.push(ServerMessage::TickCompleted { tick });
        // The traits of the materials these show for the first time come before them.
        if let Phase::Joined { told_materials, .. } = &mut self
            .sessions
            .get_mut(&id)
            .expect("the session exists")
            .phase
        {
            let met = materials_met(&self.world, id, &messages, told_materials);
            messages.splice(0..0, met);
        }
        messages.iter().map(ServerMessage::encode).collect()
    }

    /// Which generator made the terrain of every assignment cube of `level` touching `given` or `seen`, in the order of the cubes. A cube that touches `given` (the
    /// part of the region round a body that it had not watched) that has no generator yet is **assigned** the level's current default, as the body will build and
    /// walk there; one that touches only `seen` (the free regions, which have no body) is **told** the generator it would have, and nothing is written in the world.
    fn assignments_covering(
        &mut self,
        level: LevelIndex,
        given: &[BrickBox],
        seen: &[BrickBox],
    ) -> Vec<GeneratorAssignment> {
        let terrain = &mut self
            .world
            .data_mut()
            .level_mut(level)
            .expect("a watched level exists")
            .terrain;
        let cube_level = terrain.assignment_cube_level();
        let origins_of = |regions: &[BrickBox]| -> BTreeSet<BrickCoordinate> {
            regions
                .iter()
                .flat_map(|&region| BrickCube::covering(region, cube_level))
                .map(|cube| cube.origin())
                .collect()
        };
        let mut generators: BTreeMap<BrickCoordinate, u32> = origins_of(given)
            .into_iter()
            .map(|origin| (origin, terrain.assign_unassigned(origin).raw()))
            .collect();
        for origin in origins_of(seen) {
            generators.entry(origin).or_insert_with(|| {
                terrain
                    .assigned_generator(origin)
                    .unwrap_or_else(|| terrain.default_generator())
                    .raw()
            });
        }
        generators
            .into_iter()
            .map(|(origin, generator)| GeneratorAssignment {
                cube: BrickCube::new(origin, cube_level).expect("covering yields aligned cubes"),
                generator: Some(generator),
            })
            .collect()
    }
}

fn reaches(
    message: &OutgoingGameMessage,
    client: ClientId,
    watched: Option<(LevelIndex, BrickBox)>,
) -> bool {
    match message.audience {
        Audience::Everyone => true,
        Audience::Client(target) => target == client,
        Audience::Watching(level, brick) => watched.is_some_and(|(watched_level, region)| {
            watched_level == level && region.contains(brick)
        }),
    }
}

/// The edited bricks inside `region`, sorted, however the region and the edits compare in size.
fn edited_bricks_in(overrides: &Grid, region: BrickBox) -> Vec<BrickCoordinate> {
    let mut found: Vec<BrickCoordinate> = if region.brick_count() < overrides.brick_count() as u128
    {
        region
            .bricks()
            .filter(|brick| overrides.brick(*brick).is_some())
            .collect()
    } else {
        overrides
            .bricks()
            .map(|(brick, _)| brick)
            .filter(|brick| region.contains(*brick))
            .collect()
    };
    found.sort();
    found
}
