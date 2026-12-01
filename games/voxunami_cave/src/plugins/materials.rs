//! The materials in play (`docs/specs/procedural-materials-spec.md`, sections 5 and 10): a planet's material that is mined or placed is recorded, and
//! `/dev_discover_material ID`, for testing, gives a block as if its player had mined it, making a material that does not exist yet first.
//!
//! It takes **any** id of the right shape, which nothing else may: a server otherwise accepts only the ids it made itself (the spec,
//! section 4). So it is a development command, to be gone or limited before anyone else plays.
//!
//! A rule cannot add a block from inside a tick, so a new material is only asked for here ([`server::ServerWorld::request_block`]): the host
//! that runs the server makes it between this tick and the next and tells every player (`game_shell::add_blocks`).

use game_shell::{PackageData, SharedPackage};
use namespaced_id::NamespacedId;
use player_presence::{SharedPresence, lock};
use plugin_host::{Argument, CommandSpec, Context, HandlerSpec, Plugin, Registrar};
use protocol::ClientId;

use super::block_editing::{BlockBroken, BlockPlaced};
use crate::items::{CREATIVE_ONLY, PLACEABLE, voxel_of};
use crate::materials::{hint, is_material};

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
        // A planet's material that someone takes is recorded from then on (a block that is no planet's material is not).
        registrar.on::<BlockBroken>(
            HandlerSpec::new("voxunami_cave:record_a_mined_material"),
            |event, context| context.world().record_material_block(event.block),
        );
        registrar.on::<BlockPlaced>(
            HandlerSpec::new("voxunami_cave:record_a_placed_material"),
            |event, context| context.world().record_material_block(event.block),
        );
        let package = self.package.clone();
        let players = std::sync::Arc::clone(&self.players);
        registrar.command(
            CommandSpec::new(
                "dev_discover_material",
                "for testing: gives you a block as if you had mined it, making a material first if there is none of that id; \
                 /dev_discover_material voxunami_cave:m and 32 hexadecimal digits",
            )
            .argument(Argument::rest("id").optional()),
            move |context, client, arguments| {
                let typed = arguments.rest(0).join(" ");
                let reply = discover(context, &package.package(), &players, client, &typed);
                context.reply(client, &reply);
            },
        );
    }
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
