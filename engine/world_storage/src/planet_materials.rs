//! The materials that the planets of a world have in their ground (`docs/specs/procedural-materials-spec.md`, sections 2, 4 and 5): which blocks each planet's terrain
//! generator places in its slots, and the record of those that are taken. **Nothing here is saved**: the ids come from the secret and the planet's name each time the
//! world is opened (see [`crate::PrivateWorld`]), and the records are in the private file.
//!
//! **A material is recorded when it is taken**, which is when its id enters saved data: a stored brick of a level or of a ship at a save, a ship's at the time it is put
//! into a file, and whatever the game says was taken ([`WorldData::record_material_block`], for a thing mined or placed). Being listed in a registry is not being taken.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use namespaced_id::NamespacedId;
use voxel_grid::{ChannelIndex, Grid};

use crate::private_world::{MaterialGenerator, MaterialOrigin, Secrets};
use crate::world::WorldData;

/// A planet whose terrain generator places materials of its own. **A planet is known by its name in the world, which is its terrain generator's in the table**: the
/// ship that is the ground may be in a file when the world is opened, and the table is always here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanetWithSlots {
    pub planet: NamespacedId,
    pub slots: u32,
}

/// What a server tells of a material that has visible traits: its id (the name of its block), the generator of materials that made them and that generator's
/// version, and the traits, in order of their names. Worked out from the secret when the world is opened; not saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescribedMaterial {
    pub material: NamespacedId,
    pub generator: MaterialGenerator,
    pub traits: Vec<(NamespacedId, i64)>,
}

/// What a world has of the materials of its planets while it runs.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlacedMaterials {
    /// What is told of the material of each block number that has visible traits.
    described: BTreeMap<u32, DescribedMaterial>,
    /// The block number of each of them by its id.
    described_numbers: BTreeMap<NamespacedId, u32>,
    /// The material of each slot of each planet, in order.
    planets: BTreeMap<NamespacedId, Vec<NamespacedId>>,
    /// Where the block of each number comes from, for those that are a planet's.
    origins: BTreeMap<u32, MaterialOrigin>,
    /// The channel of blocks, which saved bricks are searched in.
    block_channel: Option<ChannelIndex>,
}

impl WorldData {
    /// The planets of the world whose generators place materials of their own, in the order of the table of generators.
    pub fn planets_with_material_slots(&self) -> Vec<PlanetWithSlots> {
        self.main()
            .terrain
            .generators()
            .iter()
            .filter_map(|(_, entry)| {
                let slots = entry.content()?.material_slots();
                (slots > 0).then(|| PlanetWithSlots {
                    planet: entry.identifier().clone(),
                    slots,
                })
            })
            .collect()
    }

    /// Has the generator of `planet` place these blocks in its slots (the block number of each, in order), in every level's table. `false`, and nothing changes, if
    /// the world has no such generator, or it takes no blocks or not so many. This is all a client does with a planet's materials.
    pub fn bind_planet_generator(&mut self, planet: &NamespacedId, blocks: &[u32]) -> bool {
        let table = self.main().terrain.generators();
        let Some(number) = table.runtime_id(planet) else {
            return false;
        };
        let Some(bound) = table
            .entry(number)
            .and_then(|entry| entry.content())
            .and_then(|generator| generator.with_materials(blocks))
        else {
            return false;
        };
        for level in self.every_level_mut() {
            level.terrain.replace_generator(number, Arc::clone(&bound));
        }
        true
    }

    /// Places a planet's materials in a world that runs for itself (a server's): the generator puts the block of each in its slot, and the blocks are known to come
    /// from that planet, so that they are recorded when they are taken. `materials` is the id and the block number of each slot in order; `block_channel` is the
    /// channel that holds blocks. `false`, and nothing changes, as [`WorldData::bind_planet_generator`].
    pub fn place_planet_materials(
        &mut self,
        planet: &PlanetWithSlots,
        materials: &[(NamespacedId, u32)],
        block_channel: ChannelIndex,
    ) -> bool {
        let blocks: Vec<u32> = materials.iter().map(|(_, block)| *block).collect();
        if !self.bind_planet_generator(&planet.planet, &blocks) {
            return false;
        }
        for (slot, &block) in blocks.iter().enumerate() {
            self.placed.origins.insert(
                block,
                MaterialOrigin {
                    planet: planet.planet.clone(),
                    slot: u32::try_from(slot).expect("a planet has few slots"),
                },
            );
        }
        self.placed.block_channel = Some(block_channel);
        self.placed.planets.insert(
            planet.planet.clone(),
            materials.iter().map(|(id, _)| id.clone()).collect(),
        );
        true
    }

    /// The materials placed, of each slot of each planet by its name: what a server tells a client that comes near.
    pub fn planet_materials(&self) -> &BTreeMap<NamespacedId, Vec<NamespacedId>> {
        &self.placed.planets
    }

    /// Keeps what a server is to tell of the material whose block has the number `block`; `block_channel` is the channel that holds blocks.
    pub fn describe_material(
        &mut self,
        block: u32,
        block_channel: ChannelIndex,
        described: DescribedMaterial,
    ) {
        self.placed.block_channel = Some(block_channel);
        self.placed
            .described_numbers
            .insert(described.material.clone(), block);
        self.placed.described.insert(block, described);
    }

    /// What is told of the material whose block has this number, if it is a material with visible traits.
    pub fn described_material(&self, block: u32) -> Option<&DescribedMaterial> {
        self.placed.described.get(&block)
    }

    /// The block number of the material of this id, if it has visible traits.
    pub fn described_material_number(&self, material: &NamespacedId) -> Option<u32> {
        self.placed.described_numbers.get(material).copied()
    }

    /// The channel that holds blocks, if any material of the world has something to be told of it.
    pub fn described_materials_channel(&self) -> Option<ChannelIndex> {
        self.placed
            .block_channel
            .filter(|_| !self.placed.described.is_empty())
    }

    /// Records that a thing of the block of this number was taken, if it is a planet's material (and does nothing if it is not, or the world is without its private
    /// file). A material that has a record keeps it.
    pub fn record_material_block(&mut self, block: u32) {
        let Some(origin) = self.placed.origins.get(&block) else {
            return;
        };
        if let Secrets::Held(private) = &mut self.secrets {
            // (A planet's generator of materials was pinned before its materials were placed.)
            private.record(origin, &BTreeMap::new());
        }
    }

    /// The planet materials that the stored bricks of a grid hold, as block numbers.
    pub(crate) fn materials_in(&self, grid: &Grid) -> BTreeSet<u32> {
        let mut found = BTreeSet::new();
        let Some(channel) = self.placed.block_channel else {
            return found;
        };
        let is_a_material = |block: u32| self.placed.origins.contains_key(&block);
        for (_, brick) in grid.bricks() {
            let blocks = brick.channel(channel);
            // (The palette says whether there can be any, without looking at the voxels.)
            if blocks.may_hold(is_a_material) {
                found.extend(
                    blocks
                        .indices_where(is_a_material)
                        .into_iter()
                        .map(|index| blocks.get(index)),
                );
            }
        }
        found
    }

    /// Records every planet material that the world has stored bricks of: of the terrain of its levels and of the ships that are in memory. (A ship in a file was
    /// looked through when it was put there.)
    pub(crate) fn record_materials_in_stored_bricks(&mut self) {
        let mut found = BTreeSet::new();
        for (_, _, level) in self.levels() {
            found.extend(self.materials_in(&level.overrides));
        }
        for (_, ship) in self.grids().iter() {
            found.extend(self.materials_in(&ship.voxels));
        }
        for block in found {
            self.record_material_block(block);
        }
    }
}
