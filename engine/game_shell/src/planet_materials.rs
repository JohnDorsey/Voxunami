//! The materials of a world's planets, made when the world is opened to be run (`docs/specs/procedural-materials-spec.md`, sections 2, 3 and 7): the world's secret is
//! started if it has none, each planet keeps the generator of materials it was first given, the secret says the id of each slot, the game makes a block of each, and
//! the planet's terrain generator is told which blocks to place. Done before the server is made, so that the blocks are in the package every client is welcomed with.

use namespaced_id::NamespacedId;
use secret_derivation::WorldSecret;
use world_storage::{MaterialOrigin, PlanetWithSlots, WorldData};

use crate::definition::GameContent;

/// Makes and places the materials of every planet of `world` whose terrain generator has slots, and returns how many planets have them now. None are made by a game
/// that has no generator of materials, in a world without its private file, or for a planet whose own generator of materials this program does not have.
pub fn place_planet_materials<Content: GameContent>(
    content: &mut Content,
    world: &mut WorldData,
) -> Result<usize, String> {
    let Some(generator) = content.material_generator() else {
        return Ok(0);
    };
    let planets = world.planets_with_material_slots();
    if planets.is_empty() {
        return Ok(0);
    }
    // (A world told to run without its private file has no secret to ask: its planets are plain ground.)
    let Ok(private) = world.private_world_or_start(WorldSecret::generate) else {
        return Ok(0);
    };
    let mut wanted: Vec<(PlanetWithSlots, Vec<NamespacedId>)> = Vec::new();
    for planet in planets {
        let kept = private.pin_generator(&planet.planet, &generator);
        // (An id says which pack makes its material: another's is not this program's to make.)
        if kept.name != generator.name {
            continue;
        }
        let ids = (0..planet.slots)
            .map(|slot| {
                private
                    .material(&MaterialOrigin {
                        planet: planet.planet.clone(),
                        slot,
                    })
                    .expect("the planet has a generator")
                    .0
            })
            .collect();
        wanted.push((planet, ids));
    }
    // The blocks are made in the order of their ids, which says nothing of which planet they are of: made planet after planet, their numbers would.
    let mut every: Vec<NamespacedId> = wanted.iter().flat_map(|(_, ids)| ids.clone()).collect();
    every.sort();
    content.define_blocks(&every);

    let data = content.package_data();
    let channels = data
        .view_channels(world.main().overrides.layout())
        .map_err(|error| error.to_string())?;
    let mut placed = 0;
    for (planet, ids) in wanted {
        // (A game that makes no block of an id it was given has nothing to place there.)
        let numbered: Option<Vec<(NamespacedId, u32)>> = ids
            .into_iter()
            .map(|id| {
                let number = data.raw_of(&id)?;
                data.blocks[number as usize].1.as_ref()?;
                Some((id, number))
            })
            .collect();
        let Some(materials) = numbered else {
            continue;
        };
        if world.place_planet_materials(&planet, &materials, channels.blocks) {
            placed += 1;
        }
    }
    Ok(placed)
}
