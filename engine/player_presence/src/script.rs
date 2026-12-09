//! What scripts can read of a player: where they are, in what, which way they look and what they carry. Their own, and
//! with `engine:script.observe_other_players` anyone's.

use entities::Inventory;
use plugin_host::{
    Datum, Reading, Registrar, ScriptAttribute, Subject, Thing, is_planet, is_ship, planet_around,
    position_in_grid,
};
use protocol::EntityId;
use voxel_space::{GridId, LevelIndex, WorldPosition};

use crate::messages::PlayerPose;
use crate::plugin::{SharedPresence, lock};
use crate::presence::Presence;

/// A player's body as an attribute reads it.
struct Body {
    entity: EntityId,
    /// The grid the body is in: the root grid of a level, or a ship or planet the player is aboard.
    frame: GridId,
    /// Where they are in that grid, and their look angles.
    local: PlayerPose,
    /// The same, with the position in the level.
    placed: PlayerPose,
    level: LevelIndex,
}

fn body(presence: &Presence, reading: &Reading<'_>, thing: Thing) -> Result<Body, String> {
    let Thing::Player(key) = thing else {
        unreachable!("declared for players");
    };
    let absent = || "that player is not in the world yet".to_owned();
    let data = reading.world().data();
    let client = reading
        .client_of(key)
        .ok_or_else(|| "that player is not here".to_owned())?;
    let (frame, local, _) = presence.local_pose_of(data, client).ok_or_else(absent)?;
    Ok(Body {
        entity: presence.entity_of(client).ok_or_else(absent)?,
        frame,
        local,
        placed: presence.pose_of(data, client).ok_or_else(absent)?,
        level: presence.level_of(data, client),
    })
}

/// The ship a body is aboard, if it is aboard one.
fn ship(reading: &Reading<'_>, body: &Body) -> Option<GridId> {
    is_ship(reading.world().data(), body.frame).then_some(body.frame)
}

/// The planet a player is on or near, if any: the one they stand on, or the one whose sphere of influence they (or the
/// ship they are aboard) are in.
fn planet(reading: &Reading<'_>, body: &Body) -> Option<GridId> {
    let world = reading.world();
    let carried_by = match ship(reading, body) {
        Some(ship) => world.carrier_of(ship),
        None => world.carrier_of_entity(body.entity),
    };
    planet_around(
        world,
        body.level,
        body.placed.position,
        body.frame,
        carried_by,
    )
}

fn position_in_planet(reading: &Reading<'_>, body: &Body) -> Option<WorldPosition> {
    let planet = planet(reading, body)?;
    if planet == body.frame && is_planet(reading.world().data(), planet) {
        return Some(body.local.position);
    }
    position_in_grid(reading.world().data(), planet, body.placed.position)
}

fn inventory(reading: &Reading<'_>, body: &Body) -> Result<Datum, String> {
    let carried = reading
        .world()
        .entities()
        .get(body.entity)
        .ok_or_else(|| "that player is not in the world yet".to_owned())?
        .components
        .get::<Inventory>()
        .map_err(|error| format!("what that player carries cannot be read: {error}"))?;
    let slots = carried
        .as_ref()
        .map(|inventory| inventory.slots())
        .unwrap_or_default();
    Ok(Datum::List(
        slots
            .iter()
            .flatten()
            .map(|stack| {
                Datum::Tuple(vec![
                    Datum::Text(stack.item.to_string()),
                    Datum::Integer(i64::from(stack.count)),
                ])
            })
            .collect(),
    ))
}

/// Where a player is, as a script of theirs or of an observer reads it: for the plugins that show more of a player than
/// presence holds (how fast they go against what they are on).
#[derive(Clone, Copy, Debug)]
pub struct Whereabouts {
    pub position_in_level: WorldPosition,
    /// The ship they are aboard, if they are aboard one.
    pub ship: Option<GridId>,
    /// The planet they stand on or are near, if any.
    pub planet: Option<GridId>,
}

/// Where the player of an attribute is. The error is why it cannot be told now.
pub fn whereabouts(
    presence: &SharedPresence,
    reading: &Reading<'_>,
    thing: Thing,
) -> Result<Whereabouts, String> {
    let body = body(&lock(presence), reading, thing)?;
    Ok(Whereabouts {
        position_in_level: body.placed.position,
        ship: ship(reading, &body),
        planet: planet(reading, &body),
    })
}

type Of = fn(&Reading<'_>, &Body) -> Result<Datum, String>;

/// Declares every attribute of a player that presence holds. All are the player's own business: another needs the
/// permission to observe.
pub(crate) fn declare(registrar: &mut Registrar<'_>, presence: &SharedPresence) {
    let attributes: [(&'static str, &'static str, Of); 10] = [
        ("level", "the level they are in", |_, body| {
            Ok(Datum::Thing(Thing::Level(body.level)))
        }),
        (
            "position_in_level",
            "where they are in the level, aboard anything or not",
            |_, body| Ok(Datum::Position(body.placed.position)),
        ),
        ("voxel_in_level", "the voxel that place is in", |_, body| {
            Ok(Datum::Voxel(body.placed.position))
        }),
        (
            "ship",
            "the ship they are aboard, or None",
            |reading, body| {
                Ok(ship(reading, body).map_or(Datum::None, |ship| Datum::Thing(Thing::Ship(ship))))
            },
        ),
        (
            "position_in_ship",
            "where they are in the ship's own coordinates, or None",
            |reading, body| {
                Ok(match ship(reading, body) {
                    Some(_) => Datum::Position(body.local.position),
                    None => Datum::None,
                })
            },
        ),
        (
            "planet",
            "the planet they are on or near, or None",
            |reading, body| {
                Ok(planet(reading, body)
                    .map_or(Datum::None, |planet| Datum::Thing(Thing::Planet(planet))))
            },
        ),
        (
            "position_in_planet",
            "where they are in the planet's own coordinates, or None",
            |reading, body| {
                Ok(position_in_planet(reading, body).map_or(Datum::None, Datum::Position))
            },
        ),
        (
            "yaw",
            "which way they look, in radians round the upright",
            |_, body| Ok(Datum::Float(body.local.yaw)),
        ),
        ("pitch", "how far up they look, in radians", |_, body| {
            Ok(Datum::Float(body.local.pitch))
        }),
        (
            "inventory",
            "what they carry, as (item, count) for each slot that holds something",
            inventory,
        ),
    ];
    for (name, summary, read) in attributes {
        let presence = std::sync::Arc::clone(presence);
        registrar.script_attribute(
            ScriptAttribute::new(Subject::Player, name, summary),
            move |reading, thing| {
                let body = body(&lock(&presence), reading, thing)?;
                read(reading, &body)
            },
        );
    }
    // the other way round from a player's `planet`: the players that name a planet, as a level lists its own (the reader's
    // business, and with `engine:script.observe_other_players` everyone's)
    let presence = std::sync::Arc::clone(presence);
    registrar.script_attribute(
        ScriptAttribute::new(
            Subject::Planet,
            "players",
            "who is on or near it (all of them for who may observe other players, else the reader)",
        )
        .seen_by_anyone(),
        move |reading, thing| {
            let Thing::Planet(wanted) = thing else {
                unreachable!("declared for planets");
            };
            let presence = lock(&presence);
            let there = reading
                .connected_players()
                .into_iter()
                .filter(|&key| reading.may_observe_other_players() || reading.me() == Some(key))
                .filter(|&key| {
                    body(&presence, reading, Thing::Player(key))
                        .ok()
                        .is_some_and(|body| planet(reading, &body) == Some(wanted))
                });
            Ok(Datum::List(
                there.map(|key| Datum::Thing(Thing::Player(key))).collect(),
            ))
        },
    );
}
