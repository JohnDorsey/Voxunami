//! Telling clients of materials (`docs/specs/procedural-materials-spec.md`, section 4): two ways, and each client is told each thing once.
//!
//! - **A planet's set**, when the client's body comes near the planet. How near is the server's to say ([`crate::ServerConfig::material_set_distance`]): what a
//!   client asks to watch, and from where it looks, say nothing.
//! - **A material met**, the first time the client is shown a block of one whose traits it does not have: in a brick, in an edit, as a dropped item, or in a picture
//!   of a plugin's own ([`crate::ServerWorld::show_blocks`]). No planet is named.

use std::collections::{BTreeMap, BTreeSet};

use entities::ItemStack;
use namespaced_id::NamespacedId;
use protocol::{ClientId, MAXIMUM_MATERIAL_SLOTS, Message, ServerMessage, ShownMaterial};
use voxel_grid::ChannelIndex;
use voxel_space::{LevelIndex, WorldPosition};
use world_storage::{DescribedMaterial, MaterialGenerator, WorldData};

use crate::server_world::ServerWorld;

/// What a client has been told of materials.
#[derive(Debug, Default)]
pub(crate) struct ToldMaterials {
    /// The planets whose sets it has.
    planets: BTreeSet<NamespacedId>,
    /// The materials whose traits it has, by the numbers of their blocks.
    blocks: BTreeSet<u32>,
}

/// The messages that tell `client` the materials of the planets its body is within `distance` voxels of and that it has not been told. The distance is from the
/// planet's solid core, or its centre for a planet with none. Nothing for a client with no body.
pub(crate) fn planet_materials_near(
    world: &ServerWorld,
    client: ClientId,
    distance: f64,
    told: &mut ToldMaterials,
) -> Vec<ServerMessage> {
    let data = world.data();
    if data.planet_materials().len() == told.planets.len() {
        return Vec::new();
    }
    let Some((level, position)) = body_of(world, client) else {
        return Vec::new();
    };
    let generators = data.main().terrain.generators();
    let mut messages = Vec::new();
    for (planet, materials) in data.planet_materials() {
        if told.planets.contains(planet) {
            continue;
        }
        let Some(number) = generators.runtime_id(planet) else {
            continue;
        };
        let core = generators
            .entry(number)
            .and_then(|entry| entry.content())
            .and_then(|generator| generator.solid_core())
            .map_or(0.0, |ball| ball.radius);
        // (The ground of a planet is a ship whose terrain the planet's generator makes.)
        let near = data.grids().iter().any(|(_, ship)| {
            ship.level == level
                && ship
                    .terrain
                    .is_some_and(|terrain| terrain.generator == number)
                && is_within(ship.pose.position, position, core + distance)
        });
        if !near {
            continue;
        }
        // (A world places a planet's materials only after its generator of materials is kept for it.)
        let Some(generator) = data
            .private_world()
            .and_then(|private| private.generator_of(planet))
        else {
            continue;
        };
        told.planets.insert(planet.clone());
        let version = generator.version;
        messages.push(ServerMessage::PlanetMaterials {
            planet: planet.clone(),
            generator: generator.name.clone(),
            version: [version.major, version.minor, version.patch],
            slots: materials
                .iter()
                .map(|material| {
                    let number = data.described_material_number(material);
                    told.blocks.extend(number);
                    ShownMaterial {
                        material: material.clone(),
                        traits: number
                            .and_then(|number| data.described_material(number))
                            .map_or_else(Vec::new, |described| described.traits.clone()),
                    }
                })
                .collect(),
        });
    }
    messages
}

/// The messages that tell `client` the traits of the materials that it is shown this tick, by `messages` (those it is about to be sent) or by a plugin, and that
/// it has not been told: one message for each generator of materials and version, its materials in the order of their ids (more than one if there are too many).
pub(crate) fn materials_met(
    world: &ServerWorld,
    client: ClientId,
    messages: &[ServerMessage],
    told: &mut ToldMaterials,
) -> Vec<ServerMessage> {
    let data = world.data();
    let Some(channel) = data.described_materials_channel() else {
        return Vec::new();
    };
    let mut met = BTreeSet::new();
    let mut meet = |number: u32| {
        if data.described_material(number).is_some() && !told.blocks.contains(&number) {
            met.insert(number);
        }
    };
    for message in messages {
        shown_by(data, channel, message, &mut meet);
    }
    world.blocks_shown_to(client).for_each(&mut meet);
    told.blocks.extend(&met);

    let mut by_generator: BTreeMap<(&NamespacedId, [u32; 3]), BTreeMap<_, _>> = BTreeMap::new();
    for number in met {
        let DescribedMaterial {
            material,
            generator: MaterialGenerator { name, version },
            traits,
        } = data.described_material(number).expect("just found");
        by_generator
            .entry((name, [version.major, version.minor, version.patch]))
            .or_default()
            .insert(material, traits);
    }
    let mut told_of = Vec::new();
    for ((generator, version), materials) in by_generator {
        let shown: Vec<ShownMaterial> = materials
            .into_iter()
            .map(|(material, traits)| ShownMaterial {
                material: material.clone(),
                traits: traits.clone(),
            })
            .collect();
        told_of.extend(shown.chunks(MAXIMUM_MATERIAL_SLOTS).map(|materials| {
            ServerMessage::MaterialsMet {
                generator: generator.clone(),
                version,
                materials: materials.to_vec(),
            }
        }));
    }
    told_of
}

/// Calls `meet` with the numbers of the blocks that `message` shows a client and that may be materials. `channel` holds the blocks.
fn shown_by(
    data: &WorldData,
    channel: ChannelIndex,
    message: &ServerMessage,
    meet: &mut impl FnMut(u32),
) {
    let is_a_material = |block: u32| data.described_material(block).is_some();
    // A dropped item is shown as a small block of what it is.
    let items = |components: &[(NamespacedId, Vec<u8>)], meet: &mut dyn FnMut(u32)| {
        components
            .iter()
            .filter(|(kind, _)| *kind == ItemStack::kind())
            .filter_map(|(_, bytes)| ItemStack::decode(bytes).ok())
            .filter_map(|stack| data.described_material_number(&stack.item))
            .for_each(meet);
    };
    // (Every kind of message is named here, so that a new one has to be looked at.)
    match message {
        ServerMessage::BrickContents { contents, .. } => {
            let blocks = contents.channel(channel);
            // (The palette says whether there can be any, without looking at the voxels.)
            if blocks.may_hold(is_a_material) {
                for index in blocks.indices_where(is_a_material) {
                    meet(blocks.get(index));
                }
            }
        }
        ServerMessage::VoxelEdits { changes, .. } => {
            for change in changes {
                if usize::from(change.channel) == channel.get() {
                    meet(change.value);
                }
            }
        }
        ServerMessage::EntitiesSpawned(entities) => {
            for entity in entities {
                items(&entity.components, meet);
            }
        }
        ServerMessage::EntitiesChanged(changes) => {
            for change in changes {
                items(&change.components, meet);
            }
        }
        // These show no block. A plugin's own message that does says so with `ServerWorld::show_blocks`, and a planet's set is told by itself.
        ServerMessage::Welcome(_)
        | ServerMessage::InterestChanged { .. }
        | ServerMessage::GameMessage { .. }
        | ServerMessage::TickCompleted { .. }
        | ServerMessage::Disconnected { .. }
        | ServerMessage::CommandReply { .. }
        | ServerMessage::Chat { .. }
        | ServerMessage::EntitiesDespawned(_)
        | ServerMessage::Challenge { .. }
        | ServerMessage::GridsSpawned(_)
        | ServerMessage::GridsChanged(_)
        | ServerMessage::GridsDespawned(_)
        | ServerMessage::GridRails(_)
        | ServerMessage::SkyDateSet { .. }
        | ServerMessage::TimeRateSet { .. }
        | ServerMessage::PackageReplaced { .. }
        | ServerMessage::Packs { .. }
        | ServerMessage::PackChunk { .. }
        | ServerMessage::PlanetMaterials { .. }
        | ServerMessage::MaterialsMet { .. } => {}
    }
}

/// Where a client's body is: the level and the place in it, aboard a ship or not.
fn body_of(world: &ServerWorld, client: ClientId) -> Option<(LevelIndex, WorldPosition)> {
    let entity = world.entities().get(world.client_focus(client)?)?;
    let pose = entity.pose;
    if let Some(level) = pose.grid.root_level() {
        return Some((level, pose.position));
    }
    let ship = world.data().grids().get(pose.grid)?;
    Some((ship.level, ship.pose.local_to_world(pose.position)?))
}

/// Whether two places are no more than `reach` voxels apart.
fn is_within(first: WorldPosition, second: WorldPosition, reach: f64) -> bool {
    let apart = first.displacement_to(second).in_voxels();
    apart.iter().map(|along| along * along).sum::<f64>() <= reach * reach
}

#[cfg(test)]
mod tests;
