use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::{GridChange, GridContent, GridRail, GridState};
use terrain::GeneratorId;
use voxel_grid::{Brick, Grid};
use voxel_space::{BrickBox, GridId, GridPose, LevelIndex};
use world_storage::rail::{ParentState, Rail, RailMemo, RailTime, decode_rail, place_on_a_rail};

use crate::error::ClientError;

/// What generates the bricks of a ship that the server does not send, as this client numbers its generators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientGridTerrain {
    pub generator: GeneratorId,
    /// The bricks it makes, in the ship's own coordinates.
    pub extent: BrickBox,
}

/// A ship as a client knows it: where it is and the bricks the server sent for it. For a ship that nothing generates these are all of its
/// bricks; for a ship with terrain they are the edited ones, and the others are what the generator makes.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientGrid {
    pub level: LevelIndex,
    pub pose: GridPose,
    pub voxels: Grid,
    pub terrain: Option<ClientGridTerrain>,
    /// For a ship that is told of as far (no brick is sent for it, only nodes): the bricks it occupies, in its own coordinates.
    pub far: Option<BrickBox>,
    /// The rail the server told this client to place the ship by, at the end of every tick, from the world's clock (`docs/specs/rail-messages-spec.md`); `None` for a ship the
    /// server poses.
    pub rail: Option<Rail>,
}

/// The ships a client has been told of, built only from the stream.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientGrids {
    grids: BTreeMap<GridId, ClientGrid>,
}

impl ClientGrids {
    pub fn get(&self, id: GridId) -> Option<&ClientGrid> {
        self.grids.get(&id)
    }

    pub fn len(&self) -> usize {
        self.grids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.grids.is_empty()
    }

    /// Every ship, in order of id.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (GridId, &ClientGrid)> {
        self.grids.iter().map(|(id, grid)| (*id, grid))
    }

    /// Adds the ships the server told of. `translate_generator` turns a number of the server's table of generators into this client's.
    pub(crate) fn spawn(
        &mut self,
        states: Vec<GridState>,
        make_voxels: impl Fn() -> Grid,
        translate_generator: impl Fn(u32) -> Result<GeneratorId, ClientError>,
    ) -> Result<(), ClientError> {
        for state in states {
            if self.grids.contains_key(&state.id) {
                return Err(ClientError::GridAlreadyKnown(state.id));
            }
            let (terrain, far) = match state.content {
                GridContent::Bricks => (None, None),
                GridContent::Generated(terrain) => (
                    Some(ClientGridTerrain {
                        generator: translate_generator(terrain.generator)?,
                        extent: terrain.extent,
                    }),
                    None,
                ),
                GridContent::Far { bounds } => (None, Some(bounds)),
            };
            self.grids.insert(
                state.id,
                ClientGrid {
                    level: state.level,
                    pose: state.pose,
                    voxels: make_voxels(),
                    terrain,
                    far,
                    rail: None,
                },
            );
        }
        Ok(())
    }

    pub(crate) fn change(&mut self, changes: Vec<GridChange>) -> Result<(), ClientError> {
        for change in changes {
            let grid = self
                .grids
                .get_mut(&change.id)
                .ok_or(ClientError::UnknownGrid(change.id))?;
            // (A ship the client places itself is never posed by the server: a message that does is a server that has not kept the rule, and the client says so.)
            if grid.rail.is_some() {
                return Err(ClientError::PosedARailedGrid(change.id));
            }
            grid.pose = change.pose;
        }
        Ok(())
    }

    /// Takes in what the server said of how ships move: a ship given a rail is placed by it from the end of this tick, and a ship given none is the server's to pose again, at the
    /// place sent. The ships are named in order of id, so that a ship that goes round another has it before it. A ship given a rail has its place checked at the end of the
    /// tick, after it is placed: `checks` is where they wait.
    pub(crate) fn set_rails(
        &mut self,
        entries: Vec<GridRail>,
        checks: &mut Vec<(GridId, GridPose)>,
    ) -> Result<(), ClientError> {
        for entry in entries {
            let rail = match &entry.rail {
                None => None,
                Some(bytes) => {
                    let rail = decode_rail(bytes).map_err(|_| ClientError::BadRail(entry.id))?;
                    if let Some(parent) = rail.goes_round() {
                        let held = parent < entry.id
                            && self
                                .grids
                                .get(&parent)
                                .is_some_and(|parent| parent.rail.is_some());
                        if !held {
                            return Err(ClientError::RailParent {
                                grid: entry.id,
                                parent,
                            });
                        }
                    }
                    Some(rail)
                }
            };
            let grid = self
                .grids
                .get_mut(&entry.id)
                .ok_or(ClientError::UnknownGrid(entry.id))?;
            match rail {
                None => {
                    grid.rail = None;
                    grid.pose = entry.pose;
                }
                Some(rail) => {
                    // (A body that only turns stays where it is: the place it stays at is the server's.)
                    if rail.orbit.is_none() {
                        grid.pose.position = entry.pose.position;
                    }
                    grid.rail = Some(rail);
                    checks.push((entry.id, entry.pose));
                }
            }
        }
        Ok(())
    }

    /// Puts every ship that has a rail where it says at the sky date `date` (in ticks, `ticks_per_second` of them to a second), in order of id, so that what a ship goes round is
    /// in place before it. (The server tells a client the rails of natural bodies only, which go by the sky date.) Then checks the places the server sent with the rails of this tick against these. Whether any ship was placed.
    pub(crate) fn place_railed(
        &mut self,
        date: i64,
        ticks_per_second: u32,
        memory: &mut RailMemo,
        checks: &mut Vec<(GridId, GridPose)>,
    ) -> Result<bool, ClientError> {
        let railed: Vec<GridId> = self
            .grids
            .iter()
            .filter(|(_, grid)| grid.rail.is_some())
            .map(|(id, _)| *id)
            .collect();
        let time = RailTime::of_date(date, ticks_per_second);
        for &id in &railed {
            let rail = self.grids[&id].rail.as_ref().expect("it was just listed");
            let parent = match rail.goes_round() {
                None => None,
                Some(parent) => {
                    let held = self
                        .grids
                        .get(&parent)
                        .filter(|held| parent < id && held.rail.is_some())
                        .ok_or(ClientError::RailParent { grid: id, parent })?;
                    Some(ParentState {
                        position: held.pose.position,
                        // (A ship is put where it is by its rail alone: a speed is the server's, and nothing here keeps one.)
                        velocity: [0.0; 3],
                    })
                }
            };
            let grid = self.grids.get_mut(&id).expect("it was just listed");
            let rail = grid.rail.as_ref().expect("it was just listed");
            // (A place the world cannot hold leaves the ship where it was, as the server leaves it.)
            if let Some(placement) = place_on_a_rail(id, rail, time, memory, parent) {
                if let Some(middle) = placement.middle {
                    grid.pose.position = middle;
                }
                if let Some(orientation) = placement.orientation {
                    grid.pose.orientation = orientation;
                }
            }
        }
        memory.keep_only(|id| railed.binary_search(&id).is_ok());
        for (id, pose) in checks.drain(..) {
            // (A ship that was given a rail and then none in the same tick has nothing to check.)
            if let Some(grid) = self.grids.get(&id)
                && grid.rail.is_some()
                && grid.pose != pose
            {
                return Err(ClientError::RailDisagrees(id));
            }
        }
        Ok(!railed.is_empty())
    }

    pub(crate) fn despawn(&mut self, ids: Vec<GridId>) -> Result<(), ClientError> {
        for id in ids {
            self.grids.remove(&id).ok_or(ClientError::UnknownGrid(id))?;
        }
        Ok(())
    }

    pub(crate) fn get_mut(&mut self, id: GridId) -> Result<&mut ClientGrid, ClientError> {
        self.grids.get_mut(&id).ok_or(ClientError::UnknownGrid(id))
    }
}

impl ClientGrid {
    pub(crate) fn insert_brick(&mut self, brick: voxel_space::BrickCoordinate, contents: Brick) {
        self.voxels
            .insert_brick(brick, Arc::new(contents))
            .expect("the translated brick has one storage per layout channel");
    }
}

#[cfg(test)]
mod tests {
    use protocol::GridTerrainState;
    use voxel_grid::{ChannelDefinition, GridLayout};
    use voxel_space::BrickCoordinate;

    use super::*;

    fn voxels() -> Grid {
        Grid::new(Arc::new(
            GridLayout::new(vec![ChannelDefinition::number(
                "test:marker".parse().unwrap(),
                0,
            )])
            .unwrap(),
        ))
    }

    fn state(id: u64, content: GridContent) -> GridState {
        GridState {
            id: GridId::new(GridId::FIRST_ALLOCATED + id),
            level: LevelIndex::MAIN,
            pose: GridPose::identity(),
            content,
        }
    }

    #[test]
    fn the_generator_of_a_ship_is_the_number_this_client_has_for_it_not_the_servers() {
        let extent = BrickBox::around(BrickCoordinate::ORIGIN, 3);
        let mut grids = ClientGrids::default();
        grids
            .spawn(
                vec![
                    state(
                        0,
                        GridContent::Generated(GridTerrainState {
                            generator: 3,
                            extent,
                        }),
                    ),
                    state(1, GridContent::Bricks),
                ],
                voxels,
                // (This client numbers the generators ten higher than the server.)
                |source| Ok(GeneratorId::from_raw(source + 10)),
            )
            .unwrap();
        let planet = grids.get(GridId::new(GridId::FIRST_ALLOCATED)).unwrap();
        assert_eq!(
            planet.terrain,
            Some(ClientGridTerrain {
                generator: GeneratorId::from_raw(13),
                extent
            })
        );
        assert_eq!(
            grids
                .get(GridId::new(GridId::FIRST_ALLOCATED + 1))
                .unwrap()
                .terrain,
            None
        );
    }

    #[test]
    fn a_far_ship_is_known_by_its_box_and_has_no_generator_and_no_bricks() {
        let bounds = BrickBox::around(BrickCoordinate::new(4, 0, 0), 2);
        let mut grids = ClientGrids::default();
        grids
            .spawn(vec![state(0, GridContent::Far { bounds })], voxels, |_| {
                panic!("a far ship has no generator")
            })
            .unwrap();
        let ship = grids.get(GridId::new(GridId::FIRST_ALLOCATED)).unwrap();
        assert_eq!(ship.far, Some(bounds));
        assert_eq!(ship.terrain, None);
        assert_eq!(ship.voxels.brick_count(), 0);
    }

    #[test]
    fn a_ship_whose_generator_cannot_be_numbered_is_not_added() {
        let mut grids = ClientGrids::default();
        let result = grids.spawn(
            vec![state(
                0,
                GridContent::Generated(GridTerrainState {
                    generator: 99,
                    extent: BrickBox::around(BrickCoordinate::ORIGIN, 1),
                }),
            )],
            voxels,
            |_| {
                Err(ClientError::UnexpectedMessage(
                    "a generator it does not have",
                ))
            },
        );
        assert!(result.is_err());
        assert!(grids.is_empty());
    }
}
