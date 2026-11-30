//! Where the entries of the palette are, and which tables draw the meshes made with another: what lets a client keep its meshes when blocks
//! are appended while it runs (`docs/specs/package-replacement-spec.md`).

use proptest::prelude::*;

use super::*;
use crate::definition::{FacePictures, color_from_bytes};

const DOWN: FaceDirection = FaceDirection::NegativeY;
const EAST: FaceDirection = FaceDirection::PositiveX;

fn pictures(layer: usize) -> FacePictures {
    let tile = TileRef::new(0, layer).expect("a place among the pictures");
    FacePictures {
        top: tile,
        side: tile,
        bottom: tile,
    }
}

fn pictured(color: [f32; 3], layer: usize) -> BlockDefinition {
    BlockDefinition::cube(color)
        .with_texture("test:picture".parse().expect("an identifier"))
        .with_pictures(pictures(layer))
}

/// One block of every kind of thing that takes palette entries, or none, and every way a block is drawn.
fn kinds() -> Vec<Option<BlockDefinition>> {
    vec![
        Some(BlockDefinition::air()),
        Some(BlockDefinition::cube([0.5; 3])),
        Some(BlockDefinition::cube([0.5; 3]).with_state_colors(vec![[0.1; 3], [0.2; 3], [0.3; 3]])),
        Some(BlockDefinition::cube([0.4; 3]).with_face_colors(&[(EAST, [0.9, 0.8, 0.0])])),
        Some(BlockDefinition::cube([0.6; 3]).with_face_colors(&[(DOWN, [0.9, 0.8, 0.0])])),
        Some(pictured([0.2, 0.3, 0.4], 0)),
        Some(pictured([0.2, 0.3, 0.4], 1).with_face_colors(&[(EAST, [0.1, 0.0, 0.7])])),
        Some(
            pictured([0.7; 3], 2)
                .with_sight_through(true)
                .with_transparency(Transparency::Leaves),
        ),
        Some(BlockDefinition::cube([0.3; 3]).with_shapes(vec![
            Shape::full(),
            Shape::half(DOWN),
            Shape::stair(EAST),
        ])),
        None,
    ]
}

fn table_of(blocks: &[Option<BlockDefinition>]) -> BlockTable {
    let definitions: Vec<Option<&BlockDefinition>> = blocks.iter().map(Option::as_ref).collect();
    BlockTable::from_definitions(&definitions)
}

/// What the renderer's palette says of a material: its colour and the picture on it.
fn entry(table: &BlockTable, material: u32) -> ([f32; 3], u32) {
    (
        table.palette()[material as usize],
        table.palette_pictures()[material as usize],
    )
}

/// Every material a voxel of `block` can be drawn as, in any state and orientation and on any face.
fn materials_of(table: &BlockTable, block: u32) -> Vec<u32> {
    let mut materials = Vec::new();
    for state in 0..8 {
        materials.push(table.material_of(block, state));
        for orientation in 0..ORIENTATION_COUNT as u32 {
            materials.extend(
                FaceDirection::ALL
                    .map(|face| table.material_of_face(block, state, orientation, face)),
            );
        }
    }
    materials
}

/// That `longer` draws every block of `shorter` with the same material numbers, and has the same entries at them.
fn assert_draws_the_same(shorter: &BlockTable, longer: &BlockTable) {
    for block in 0..shorter.block_count() as u32 {
        let materials = materials_of(shorter, block);
        assert_eq!(materials, materials_of(longer, block), "block {block}");
        for material in materials {
            assert_eq!(
                entry(shorter, material),
                entry(longer, material),
                "block {block}, material {material}"
            );
        }
    }
}

#[test]
fn a_block_is_drawn_as_its_own_number_and_what_else_there_is_to_draw_comes_after_the_room_for_blocks()
 {
    let table = table_of(&kinds());
    let count = kinds().len();
    let (palette, words) = (table.palette(), table.palette_pictures());
    assert_eq!(palette.len(), words.len());
    for block in 0..count as u32 {
        assert_eq!(palette[block as usize], table.color(block), "block {block}");
        assert_eq!(words[block as usize], 0, "block {block}");
    }
    // The room that no block has yet is the colour of what is unknown, so a number past the blocks draws as a missing one does.
    assert!(
        palette[count..BLOCK_COLOR_ROOM]
            .iter()
            .all(|&color| color == MISSING_BLOCK_COLOR)
    );
    assert!(words[count..BLOCK_COLOR_ROOM].iter().all(|&word| word == 0));
    // Block after block: the state colours of block 2 come first, then the face colour of block 3, which block 4 uses again.
    assert_eq!(
        palette[BLOCK_COLOR_ROOM..BLOCK_COLOR_ROOM + 4],
        [[0.1; 3], [0.2; 3], [0.3; 3], [0.9, 0.8, 0.0]]
    );
    assert_eq!(table.material_of(2, 1), BLOCK_COLOR_ROOM as u32 + 1);
    assert_eq!(
        table.material_of_face(3, 0, 0, EAST),
        BLOCK_COLOR_ROOM as u32 + 3
    );
    assert_eq!(
        table.material_of_face(4, 0, 0, DOWN),
        BLOCK_COLOR_ROOM as u32 + 3
    );
}

#[test]
fn a_table_that_draws_blocks_with_their_own_colour_alone_has_one_entry_for_each() {
    let table = table_of(&[
        Some(BlockDefinition::air()),
        Some(BlockDefinition::cube(color_from_bytes([10, 20, 30]))),
        None,
    ]);
    assert_eq!(table.palette().len(), 3);
    assert_eq!(table.palette_pictures(), [0; 3]);
}

#[test]
fn appending_any_block_leaves_the_others_drawn_as_they_were() {
    let all = kinds();
    for count in 0..=all.len() {
        let shorter = table_of(&all[..count]);
        for added in &all {
            let mut blocks = all[..count].to_vec();
            blocks.push(added.clone());
            let longer = table_of(&blocks);
            assert_draws_the_same(&shorter, &longer);
            assert!(
                longer.keeps_the_meshes_of(&shorter),
                "{count} and {added:?}"
            );
        }
    }
}

proptest! {
    #[test]
    fn appending_blocks_in_any_order_leaves_the_others_drawn_as_they_were(
        chosen in prop::collection::vec(0..kinds().len(), 0..14),
        split in 0..15usize,
    ) {
        let all = kinds();
        let blocks: Vec<Option<BlockDefinition>> = chosen.iter().map(|&kind| all[kind].clone()).collect();
        let shorter = table_of(&blocks[..split.min(blocks.len())]);
        let longer = table_of(&blocks);
        assert_draws_the_same(&shorter, &longer);
        prop_assert!(longer.keeps_the_meshes_of(&shorter));
    }
}

#[test]
fn a_block_that_is_drawn_or_shaped_otherwise_does_not_keep_the_meshes() {
    let slab = || vec![Shape::half(DOWN)];
    let cube = || BlockDefinition::cube([0.5; 3]);
    let ground = || vec![Some(BlockDefinition::air()), Some(pictured([0.5; 3], 3))];
    let table = |block: Option<BlockDefinition>| {
        let mut blocks = ground();
        blocks.push(block);
        table_of(&blocks)
    };
    let before = cube();
    let changes: [(&str, Option<BlockDefinition>); 10] = [
        ("another shape", Some(cube().with_shapes(slab()))),
        (
            "another state",
            Some(cube().with_shapes(vec![Shape::full(), Shape::half(DOWN)])),
        ),
        (
            "colours for its states",
            Some(cube().with_state_colors(vec![[0.1; 3]])),
        ),
        (
            "a colour on a face",
            Some(cube().with_face_colors(&[(EAST, [0.1; 3])])),
        ),
        ("a picture", Some(pictured([0.5; 3], 4))),
        ("sight through it", Some(cube().with_sight_through(true))),
        (
            "back faces",
            Some(cube().with_transparency(Transparency::Glass)),
        ),
        (
            "inner faces",
            Some(cube().with_transparency(Transparency::Leaves)),
        ),
        ("no cube and nothing instead", Some(BlockDefinition::air())),
        (
            "a stair",
            Some(cube().with_shapes(vec![Shape::stair(EAST)])),
        ),
    ];
    let old = table(Some(before.clone()));
    for (what, after) in changes {
        assert!(!table(after).keeps_the_meshes_of(&old), "{what}");
    }
    // A picture that moved to another place among the pictures, and one that is another block's now.
    let mut moved = ground();
    moved[1] = Some(pictured([0.5; 3], 5));
    moved.push(Some(before.clone()));
    assert!(
        !table_of(&moved).keeps_the_meshes_of(&old),
        "another picture"
    );
    // Fewer blocks than there were meshes of.
    assert!(
        !table_of(&ground()).keeps_the_meshes_of(&old),
        "a block gone"
    );
}

#[test]
fn a_change_that_no_mesh_holds_keeps_the_meshes() {
    let old = table_of(&[
        Some(BlockDefinition::air()),
        Some(BlockDefinition::cube([0.5; 3]).with_state_colors(vec![[0.1; 3], [0.2; 3]])),
        Some(pictured([0.5; 3], 0)),
        None,
    ]);
    // Colours are in the palette, which the renderer is given again, and light passing is the server's business.
    let new = table_of(&[
        Some(BlockDefinition::air()),
        Some(
            BlockDefinition::cube([0.9; 3])
                .with_state_colors(vec![[0.8; 3], [0.7; 3]])
                .with_light_through(true),
        ),
        Some(pictured([0.1; 3], 0)),
        // A block that was missing and is a plain cube now: the same shape and the same number.
        Some(BlockDefinition::cube([0.0; 3])),
    ]);
    assert!(new.keeps_the_meshes_of(&old));
    // The other way round too: a block that is missing now is drawn as a whole cube of its own number.
    assert!(old.keeps_the_meshes_of(&new));
    assert!(old.keeps_the_meshes_of(&old));
}

#[test]
fn when_the_blocks_outgrow_their_room_the_other_entries_move_and_the_meshes_are_made_again() {
    let plain = BlockDefinition::cube([0.5; 3]);
    let pictured = pictured([0.5; 3], 0);
    let appended = BlockDefinition::cube([0.25; 3]);
    // As many blocks as there is room for, one of them with a picture.
    let last = BLOCK_COLOR_ROOM as u32 - 1;
    let mut blocks: Vec<Option<&BlockDefinition>> = vec![Some(&plain); BLOCK_COLOR_ROOM - 1];
    blocks.push(Some(&pictured));
    let full = BlockTable::from_definitions(&blocks);
    let faces = |table: &BlockTable| table.face_materials(last, 0, 0).expect("it has pictures");
    assert!(
        faces(&full).iter().all(
            |&material| (BLOCK_COLOR_ROOM..2 * BLOCK_COLOR_ROOM).contains(&(material as usize))
        )
    );
    blocks.push(Some(&appended));
    let over = BlockTable::from_definitions(&blocks);
    assert!(
        faces(&over)
            .iter()
            .all(|&material| material as usize >= 2 * BLOCK_COLOR_ROOM)
    );
    assert!(!over.keeps_the_meshes_of(&full));
    assert_eq!(
        over.palette()[BLOCK_COLOR_ROOM],
        [0.25; 3],
        "its own colour"
    );
}

#[test]
fn appending_a_block_with_a_new_shape_leaves_the_numbers_of_the_shapes_that_stop_the_sun() {
    // The shapes are numbered for the renderer, and the occupancy of the bricks that are meshed holds the numbers.
    let old = table_of(&[
        Some(BlockDefinition::air()),
        Some(BlockDefinition::cube([0.5; 3])),
        Some(BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::half(DOWN)])),
    ]);
    let new = table_of(&[
        Some(BlockDefinition::air()),
        Some(BlockDefinition::cube([0.5; 3])),
        Some(BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::half(DOWN)])),
        Some(BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::stair(EAST)])),
    ]);
    assert!(new.keeps_the_meshes_of(&old));
    let slab = |table: &BlockTable| table.partial_sun_shape(table.model_of(2, 0, 0));
    assert_eq!(slab(&old), slab(&new));
    assert_eq!(
        old.shape_cells(),
        new.shape_cells()[..old.shape_cells().len()]
    );
}

#[test]
fn a_state_colour_more_changes_what_states_past_the_colours_are_drawn_as_and_the_meshes_are_made_again()
 {
    // A block of one shape, so a state is only a colour: state 2 is the first colour again until there is a third.
    let with = |colors: Vec<[f32; 3]>| {
        table_of(&[Some(
            BlockDefinition::cube([0.5; 3]).with_state_colors(colors),
        )])
    };
    let two = with(vec![[0.1; 3], [0.2; 3]]);
    let three = with(vec![[0.1; 3], [0.2; 3], [0.3; 3]]);
    assert_eq!(two.material_of(0, 0), three.material_of(0, 0));
    assert_ne!(two.material_of(0, 2), three.material_of(0, 2));
    assert!(!three.keeps_the_meshes_of(&two));
    assert!(!two.keeps_the_meshes_of(&three));
}

#[test]
fn a_missing_block_that_is_defined_before_a_slab_moves_the_number_of_the_slabs_shape_and_the_meshes_are_made_again()
 {
    // The block that was missing draws as before, a whole cube of its own number, but its shape now comes into the list before the slab's, and the
    // occupancy of the bricks with the slab in them holds the old number.
    let slab = BlockDefinition::cube([0.5; 3]).with_shapes(vec![Shape::half(DOWN)]);
    let cube = BlockDefinition::cube([0.5; 3]);
    let air = BlockDefinition::air();
    let old = BlockTable::from_definitions(&[Some(&air), None, Some(&slab)]);
    let new = BlockTable::from_definitions(&[Some(&air), Some(&cube), Some(&slab)]);
    let number = |table: &BlockTable| table.partial_sun_shape(table.model_of(2, 0, 0));
    assert_ne!(number(&old), number(&new));
    assert!(!new.keeps_the_meshes_of(&old));
}

#[test]
fn a_slab_turned_into_another_slab_with_the_same_number_does_not_keep_the_meshes() {
    // Each is the only shape of its table that is not a whole cube, so the two have one number: only the shapes themselves differ.
    let with = |shape: Shape| {
        table_of(&[
            Some(BlockDefinition::air()),
            Some(BlockDefinition::cube([0.5; 3]).with_shapes(vec![shape])),
        ])
    };
    let (bottom, top) = (
        with(Shape::half(DOWN)),
        with(Shape::half(FaceDirection::PositiveY)),
    );
    let number = |table: &BlockTable| table.partial_sun_shape(table.model_of(1, 0, 0));
    assert_eq!(number(&bottom), number(&top));
    assert!(!top.keeps_the_meshes_of(&bottom));
}
