//! Telling the materials a client is shown: what shows one, that each is told once and with no planet, and how many at a time.

use std::sync::Arc;

use entities::ItemStack;
use protocol::{
    EntityChange, EntityId, EntityState, Message, ServerMessage, ShownMaterial, VoxelChange,
};
use voxel_grid::{Brick, ChannelIndex};
use voxel_space::{BrickCoordinate, EntityPose, GridId, LocalVoxelIndex, Orientation};
use world_storage::test_support::{Game, Plugin, id, main_level_id};
use world_storage::{DescribedMaterial, GeneratorVersion, MaterialGenerator, WorldData};

use super::*;

const CLIENT: ClientId = ClientId::new(1);
const OTHER: ClientId = ClientId::new(2);

/// A world with a channel of blocks, and nothing described yet.
fn world() -> (ServerWorld, ChannelIndex) {
    let game = Game::new(&[Plugin::BaseBlocks]);
    let level = game.new_level("base_terrain:flat_v1");
    let channel = level
        .overrides
        .layout()
        .channel_index(&id("core:block"))
        .unwrap();
    let data = WorldData::new(1, main_level_id(), level);
    (ServerWorld::new(data, Arc::default()), channel)
}

fn generator(name: &str) -> MaterialGenerator {
    MaterialGenerator {
        name: id(name),
        version: GeneratorVersion {
            major: 1,
            minor: 2,
            patch: 3,
        },
    }
}

fn material(number: u32) -> NamespacedId {
    id(&format!("a:m{number:04}"))
}

/// What is said of the material of block number `number`.
fn traits(number: u32) -> Vec<(NamespacedId, i64)> {
    vec![(id("a:shine"), i64::from(number))]
}

fn describe(world: &mut ServerWorld, channel: ChannelIndex, number: u32, by: &str) {
    world.data.describe_material(
        number,
        channel,
        DescribedMaterial {
            material: material(number),
            generator: generator(by),
            traits: traits(number),
        },
    );
}

/// A brick with these blocks in its first voxels.
fn brick(world: &ServerWorld, channel: ChannelIndex, blocks: &[u32]) -> ServerMessage {
    let mut contents = Brick::new(world.data().main().overrides.layout());
    for (x, &block) in blocks.iter().enumerate() {
        contents.set(channel, LocalVoxelIndex::new(x as u8, 0, 0), block);
    }
    ServerMessage::BrickContents {
        grid: GridId::MAIN,
        brick: BrickCoordinate::ORIGIN,
        contents: Arc::new(contents),
    }
}

fn edit(changes: &[(u16, u32)]) -> ServerMessage {
    ServerMessage::VoxelEdits {
        grid: GridId::MAIN,
        brick: BrickCoordinate::ORIGIN,
        changes: changes
            .iter()
            .map(|&(channel, value)| VoxelChange {
                voxel: LocalVoxelIndex::new(0, 0, 0),
                channel,
                value,
            })
            .collect(),
        resulting_digest: 0,
    }
}

/// The ids of the materials told, with the traits checked to be theirs, one list for each message.
fn told_of(messages: &[ServerMessage]) -> Vec<Vec<NamespacedId>> {
    messages
        .iter()
        .map(|message| {
            let ServerMessage::MaterialsMet { materials, .. } = message else {
                panic!("not materials met: {message:?}");
            };
            materials
                .iter()
                .map(
                    |ShownMaterial {
                         material,
                         traits: found,
                     }| {
                        let number = material.name()[1..].parse().unwrap();
                        assert_eq!(*found, traits(number));
                        material.clone()
                    },
                )
                .collect()
        })
        .collect()
}

fn materials(numbers: &[u32]) -> Vec<NamespacedId> {
    numbers.iter().map(|&number| material(number)).collect()
}

#[test]
fn a_block_of_a_material_in_a_brick_or_an_edit_tells_of_it_once() {
    let (mut world, channel) = world();
    let block_channel = u16::try_from(channel.get()).unwrap();
    let mut told = ToldMaterials::default();
    let shown = [brick(&world, channel, &[3, 7, 7, 9])];
    // Nothing is described, so nothing is looked for.
    assert_eq!(materials_met(&world, CLIENT, &shown, &mut told), []);

    for number in [7, 9, 11, 12] {
        describe(&mut world, channel, number, "a:rocks");
    }
    let shown = [
        brick(&world, channel, &[3, 9, 7, 7]),
        // A change of another channel to the same number shows nothing; of the block channel, it does.
        edit(&[
            (block_channel + 1, 12),
            (block_channel, 11),
            (block_channel, 4),
        ]),
    ];
    let messages = materials_met(&world, CLIENT, &shown, &mut told);
    assert_eq!(told_of(&messages), [materials(&[7, 9, 11])]);
    let ServerMessage::MaterialsMet {
        generator, version, ..
    } = &messages[0]
    else {
        panic!("materials met");
    };
    assert_eq!((generator, *version), (&id("a:rocks"), [1, 2, 3]));

    // Told once; what is new is told by itself.
    assert_eq!(materials_met(&world, CLIENT, &shown, &mut told), []);
    let more = [brick(&world, channel, &[7, 12])];
    assert_eq!(
        told_of(&materials_met(&world, CLIENT, &more, &mut told)),
        [materials(&[12])]
    );
    // Each client has been told its own.
    let mut other = ToldMaterials::default();
    assert_eq!(
        told_of(&materials_met(&world, OTHER, &more, &mut other)),
        [materials(&[7, 12])]
    );
}

#[test]
fn a_dropped_item_of_a_material_tells_of_it() {
    let (mut world, channel) = world();
    describe(&mut world, channel, 7, "a:rocks");
    describe(&mut world, channel, 9, "a:rocks");
    let stack = |item: NamespacedId| (ItemStack::kind(), ItemStack::new(item, 2).encode());
    let spawned = ServerMessage::EntitiesSpawned(vec![EntityState {
        id: EntityId::new(1),
        kind: id("a:dropped"),
        pose: EntityPose::new(
            GridId::MAIN,
            WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]),
            Orientation::IDENTITY,
        ),
        components: vec![stack(material(7)), stack(id("a:stone"))],
    }]);
    let changed = ServerMessage::EntitiesChanged(vec![EntityChange {
        id: EntityId::new(1),
        pose: None,
        components: vec![stack(material(9))],
    }]);
    let mut told = ToldMaterials::default();
    assert_eq!(
        told_of(&materials_met(&world, CLIENT, &[spawned], &mut told)),
        [materials(&[7])]
    );
    assert_eq!(
        told_of(&materials_met(&world, CLIENT, &[changed], &mut told)),
        [materials(&[9])]
    );
}

#[test]
fn what_a_plugin_says_it_showed_a_client_is_told_to_that_client() {
    let (mut world, channel) = world();
    describe(&mut world, channel, 7, "a:rocks");
    world.show_blocks(CLIENT, [3, 7, 7, 8]);
    assert_eq!(world.shown.len(), 1, "only materials are kept");
    let mut told = ToldMaterials::default();
    let mut other = ToldMaterials::default();
    assert_eq!(materials_met(&world, OTHER, &[], &mut other), []);
    assert_eq!(
        told_of(&materials_met(&world, CLIENT, &[], &mut told)),
        [materials(&[7])]
    );
}

#[test]
fn materials_are_told_by_the_generator_that_made_them_and_no_more_at_a_time_than_a_message_holds() {
    let (mut world, channel) = world();
    let many = u32::try_from(MAXIMUM_MATERIAL_SLOTS).unwrap() + 3;
    for number in 100..100 + many {
        describe(&mut world, channel, number, "a:rocks");
    }
    describe(&mut world, channel, 5, "b:ores");
    world.show_blocks(CLIENT, (100..100 + many).chain([5]));
    let messages = materials_met(&world, CLIENT, &[], &mut ToldMaterials::default());
    let lists = told_of(&messages);
    assert_eq!(
        lists.iter().map(Vec::len).collect::<Vec<_>>(),
        [MAXIMUM_MATERIAL_SLOTS, 3, 1]
    );
    let all: Vec<NamespacedId> = lists[..2].concat();
    assert_eq!(all, materials(&(100..100 + many).collect::<Vec<_>>()));
    assert_eq!(lists[2], materials(&[5]));
    for message in &messages {
        assert_eq!(
            ServerMessage::decode(&message.encode()).as_ref(),
            Ok(message)
        );
    }
}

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
