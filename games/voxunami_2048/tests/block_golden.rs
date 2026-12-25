//! What Voxunami 2048's blocks are, pinned before the blocks move out of Rust into data (`block-textures-spec.md`, step 0): their numbers, the bytes of the
//! package a client is sent, and what the block table answers for each block.
//!
//! The bytes and the table may move only in a step the spec names, and that step lists the pins it moved. If a pin here fails, the description
//! says which block and which answer changed.

use block_models::snapshot::{describe_blocks, fnv_hash};
use game_shell::GameContent;
use voxunami_2048::content::Content2048;

fn names_of_the_blocks(content: &Content2048) -> Vec<String> {
    content
        .package_data()
        .blocks
        .iter()
        .map(|(identifier, _)| identifier.to_string())
        .collect()
}

#[test]
fn game_2048_numbers_its_blocks_as_it_always_did() {
    assert_eq!(names_of_the_blocks(&Content2048::new()), PINNED_NAMES);
}

#[test]
fn the_package_2048_sends_has_its_pinned_bytes() {
    let bytes = Content2048::new().package_data().encode();
    assert_eq!(
        (bytes.len(), fnv_hash(&bytes)),
        PINNED_PACKAGE,
        "the bytes of Voxunami 2048's package moved"
    );
}

#[test]
fn what_the_block_table_says_of_each_2048_block_is_pinned() {
    let content = Content2048::new();
    let table = content
        .package_data()
        .block_table()
        .expect("Voxunami 2048's package makes a table");
    let described = describe_blocks(&table, &names_of_the_blocks(&content));
    assert_eq!(
        described.lines().collect::<Vec<_>>(),
        PINNED_TABLE,
        "what Voxunami 2048's block table says moved"
    );
}

/// The identifiers of the blocks in the order of their numbers, as they were on 2026-11-07.
const PINNED_NAMES: &[&str] = &[
    "voxunami_2048:air",
    "voxunami_2048:stone",
    "voxunami_2048:ice",
    "voxunami_2048:spring_ice",
];

/// (the length, the hash) of `PackageData::encode` as it was on 2026-11-08: 8 bytes longer than on 2026-11-07, the two bytes each of its 4 definitions gained (whether light passes
/// through the block, and its transparency mode).
/// Moved on 2026-11-09 from (3172, 5_571_293_878_941_785_938) by the declaration of `engine:joint_face`, which every game's package carries: 198 bytes (worked out from Cave's, where it was
/// measured, before the run, and then seen: 3,172 to 3,370).
/// Moved on 2026-11-25 by the declaration of `engine:hinge_face` (the dev hinge joint), which every game's package carries: 210 bytes, measured in all three games (3,370 to 3,580 here; Cave's package grew by
/// these and its new block). The table is the same: a block with no hinge is described as it was.
/// `engine:hinge_face` became `engine:joint_line_face` with a new doc line (the dev axle joint, 2026-11-25): 24 bytes more in every game's package.
/// Blocks that grip differently (2026-12-04): the engine declares `engine:friction`, so the package is 114 bytes longer, 3,604 to 3,718, and so is the stream of
/// `golden_session.rs`; the saved world's hash and what the table says of the blocks did not move. Control: with the declaration alone taken out, every pin of the
/// three games was the old one again.
/// Bounce (2026-12-06): the engine declares `engine:restitution`, so the package is 153 bytes longer, 3,718 to 3,871, and so is the stream of `golden_session.rs`; the saved world's hash and what the table says of the blocks did not move. Control: with the declaration alone taken out, every pin of the three games was the old one again.
/// Moved on 2026-12-08 from (3871, 2_984_543_153_880_396_322) by the declaration of `engine:strength`, which every game's package carries. Control, run: with the declaration taken out, the old value came back.
/// Screen files in the package (2026-12-08): a game with no screens says so in 2 bytes, predicted from the files before the run: the package is 3,871 to 3,873. The saved world's hash did not move.
/// Languages in the package (2026-12-08): the count of them is one byte more (none yet).
/// Squishy blocks (2026-12-10): the engine declares the four `engine:squish_*` properties, so the package is 596 bytes longer, 4,051 to 4,647, and so is the stream of `golden_session.rs`; the saved world's hash and what the table says of the blocks did not move. Control: with the declarations alone taken out, every pin of the three games was the old one again.
// 2026-12-11: the package moved from 13_855_806_500_580_768_380 by the description of `engine:squish_depth` (at most 900, was 500), which every game's package carries. Control, run: with the old text and depth put back, the old pins passed.
// 2026-12-11 (squishy blocks, phase 5): the declarations of `engine:squish_slow_return`, `squish_firming` and `squish_crumple` make the package 440 bytes longer in every game and move the stream's hash; the saved world's hash did not move. Control, run: with the three taken out, the old pins passed.
// Bodies seen from far off (2026-12-22): one byte more, the count of the bodies' looks (none). **Control, run:** with the list taken out of the bytes, the old pins passed.
const PINNED_PACKAGE: (usize, u64) = (5088, 3_300_295_640_537_184_439);

/// Moved on 2026-11-09 by the new word `joint none` in every line (the dev ball joint, `decisions/joints-and-cars.md`, step 2): the behaviour digests are of text that has the word, and
/// the control is that the old text, with the word taken out, has the old digest for every block (4 of 4) and the palette line is as it was.
///
/// **Material numbers moved on 2026-11-30, and nothing a block is or looks like** (`docs/specs/package-replacement-spec.md`, "Appended blocks keep the meshes"): what a block draws besides its
/// own colour begins at 4,096 (`BLOCK_COLOR_ROOM`), block after block, and no longer right after the last block, so that appending a block moves no number. The face numbers, the behaviour
/// digests (they are of text that has the numbers) and the palette line moved (187 to 4279 entries, of which the room for blocks is the difference). Checked before re-pinning: for every block,
/// state, orientation and face, the colour and the picture drawn, the shape, the flags and the number of a shape that stops the sun were identical to what they were.
const PINNED_TABLE: &[&str] = &[
    " 0 voxunami_2048:air: colour #000000, 1 states, state 0 faces [0 0 0 0 0 0], front none, axis none, docking none, joint none, placement Fixed, behaviour 67ba0384e7f1d7a0",
    " 1 voxunami_2048:stone: colour #b3b3b3, 1 states, state 0 faces [4096 4096 4096 4096 4096 4096], front none, axis none, docking none, joint none, placement Fixed, behaviour edaa6a8531ea7df5",
    " 2 voxunami_2048:ice: colour #c6d2d9, 1 states, state 0 faces [4157 4157 4157 4157 4157 4157], front none, axis none, docking none, joint none, placement Fixed, behaviour 43ab5eb8dff9bcdd",
    " 3 voxunami_2048:spring_ice: colour #d9cfac, 1 states, state 0 faces [4218 4218 4218 4218 4218 4218], front none, axis none, docking none, joint none, placement Fixed, behaviour 8484779e90b886a5",
    "palette: 4279 colours, digest 437bfcdc3a7d3b5c, pictures 0 on it, digest 9b31e42c2d8de8d5",
];
