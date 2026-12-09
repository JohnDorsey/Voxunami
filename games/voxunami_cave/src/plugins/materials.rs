//! The materials in play (`docs/specs/procedural-materials-spec.md`, sections 4, 5 and 10): a planet's material that is mined or placed is recorded, its player is
//! told what it weighs the first time, and
//! `/dev_discover_material ID`, for testing, gives a block as if its player had mined it, making a material that does not exist yet first.
//!
//! It takes **any** id of the right shape, which nothing else may: a server otherwise accepts only the ids it made itself (the spec,
//! section 4). So it is a development command, to be gone or limited before anyone else plays.
//!
//! A rule cannot add a block from inside a tick, so a new material is only asked for here ([`server::ServerWorld::request_block`]): the host
//! that runs the server makes it between this tick and the next and tells every player (`game_shell::add_blocks`).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use game_shell::{PackageData, SharedPackage};
use namespaced_id::NamespacedId;
use player_presence::{SharedPresence, lock};
use plugin_host::{Argument, CommandClass, CommandSpec, Context, HandlerSpec, Plugin, Registrar};
use protocol::ClientId;

use super::block_editing::{BlockBroken, BlockPlaced};
use crate::items::{CREATIVE_ONLY, PLACEABLE, voxel_of};
use crate::materials::{hint, is_material};
use block_models::engine::DENSITY;

/// The command `/dev_discover_material`.
#[derive(Debug)]
pub struct MaterialsPlugin {
    package: SharedPackage,
    players: SharedPresence,
}

impl MaterialsPlugin {
    pub fn new(package: &SharedPackage, players: SharedPresence) -> Self {
        Self {
            package: package.clone(),
            players,
        }
    }
}

impl Plugin for MaterialsPlugin {
    fn id(&self) -> NamespacedId {
        "voxunami_cave:materials"
            .parse()
            .expect("constant identifier is valid")
    }

    fn depends_on(&self) -> Vec<NamespacedId> {
        [
            "player_presence:players",
            "voxunami_cave:block_editing",
            "voxunami_cave:items",
        ]
        .into_iter()
        .map(|id| id.parse().expect("constant identifier is valid"))
        .collect()
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        // A planet's material that someone takes is recorded from then on (a block that is no planet's material is not), which is also what lets its player be told
        // something of it. What each player has been told is kept while the server runs and not saved.
        let told = Arc::new(Mutex::new(Told::default()));
        let (package, mined) = (self.package.clone(), Arc::clone(&told));
        registrar.on::<BlockBroken>(
            HandlerSpec::new("voxunami_cave:record_a_mined_material"),
            move |event, context| taken(context, &package, &mined, event.client, event.block),
        );
        let package = self.package.clone();
        registrar.on::<BlockPlaced>(
            HandlerSpec::new("voxunami_cave:record_a_placed_material"),
            move |event, context| taken(context, &package, &told, event.client, event.block),
        );
        let package = self.package.clone();
        let players = std::sync::Arc::clone(&self.players);
        registrar.command(
            CommandSpec::new(
                "dev_discover_material",
                "for testing: gives you a block as if you had mined it, making a material first if there is none of that id; \
                 /dev_discover_material voxunami_cave:m and 32 hexadecimal digits",
            )
            // (open to everyone until the review of the dev commands before the first beta: the owner, 2026-11-30)
            .class(CommandClass::Change)
            .argument(Argument::rest("id").optional()),
            move |context, client, arguments| {
                let typed = arguments.rest(0).join(" ");
                let reply = discover(context, &package.package(), &players, client, &typed);
                context.reply(client, &reply);
            },
        );
    }
}

/// The players and the blocks of materials whose density each has been told.
type Told = BTreeSet<(ClientId, u32)>;

/// What follows from `client` having mined or placed a block of the number `block`: if it is a planet's material it is recorded, and if it is a material whose
/// density the server has, they are told it, the first time.
fn taken(
    context: &mut Context<'_>,
    package: &SharedPackage,
    told: &Mutex<Told>,
    client: ClientId,
    block: u32,
) {
    context.world().record_material_block(block);
    let package = package.package();
    let Some((identifier, density)) = density_of(&package, block) else {
        return;
    };
    let new = told
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((client, block));
    if new {
        context.reply(
            client,
            &format!("{identifier} has a density of {density} kilograms a cubic metre"),
        );
    }
}

/// The id and the density of the block of the number `block`, if the server keeps one for it to itself: if it is a generated material.
fn density_of(package: &PackageData, block: u32) -> Option<(&NamespacedId, i64)> {
    let (identifier, _) = package.blocks.get(block as usize)?;
    let density = package
        .server_only
        .get(identifier)?
        .iter()
        .find(|(property, _)| property.as_str() == DENSITY.id())?;
    Some((identifier, density.1))
}

/// Does what `/dev_discover_material TYPED` asks of `client` and returns what they are told. `blocks` is the server's package now.
fn discover(
    context: &mut Context<'_>,
    blocks: &PackageData,
    players: &SharedPresence,
    client: ClientId,
    typed: &str,
) -> String {
    let Ok(identifier) = typed.parse::<NamespacedId>() else {
        return hint(typed);
    };
    let defined = blocks
        .raw_of(&identifier)
        .filter(|raw| blocks.blocks[*raw as usize].1.is_some());
    let Some(raw) = defined else {
        if !is_material(&identifier) {
            return hint(typed);
        }
        context.world().request_block(identifier.clone());
        return format!(
            "you discovered {identifier}: it is the last block of your hotbar (press 1, then [, to choose it). In survival it cannot \
             be carried until the server is started again"
        );
    };
    if !blocks.blocks_with(&PLACEABLE).contains(&identifier) {
        return format!("{identifier} is not a block that can be held");
    }
    if blocks.blocks_with(&CREATIVE_ONLY).contains(&identifier) {
        return format!("{identifier} is of creative mode only: mining gives none");
    }
    // (The items there are are those of the blocks there were when the server started.)
    if context.world().catalog().items.get(&identifier).is_none() {
        return format!(
            "{identifier} is in your hotbar already. In survival it cannot be carried until the server is started again: it was made \
             after the server's list of items"
        );
    }
    mine(context, players, client, raw);
    format!(
        "you mined {identifier}: in survival it drops where you are and you pick it up; in creative it is in your hotbar already"
    )
}

/// Says that `client` has broken a block of the number `raw` where they are, so that what breaking a block does is done.
fn mine(context: &mut Context<'_>, players: &SharedPresence, client: ClientId, raw: u32) {
    let Some(player) = lock(players).entity_of(client) else {
        return;
    };
    let Some(pose) = context.entity(player).map(|entity| entity.pose) else {
        return;
    };
    context.emit(BlockBroken {
        client,
        grid: pose.grid,
        voxel: voxel_of(pose.position),
        block: raw,
    });
}
