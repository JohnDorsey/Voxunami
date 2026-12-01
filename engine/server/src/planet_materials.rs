//! Telling clients the materials of planets (`docs/specs/procedural-materials-spec.md`, section 4): a client is told a planet's set, once, when its body comes near the
//! planet. How near is the server's to say ([`crate::ServerConfig::material_set_distance`]): what a client asks to watch, and from where it looks, say nothing.

use std::collections::BTreeSet;

use namespaced_id::NamespacedId;
use protocol::{ClientId, MaterialSlot, ServerMessage};
use voxel_space::{LevelIndex, WorldPosition};

use crate::server_world::ServerWorld;

/// The messages that tell `client` the materials of the planets its body is within `distance` voxels of and that it has not been told (which are added to `told`). The
/// distance is from the planet's solid core, or its centre for a planet with none. Nothing for a client with no body.
pub(crate) fn planet_materials_near(
    world: &ServerWorld,
    client: ClientId,
    distance: f64,
    told: &mut BTreeSet<NamespacedId>,
) -> Vec<ServerMessage> {
    let data = world.data();
    if data.planet_materials().len() == told.len() {
        return Vec::new();
    }
    let Some((level, position)) = body_of(world, client) else {
        return Vec::new();
    };
    let generators = data.main().terrain.generators();
    let mut messages = Vec::new();
    for (planet, materials) in data.planet_materials() {
        if told.contains(planet) {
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
        told.insert(planet.clone());
        let version = generator.version;
        messages.push(ServerMessage::PlanetMaterials {
            planet: planet.clone(),
            generator: generator.name.clone(),
            version: [version.major, version.minor, version.patch],
            slots: materials
                .iter()
                .map(|material| MaterialSlot {
                    material: material.clone(),
                    traits: Vec::new(),
                })
                .collect(),
        });
    }
    messages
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
mod tests {
    use voxel_space::BrickCoordinate;

    use super::*;

    #[test]
    fn two_places_are_within_a_reach_when_they_are_no_farther_apart_than_it() {
        let at = |x: f64, y: f64| WorldPosition::new(BrickCoordinate::ORIGIN, [x, y, 0.0]);
        assert!(is_within(at(0.0, 0.0), at(3.0, 4.0), 5.0));
        assert!(!is_within(at(0.0, 0.0), at(3.0, 4.0), 4.999));
        // (A planet a long way off, past what single precision holds.)
        let far = WorldPosition::new(BrickCoordinate::new(1 << 60, 0, 0), [0.0; 3]);
        assert!(!is_within(far, at(0.0, 0.0), 1.0e9));
        assert!(is_within(far, far, 0.0));
    }
}
