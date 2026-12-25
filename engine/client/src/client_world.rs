use std::sync::Arc;

use namespaced_id::NamespacedId;
use protocol::{PROTOCOL_VERSION, RegistryAdditions, ServerMessage, ShownMaterial, Tick, Welcome};
use region_octree::BrickCube;
use voxel_grid::Brick;
use voxel_grid::Grid;
use voxel_space::{
    BrickBox, BrickCoordinate, GridId, GridPose, LevelIndex, Orientation, WorldPosition,
};
use world_storage::rail::RailMemo;
use world_storage::{
    LevelData, LoadContext, LoadReport, ParsedWorld, SkyCalendar, SourceTranslator, WorldData,
};

use crate::client_entities::{ClientEntities, ClientEntity};
use crate::client_grids::ClientGrids;
use crate::error::ClientError;

/// What applying one message changed that a program showing the world needs to react to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientEvent {
    /// The client now watches exactly this region of this level. Edited bricks outside it were
    /// forgotten, and the terrain generators of the newly watched part are known.
    WatchedRegionChanged {
        level: LevelIndex,
        region: BrickBox,
        free: Vec<BrickBox>,
    },
    /// A brick's edited contents arrived or changed: a brick of a level's terrain, or of a ship.
    BrickChanged {
        grid: GridId,
        brick: BrickCoordinate,
    },
    /// A message for the game or one of its plugins.
    GameMessage {
        kind: NamespacedId,
        payload: Vec<u8>,
    },
    /// The server's answer to a command this client sent.
    CommandReply { text: String },
    /// A line of chat, from a player (who may be this client) or from the server itself.
    Chat {
        speaker: Option<protocol::Speaker>,
        text: String,
    },
    /// Entities appeared, changed or went away.
    EntitiesChanged,
    /// Ships appeared, moved or went away.
    GridsChanged,
    /// The server replaced the package (`ServerMessage::PackageReplaced`), and the registries have the entries appended that are listed: the first event of its tick.
    /// The client's numbering has already grown; what the package says is for the program to read.
    PackageReplaced {
        appended: Vec<RegistryAdditions>,
        package: Vec<u8>,
    },
    /// The server told the materials of a planet (`ServerMessage::PlanetMaterials`): the material of each of its slots, with its visible traits. The program finds
    /// the number of each one's block and says it with [`ClientWorld::place_planet_materials`].
    PlanetMaterials {
        planet: NamespacedId,
        materials: Vec<ShownMaterial>,
    },
    /// The server told the visible traits of materials this client is shown away from their planet (`ServerMessage::MaterialsMet`).
    MaterialsMet { materials: Vec<ShownMaterial> },
}

/// What a client asks of the program when the server appends entries to a registry: the numbers the program's own registry gives these entries (its own number for one
/// it already has, a new one for the others), in order, or why it cannot.
pub type RegistryGrowth<'a> =
    dyn FnMut(&NamespacedId, &[NamespacedId]) -> Result<Vec<u32>, String> + 'a;

/// Facts about the connection, from the server's welcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub game: NamespacedId,
    pub client: protocol::ClientId,
    /// What the server made of the name this player asked for: valid, and no other player's.
    pub nickname: protocol::Nickname,
    pub ticks_per_second: u32,
}

/// What identifies one level of a client's view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelSummary {
    /// `Grid::content_digest` of the edited bricks the client holds in this level.
    pub edited_bricks: u64,
    /// The terrain generator the client believes made each region, by identifier.
    pub generator_assignments: Vec<(BrickCube, Option<NamespacedId>)>,
}

/// What identifies one ship of a client's view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridSummary {
    pub id: GridId,
    pub level: LevelIndex,
    pub pose: GridPose,
    /// `Grid::content_digest` of the bricks the client holds of the ship.
    pub bricks: u64,
    /// What generates the rest of its bricks, if anything does: the generator by its identifier, and the box of bricks.
    pub terrain: Option<(NamespacedId, BrickBox)>,
    /// For a ship told of as far away: the box of bricks it occupies.
    pub far: Option<BrickBox>,
}

/// Everything that identifies a client's view, for comparing two views (a live client and a replay
/// of it, say) and for reporting where they differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSummary {
    pub tick: Tick,
    pub watched: Option<(LevelIndex, BrickBox)>,
    /// The free regions watched besides it.
    pub watched_free: Vec<BrickBox>,
    /// Every level of the world, in order.
    pub levels: Vec<LevelSummary>,
    /// The entities the client has been told of, in order of id.
    pub entities: Vec<ClientEntity>,
    /// The ships the client has been told of, in order of id.
    pub grids: Vec<GridSummary>,
}

/// A client's picture of the world: terrain it generates itself where the server says which
/// generator to use, plus the edited bricks the server has sent for the region it watches.
///
/// It is built from server messages only, applied in order by [`ClientWorld::apply`]; the same
/// messages always give the same view, which is what makes a recording of them a replay.
#[derive(Debug)]
pub struct ClientWorld {
    info: ServerInfo,
    world: WorldData,
    translator: SourceTranslator,
    /// Edit digests can only be checked when the server and this program number content alike.
    verifies_edit_digests: bool,
    tick: Tick,
    /// The sky date at `tick`, and how many ticks of it a tick brings (1 at the pace of play: `ServerMessage::TimeRateSet`).
    sky_date: i64,
    sky_rate: u64,
    /// The calendar of the world's sky, if it has one, as the welcome said.
    sky_calendar: Option<SkyCalendar>,
    /// The rate the server set in this tick, to take hold at its end.
    pending_rate: Option<u64>,
    watched: Option<(LevelIndex, BrickBox)>,
    /// The regions of the watched level that are watched besides `watched`, for viewpoints that have no body.
    watched_free: Vec<BrickBox>,
    entities: ClientEntities,
    grids: ClientGrids,
    /// What the orbits of the ships placed by their rails say, kept (it never changes an answer).
    rail_memory: RailMemo,
    /// The sky date of the end of this tick if the server set it (`ServerMessage::SkyDateSet`), instead of the tick before plus one.
    pending_date: Option<i64>,
    /// The places the server sent with the rails of this tick, to be checked against the client's own when it has placed the ships at the end of the tick.
    rail_checks: Vec<(GridId, GridPose)>,
}

impl ClientWorld {
    /// Builds the world a server described. `context` supplies this program's own content and
    /// terrain generators; whatever the server has that this program lacks becomes placeholders, and
    /// the report says what.
    pub fn from_welcome(
        welcome: Welcome,
        context: LoadContext<'_>,
    ) -> Result<(Self, LoadReport), ClientError> {
        // A stream of another version, older or newer, is not understood.
        if welcome.protocol_version != PROTOCOL_VERSION {
            return Err(ClientError::UnsupportedProtocolVersion(
                welcome.protocol_version,
            ));
        }
        let (world, report, translator) =
            ParsedWorld::parse(&welcome.world_description)?.load_with_translator(context)?;
        let verifies_edit_digests = translator.is_identity();
        Ok((
            Self {
                info: ServerInfo {
                    game: welcome.game,
                    client: welcome.client,
                    nickname: welcome.nickname,
                    ticks_per_second: welcome.ticks_per_second,
                },
                world,
                translator,
                verifies_edit_digests,
                tick: welcome.tick,
                sky_date: welcome.sky_date,
                sky_calendar: welcome
                    .sky_calendar
                    .map(|[first, last]| SkyCalendar { first, last }),
                sky_rate: 1,
                pending_rate: None,
                watched: None,
                watched_free: Vec::new(),
                entities: ClientEntities::default(),
                grids: ClientGrids::default(),
                rail_memory: RailMemo::default(),
                pending_date: None,
                rail_checks: Vec::new(),
            },
            report,
        ))
    }

    pub fn server_info(&self) -> &ServerInfo {
        &self.info
    }

    /// The terrain and edits of every level as this client knows them. Only the watched region of
    /// the watched level is meaningful.
    pub fn world(&self) -> &WorldData {
        &self.world
    }

    /// The last tick this view is complete for.
    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// The sky date at [`ClientWorld::tick`] (`world_storage::WorldTimes::sky_date`): where the planets and the sun are, in ticks (a twentieth of a second each, at the rate
    /// the server says). It is the server's, saved with the world and settable, and not the count of ticks since this program connected.
    pub fn sky_date(&self) -> i64 {
        self.sky_date
    }

    /// The calendar that says what day a sky date is, if the world's sky has one.
    pub fn sky_calendar(&self) -> Option<SkyCalendar> {
        self.sky_calendar
    }

    /// How many ticks of the sky date a tick brings: 1 at the pace of play, more in a time warp, 0 while the sky stands (`ServerMessage::TimeRateSet`).
    pub fn sky_rate(&self) -> u64 {
        self.sky_rate
    }

    /// The entities the server has told this client of.
    pub fn entities(&self) -> &ClientEntities {
        &self.entities
    }

    /// Has this client's own copy of a planet's generator put these blocks (by the numbers of this program) in its slots, so that it makes the ground the server's
    /// does. `false`, and nothing changes, if the world has no such planet or its generator takes no blocks or not so many.
    pub fn place_planet_materials(&mut self, planet: &NamespacedId, blocks: &[u32]) -> bool {
        self.world.bind_planet_generator(planet, blocks)
    }

    /// The ships the server has told this client of.
    pub fn grids(&self) -> &ClientGrids {
        &self.grids
    }

    /// Where an entity is in the world: its level, and its position and turn there. An entity aboard a ship is where the ship puts it.
    /// `None` for one aboard a ship the client has not been told of (the ship is outside its picture), which has no place in the world
    /// that the client knows.
    pub fn entity_in_the_world(
        &self,
        entity: &ClientEntity,
    ) -> Option<(LevelIndex, WorldPosition, Orientation)> {
        let pose = entity.pose;
        if let Some(level) = pose.grid.root_level() {
            return Some((level, pose.position, pose.orientation));
        }
        let ship = self.grids.get(pose.grid)?;
        let (position, orientation) = ship.pose.place_in_world(pose.position, pose.orientation)?;
        Some((ship.level, position, orientation))
    }

    /// The level and region round the body that the server has told this client it watches.
    pub fn watched(&self) -> Option<(LevelIndex, BrickBox)> {
        self.watched
    }

    /// The regions of that level that it watches besides, the places of viewpoints that have no body: their edited bricks are held as well.
    pub fn watched_free(&self) -> &[BrickBox] {
        &self.watched_free
    }

    /// The data of the level being watched.
    pub fn watched_level(&self) -> Option<(LevelIndex, &LevelData)> {
        let (level, _) = self.watched?;
        Some((level, self.world.level(level)?))
    }

    /// Whether the numbering of content and channels matches the server's, which lets the client
    /// check each edit against the server's digest of the result.
    pub fn verifies_edit_digests(&self) -> bool {
        self.verifies_edit_digests
    }

    pub fn summary(&self) -> ViewSummary {
        ViewSummary {
            tick: self.tick,
            watched: self.watched,
            watched_free: self.watched_free.clone(),
            entities: self.entities.iter().cloned().collect(),
            grids: self
                .grids
                .iter()
                .map(|(id, grid)| GridSummary {
                    id,
                    level: grid.level,
                    pose: grid.pose,
                    bricks: grid.voxels.content_digest(),
                    far: grid.far,
                    terrain: grid.terrain.map(|terrain| {
                        (
                            self.world
                                .main()
                                .terrain
                                .generators()
                                .entry(terrain.generator)
                                .expect("a ship's generator comes from this registry")
                                .identifier()
                                .clone(),
                            terrain.extent,
                        )
                    }),
                })
                .collect(),
            levels: self
                .world
                .levels()
                .map(|(_, _, level)| {
                    let generators = level.terrain.generators();
                    LevelSummary {
                        edited_bricks: level.overrides.content_digest(),
                        generator_assignments: level
                            .terrain
                            .assignments()
                            .leaves()
                            .into_iter()
                            .map(|(cube, generator)| {
                                (
                                    cube,
                                    generator.map(|id| {
                                        generators
                                            .entry(id)
                                            .expect("assigned generators come from this registry")
                                            .identifier()
                                            .clone()
                                    }),
                                )
                            })
                            .collect(),
                    }
                })
                .collect(),
        }
    }

    /// Applies one message from the server. `TickCompleted` advances [`ClientWorld::tick`]; the view
    /// is consistent only between ticks, so callers apply a tick's messages together.
    pub fn apply(&mut self, message: ServerMessage) -> Result<Option<ClientEvent>, ClientError> {
        self.apply_growing(message, &mut |_, _| {
            Err("this client was not given a way to grow its registries".to_owned())
        })
    }

    /// As [`ClientWorld::apply`], with a way to grow the program's registries for a server that appends entries to them.
    pub fn apply_growing(
        &mut self,
        message: ServerMessage,
        grow: &mut RegistryGrowth<'_>,
    ) -> Result<Option<ClientEvent>, ClientError> {
        match message {
            ServerMessage::PackageReplaced { appended, package } => {
                // (Everything is checked before anything is grown, so a message that is refused leaves the registries as they were.)
                for additions in &appended {
                    self.translator
                        .check_append(&additions.registry, &additions.identifiers)?;
                }
                for additions in &appended {
                    let local_ids = grow(&additions.registry, &additions.identifiers)
                        .map_err(ClientError::PackageReplacement)?;
                    self.translator.append_content(
                        &additions.registry,
                        &additions.identifiers,
                        &local_ids,
                    )?;
                }
                self.verifies_edit_digests = self.translator.is_identity();
                Ok(Some(ClientEvent::PackageReplaced { appended, package }))
            }
            ServerMessage::PlanetMaterials { planet, slots, .. } => {
                Ok(Some(ClientEvent::PlanetMaterials {
                    planet,
                    materials: slots,
                }))
            }
            ServerMessage::MaterialsMet { materials, .. } => {
                Ok(Some(ClientEvent::MaterialsMet { materials }))
            }
            // (The packs are no part of the picture of the world: `Client` takes them in as they arrive, and a view that is handed them has nothing to show of them.)
            ServerMessage::Packs { .. } | ServerMessage::PackChunk { .. } => Ok(None),
            ServerMessage::Welcome(_) => Err(ClientError::UnexpectedMessage("a second welcome")),
            ServerMessage::Challenge { .. } => Err(ClientError::UnexpectedMessage(
                "a challenge after the welcome",
            )),
            ServerMessage::Disconnected { reason } => {
                Err(ClientError::DisconnectedByServer(reason))
            }
            ServerMessage::TickCompleted { tick } => {
                let expected = self.tick.next();
                if tick != expected {
                    return Err(ClientError::TickOutOfOrder {
                        expected,
                        found: tick,
                    });
                }
                self.tick = tick;
                // (The sky date goes on by the rate, unless the server said what it is: a date that was set.)
                if let Some(rate) = self.pending_rate.take() {
                    self.sky_rate = rate;
                }
                self.sky_date = self
                    .pending_date
                    .take()
                    .unwrap_or_else(|| self.sky_date.saturating_add_unsigned(self.sky_rate));
                // (And the ships that the server told this client the rails of are where their rails say at that time.)
                let placed = self.grids.place_railed(
                    self.sky_date,
                    self.info.ticks_per_second,
                    &mut self.rail_memory,
                    &mut self.rail_checks,
                )?;
                Ok(placed.then_some(ClientEvent::GridsChanged))
            }
            ServerMessage::GridRails(entries) => {
                self.grids.set_rails(entries, &mut self.rail_checks)?;
                Ok(Some(ClientEvent::GridsChanged))
            }
            ServerMessage::SkyDateSet { sky_date } => {
                self.pending_date = Some(sky_date);
                Ok(None)
            }
            ServerMessage::TimeRateSet { rate } => {
                self.pending_rate = Some(rate);
                Ok(None)
            }
            ServerMessage::GameMessage { kind, payload } => {
                Ok(Some(ClientEvent::GameMessage { kind, payload }))
            }
            ServerMessage::CommandReply { text } => Ok(Some(ClientEvent::CommandReply { text })),
            ServerMessage::Chat { speaker, text } => Ok(Some(ClientEvent::Chat { speaker, text })),
            ServerMessage::EntitiesSpawned(entities) => {
                self.entities.spawn(entities)?;
                Ok(Some(ClientEvent::EntitiesChanged))
            }
            ServerMessage::EntitiesChanged(changes) => {
                self.entities.change(changes)?;
                Ok(Some(ClientEvent::EntitiesChanged))
            }
            ServerMessage::EntitiesDespawned(ids) => {
                self.entities.despawn(ids)?;
                Ok(Some(ClientEvent::EntitiesChanged))
            }
            ServerMessage::GridsSpawned(states) => {
                let layout = Arc::clone(self.world.main().overrides.layout());
                self.grids.spawn(
                    states,
                    || Grid::new(Arc::clone(&layout)),
                    |source_id| Ok(self.translator.translate_generator(source_id)?),
                )?;
                Ok(Some(ClientEvent::GridsChanged))
            }
            ServerMessage::GridsChanged(changes) => {
                self.grids.change(changes)?;
                Ok(Some(ClientEvent::GridsChanged))
            }
            ServerMessage::GridsDespawned(ids) => {
                self.grids.despawn(ids)?;
                Ok(Some(ClientEvent::GridsChanged))
            }
            ServerMessage::InterestChanged {
                level,
                region,
                free,
                assignments,
            } => {
                if self.world.level(level).is_none() {
                    return Err(ClientError::UnknownLevel(level));
                }
                // Edited bricks outside the new regions are forgotten, and so is everything held
                // of every other level.
                for index in 0..self.world.level_count() {
                    let index = LevelIndex::new(index as u32);
                    let data = self.world.level_mut(index).expect("the level exists");
                    let forgotten: Vec<BrickCoordinate> = data
                        .overrides
                        .bricks()
                        .map(|(brick, _)| brick)
                        .filter(|brick| {
                            index != level
                                || !(region.contains(*brick)
                                    || free.iter().any(|free| free.contains(*brick)))
                        })
                        .collect();
                    for brick in forgotten {
                        data.overrides.remove_brick(brick);
                    }
                }
                for assignment in assignments {
                    let generator = assignment
                        .generator
                        .map(|source_id| self.translator.translate_generator(source_id))
                        .transpose()?;
                    self.world
                        .level_mut(level)
                        .expect("the level was checked")
                        .terrain
                        .set_assignment(assignment.cube, generator);
                }
                self.watched = Some((level, region));
                self.watched_free = free.clone();
                Ok(Some(ClientEvent::WatchedRegionChanged {
                    level,
                    region,
                    free,
                }))
            }
            ServerMessage::BrickContents {
                grid,
                brick,
                contents,
            } => {
                let contents =
                    Arc::try_unwrap(contents).unwrap_or_else(|shared| Brick::clone(&shared));
                match grid.root_level() {
                    Some(level) => {
                        if !self.watched.is_some_and(|(watched, region)| {
                            watched == level
                                && (region.contains(brick)
                                    || self.watched_free.iter().any(|free| free.contains(brick)))
                        }) {
                            return Err(ClientError::BrickOutsideWatchedRegion(grid, brick));
                        }
                        let translated = self.translator.translate_brick(contents)?;
                        self.world
                            .level_mut(level)
                            .expect("the watched level exists")
                            .overrides
                            .insert_brick(brick, Arc::new(translated))
                            .expect("the translated brick has one storage per layout channel");
                    }
                    None => {
                        // The ship is looked for first: contents for one the client was not told of are that mistake, whatever they hold.
                        let ship = self.grids.get_mut(grid)?;
                        if ship.far.is_some() {
                            return Err(ClientError::BrickOfAFarGrid(grid));
                        }
                        ship.insert_brick(brick, self.translator.translate_brick(contents)?);
                    }
                }
                Ok(Some(ClientEvent::BrickChanged { grid, brick }))
            }
            ServerMessage::VoxelEdits {
                grid,
                brick,
                changes,
                resulting_digest,
            } => {
                let voxels = match grid.root_level() {
                    Some(level) => {
                        &mut self
                            .world
                            .level_mut(level)
                            .ok_or(ClientError::UnknownLevel(level))?
                            .overrides
                    }
                    None => &mut self.grids.get_mut(grid)?.voxels,
                };
                let held = voxels
                    .brick_mut(brick)
                    .ok_or(ClientError::EditToUnknownBrick(grid, brick))?;
                for change in changes {
                    let (channel, value) = self
                        .translator
                        .translate_value(usize::from(change.channel), change.value)?;
                    held.set(channel, change.voxel, value);
                }
                if self.verifies_edit_digests && held.content_digest() != resulting_digest {
                    return Err(ClientError::OutOfSync(grid, brick));
                }
                Ok(Some(ClientEvent::BrickChanged { grid, brick }))
            }
        }
    }
}
