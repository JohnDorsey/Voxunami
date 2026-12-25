//! A whole scripted session of Voxunami 2048, locked bit for bit: the stream of frames one player
//! receives (a replay file) and the saved world, hashed and pinned.
//!
//! The script uses fixed tick counts, never a settle that steps the server until the client's worker
//! threads are quiet (that number varies). A change to how the game's rules are put together must leave
//! the numbers as they are; if one must change on purpose, say why in the commit, and take it on
//! Windows and on Linux, where it must agree to the bit.

use game_shell::GameContent;
use game_shell::Identity;
use game_shell::files::record_connection;
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use protocol::Message;
use transport::Connection;
use voxel_space::{FaceDirection, VoxelCoordinate};
use voxunami_2048::content::Content2048;
use voxunami_2048::game::Game2048;
use voxunami_2048::material::Material;
use voxunami_2048::messages::PushRequest;
use voxunami_2048::numbered_block::NumberedBlock;
use voxunami_2048::tool::Tool;

const SEED: u64 = 2048;
const VIEW_RADIUS: i128 = 3;
/// Above the tallest hill the landscape makes.
const SKY: i128 = 100;

fn at(x: i128, y: i128, z: i128) -> VoxelCoordinate {
    VoxelCoordinate::new(x, y, z)
}

fn block(material: Material, exponent: u8) -> NumberedBlock {
    NumberedBlock::new(material, 1 << exponent)
}

/// The same plugins in another order: 0 as listed, 1 reversed, 2 rotated. The order must change nothing.
fn arranged(
    mut plugins: Vec<Box<dyn plugin_host::Plugin>>,
    arrangement: usize,
) -> Vec<Box<dyn plugin_host::Plugin>> {
    match arrangement {
        0 => {}
        1 => plugins.reverse(),
        _ => plugins.rotate_left(1),
    }
    plugins
}

/// FNV-1a over bytes: simple, and the same everywhere.
fn hash(bytes: &[u8]) -> u64 {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        state ^= u64::from(byte);
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    }
    state
}

type Player = Session<Box<dyn Connection>, Game2048>;

fn push(player: &mut Player, voxel: VoxelCoordinate, direction: FaceDirection, tool: Tool) {
    player.send_game_message(
        PushRequest::kind(),
        PushRequest {
            voxel,
            direction,
            tool,
        }
        .encode(),
    );
}

fn ticks(server: &mut server::Server, player: &mut Player, count: usize) {
    for _ in 0..count {
        server.step();
        player.advance().unwrap();
        // The player watches what is around where they are, as the window does every frame (and so is told of
        // the players there, themselves among them).
        let _ = player.update_view();
    }
}

fn session(name: &str, arrangement: usize) -> (u64, usize, u64) {
    let directory = std::env::temp_dir().join(format!(
        "voxunami_2048_golden_{}_{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("session.voxreplay");

    let content = Content2048::new();
    let mut world = content.new_world(SEED);
    let blocks = [
        // Two stones that merge, then a third equal one.
        (at(10, SKY, 10), block(Material::Stone, 2)),
        (at(10, SKY, 13), block(Material::Stone, 2)),
        (at(10, SKY, 16), block(Material::Stone, 3)),
        // Ice that coasts to spring ice, which bounces unequal blocks back.
        (at(20, SKY, 10), block(Material::Ice, 1)),
        (at(20, SKY, 15), block(Material::SpringIce, 4)),
        // A row of stones pushed along together.
        (at(30, SKY, 10), block(Material::Stone, 1)),
        (at(31, SKY, 10), block(Material::Stone, 2)),
        (at(32, SKY, 10), block(Material::Stone, 1)),
        // Blocks for the other tools.
        (at(40, SKY, 10), block(Material::Stone, 3)),
        (at(40, SKY, 12), block(Material::Stone, 1)),
        (at(46, SKY, 10), block(Material::Stone, 2)),
        (at(46, SKY, 12), block(Material::Stone, 2)),
        // Ice with a long clear run, which coasts as far as ice can.
        (at(38, SKY, 14), block(Material::Ice, 2)),
    ];
    for (voxel, numbered) in blocks {
        world
            .main_mut()
            .overrides
            .set(content.block_channel(), voxel, numbered.block_id());
        world
            .main_mut()
            .overrides
            .set(content.number_channel(), voxel, numbered.state());
    }
    let (mut server, connector) = game_shell::host::build_server_with_plugins::<Game2048>(
        &content,
        world,
        VIEW_RADIUS,
        arranged(
            <Game2048 as game_shell::GameDefinition>::plugins(&content),
            arrangement,
        ),
    )
    .unwrap();
    let occupied = |server: &server::Server| {
        blocks
            .iter()
            .filter(|(voxel, _)| {
                server
                    .world()
                    .main()
                    .overrides
                    .get(content.block_channel(), *voxel)
                    != 0
            })
            .count()
    };
    assert_eq!(occupied(&server), blocks.len());
    let connection = connector.connect().unwrap();
    let recorded = record_connection(connection, &path).unwrap();
    let start = camera_at([30.5, SKY as f64 + 2.0, 12.5], 0.0, 0.0);
    let mut player = Session::<_, Game2048>::connect(
        recorded,
        &Identity::from_secret([1; 32]),
        "player",
        Mode::Playing,
        VIEW_RADIUS,
        start,
        || {
            server.step();
        },
    )
    .unwrap();
    player.send_pose();
    ticks(&mut server, &mut player, 5);

    push(
        &mut player,
        at(10, SKY, 10),
        FaceDirection::PositiveZ,
        Tool::Double,
    );
    ticks(&mut server, &mut player, 20);
    push(
        &mut player,
        at(10, SKY, 13),
        FaceDirection::PositiveZ,
        Tool::Double,
    );
    ticks(&mut server, &mut player, 20);
    push(
        &mut player,
        at(20, SKY, 10),
        FaceDirection::PositiveZ,
        Tool::Double,
    );
    ticks(&mut server, &mut player, 40);
    push(
        &mut player,
        at(30, SKY, 10),
        FaceDirection::PositiveX,
        Tool::Double,
    );
    ticks(&mut server, &mut player, 20);
    push(
        &mut player,
        at(40, SKY, 10),
        FaceDirection::PositiveZ,
        Tool::Add,
    );
    ticks(&mut server, &mut player, 20);
    push(
        &mut player,
        at(46, SKY, 10),
        FaceDirection::PositiveZ,
        Tool::Subtract,
    );
    ticks(&mut server, &mut player, 20);
    push(
        &mut player,
        at(38, SKY, 14),
        FaceDirection::PositiveX,
        Tool::Double,
    );
    ticks(&mut server, &mut player, 80);
    // Something that does nothing: a push at air.
    push(
        &mut player,
        at(5, SKY, 5),
        FaceDirection::PositiveX,
        Tool::Double,
    );
    ticks(&mut server, &mut player, 10);
    // (So that the number locks something: the pushes moved, merged and cancelled blocks.)
    assert_ne!(occupied(&server), blocks.len());
    drop(player); // closes the recording

    let stream = std::fs::read(&path).unwrap();
    let registries = content.registries();
    let saved = server.save(&registries).unwrap().world;
    let _ = std::fs::remove_dir_all(&directory);
    (hash(&stream), stream.len(), hash(&saved))
}

#[test]
fn a_whole_session_gives_the_same_stream_and_the_same_saved_world_every_time_and_on_every_machine()
{
    let first = session("first", 0);
    let second = session("second", 0);
    assert_eq!(
        first, second,
        "the session differs between two runs in one process"
    );
    assert_eq!(
        first, PINNED,
        "stream hash, stream bytes, saved world hash: {first:?}"
    );
}

#[test]
fn the_order_the_plugins_are_listed_in_changes_nothing() {
    for arrangement in [1, 2] {
        assert_eq!(
            session("arranged", arrangement),
            PINNED,
            "arrangement {arrangement}"
        );
    }
}

/// Stream hash, stream length, saved-world hash.
/// Phase 27c: the stream hash changed once, for the protocol version in the welcome (3, was 2); the length and the
/// saved world did not, and setting the version back to 2 gave the old hash.
/// Phase 27e: the stream hash changed once, and the length by 38 bytes (the challenge frame: kind, 32 bytes, framing) for the
/// protocol version (4, was 3) and the challenge, and because a join takes a tick longer, so the game has run a tick more
/// when the player arrives. Checked, not assumed: the old code with an idle server tick before each join, and this stream
/// with the challenge taken out and the welcome's version set back to 3, give the same hash (and the saved world is the same).
/// Phase 27f: players are entities. The stream no longer has the `Players` message (every player's pose, told to everyone every
/// tick whatever they watched); it has the entity messages for the players in the region the client watches (so the scripts
/// now ask for their view each tick, as a window does, which Cave's already did), and the saved world holds its players.
/// Checked by what the stream holds, not by a control run: one player spawned once, three bricks, 55 edits, five scores.
/// Phase 27g: the player kind has an inventory component, nine empty slots told to clients: 28 bytes (a 17 byte
/// identifier and 11 bytes of value) in each spawn of a player, and a different saved world (the players in it hold one). One spawn here: +28 bytes, and +1 for the frame that
/// carries it, which is now over 127 bytes and so has a two byte length (117 bytes before, 145 now): 55,386 to 55,415.
/// Phase 28: the welcome carries the package data (how every block looks, the view channels), and the protocol version is 5. The
/// package is 2,611 bytes and its length takes 2 more: 55,415 to 58,028, the saved world is the same. The hash changes with the bytes.
/// Docking, part 1 (2026-10-22): the engine declares three more block properties (`engine:marked_face`, `engine:mark_color`, `engine:docking_face`), and the welcome carries them in
/// the package's schema: 432 bytes, measured by encoding the three declarations alone (not assumed), 58,028 to 58,460. The saved world is the same, and no message changed, so the protocol
/// version stays 6.
/// Orientation, one channel for every block (2026-10-22): the engine declares three more block properties (`engine:mark_both_ends`, `engine:front_face`, `engine:axis_face`) and the
/// package data says whether the game has an orientation channel (2048 has none: one byte). The welcome grows by 467 bytes, 58,460 to 58,927: 466 for the declarations,
/// measured by encoding them alone, and 1 for that byte. The saved world is the same.
/// Orientations are `f64` (Phase 38a, 2026-10-23; protocol 7, the sections that hold poses at version 2): a pose is 16 bytes longer (four components of 8 bytes where they had 4).
/// Measured by recording the stream of the script with the code before and after and comparing the frames one by one: the same number of frames, every frame the same except those that carry a pose, and the welcome, which says version 7 (same length): here 303 frames, 301 identical, the welcome and the one spawn of the player, which is 16 bytes longer: 58,927 to 58,943.
/// The saved world changed (it holds the player, whose pose is longer, in a section of version 2).
/// Planets as ships (Phase 39c, 2026-10-24; protocol 8): the welcome says version 8 (same length) and a ship that is told of has a byte more for its terrain. The stream hash moved once, for the version: the code of the commit before with only the version raised to 8 gives this hash, and the length is the same, so none of the frames of this script tells of a ship. The saved world is the same.
/// Coordinates of up to 128 bits (2026-10-27; protocol 9, the plain sections at version 2, the sections that hold poses and the generators at version 3): a coordinate is a length byte and
/// the bytes of its zigzag value, one byte more than a varint for every coordinate that is not zero and small, and the octree of generator assignments is 116 levels deep where it was 56.
/// Measured as the stage before did: the stream of the script recorded with the code of the commit before and with this, and the frames decoded and compared one by one: 303 frames in both, 302
/// the same value for value, the welcome different (it says version 9, and carries the world description, whose sections are the new versions); and the bytes 58,943 to 59,080, 137
/// more, for the same values written longer. The saved world is different (the same sections, written at the new versions).
/// The world's clock in the welcome (2026-10-28; protocol 10): the welcome carries a `u64` more, the time of the world at its tick, and says version 10. Predicted before the run and then seen
/// in all four pinned streams: 8 bytes more (59,080 to 59,088) and the saved world the same to the hash (nothing is saved that was not). The stream hash moved for those 8 bytes and the version.
/// Positions and angles are `f64` (2026-11-02; protocol 11, the sections that hold poses at version 4): the offset of a position and the angles of a look are 8 bytes where they were 4. Measured
/// by a control: with the wire put back to the `f32` form (the offsets and the angles of the presence messages written as `f32`) and the version put back to 10, nothing else changed, this
/// script gave the stream hash and the length above, 2_608_887_802_805_617_703 and 59_088, to the bit; so the stream moved for the widths and the version and for nothing else. The stream is
/// 20 bytes longer (one pose, 12, and one look, 8). The saved world moved as the sections that hold poses are version 4.
/// Faces in colours of their own are a field of a definition and not three properties (block-textures step 1, 2026-11-07): the package loses the declarations of `engine:marked_face`,
/// `engine:mark_color` and `engine:mark_both_ends` and gains, for each block, a count of coloured faces (and the three face properties are of a kind of their own, one byte). Voxunami 2048's package is
/// 3,510 bytes before and 3,151 now (359 fewer, measured by `block_golden.rs`, which pins the package), and the stream is 359 bytes shorter, 59,108 to 58,749: the
/// welcome is the only place the package is in it. Predicted from the package pin before the run and then seen. The saved world is the same to the hash (15_563_235_043_056_448_435): nothing is saved that was not.
/// Blocks carry their pictures' base name and whether their colour follows them (block-textures step 3, 2026-11-07): two bytes more for each block in the package, a flag for the texture and a flag for the colour.
/// Voxunami 2048 has 4 blocks: its package is 3,151 bytes before and 3,159 now (measured by `block_golden.rs`, which pins the package), and the stream is 8 bytes longer, 58,749 to 58,757: the
/// welcome is the only place the package is in it. Predicted from the number of blocks before the run and then seen. The saved world is the same to the hash (15_563_235_043_056_448_435): nothing is saved that was not.
/// The package carries the pictures of the blocks (block-textures step 4, 2026-11-07): the tiles as raw pixels, smallest size first, after the ambient light, and a block that has pictures says where its
/// three are. A block with no pictures costs one byte (a flag) and the list of sizes one byte: 4 blocks and the list, 5 bytes. Voxunami 2048's package is 3,159 bytes before and 3,164 now (measured by `block_golden.rs`, which pins the package), and the stream is 5 bytes longer, 58,757 to 58,762: the
/// welcome is the only place the package is in it. Predicted by counting the bytes before the run and then seen. The saved world is the same to the hash (15_563_235_043_056_448_435): nothing is saved that was not.
/// Leaves and glass (2026-11-08): a definition carries two more bytes (whether light passes, and the transparency mode), so Voxunami 2048's package of 4 blocks is 3,164 bytes before and 3,172 now (+8, measured by `block_golden.rs`), and the stream is 8 bytes longer, 58,762 to 58,770. The saved world is the same to the hash.
/// The engine declares one more block property, `engine:joint_face` (the dev ball joint, 2026-11-09): every game's package carries the declaration, 198 bytes (measured in Cave's package, then predicted for this one
/// and seen: 3,172 to 3,370 in `block_golden.rs`), and the stream is 198 bytes longer, 58,770 to 58,968, the welcome being the only place the package is in it. The saved world is the same to the hash (15_563_235_043_056_448_435),
/// as predicted: nothing is saved that was not.
/// A ship may be told of as far away (2026-11-17; protocol 12): the stream's hash moved to 1_716_639_404_753_635_118 and nothing else did (the length and the saved world are the same: the version in the welcome is the only byte that
/// changed). With the version put back to 11 the old hash, 3_770_636_189_421_880_079, came back.
/// Free regions in an interest (2026-11-23; protocol 13): the stream is 1 byte longer (58,968 to 58,969: the count of free regions in each of its 1 `InterestChanged`), its hash moved to 13_621_063_276_189_007_546 for that and for the
/// version in the welcome, and the saved world's did not. Checked by taking the stream apart: with the count taken out of those frames and the welcome's version put back to 12, the old hash, 1_716_639_404_753_635_118, and the old length came back.
/// Chat and nicknames (2026-11-24; protocol 14): the welcome says what the server made of the player's name ("player": a length byte and six letters), 7 bytes more (58_969 to 58_976, predicted), and says version 14, so the stream's hash moved to 4_973_066_925_433_376_532; the saved world's did not. Checked by taking the stream apart (`docs/history/spikes/scripting/take_apart_recording.py`: the welcome with its version put back to 13 and its nickname taken out, the records' lengths and checksums made again): the old length and the old hash, 13_621_063_276_189_007_546, came back.
/// The declaration of `engine:hinge_face` (the dev hinge joint, 2026-11-25): the welcome carries the package, which is 210 bytes longer (`block_golden.rs`), so the stream is 210 longer, 58,969 to 59,179 (predicted as the
/// package's growth before the run, and seen); the saved world's hash did not move. Windows only.
/// `engine:joint_line_face` (2026-11-25): the package in the welcome is 24 bytes longer, so is the stream; the saved world did not move. Windows only.
// Both together (the merge of 2026-11-29, chat from this branch and the joints from main): the lengths add, main's plus chat's 7 = 59_210; the hash is measured.
// Protocol 15 (2026-12-07, code may be 8,192 bytes): the welcome says version 15, so the stream's hash moved; its length and the saved world's hash did not. **Control, run:** with the version set back to 14, this test passed with the old numbers. Windows only.
// Protocol 20 (2026-12-08, screens): the welcome says version 20, so the stream's hash moved to 813_684_368_443_622_258; its length and the saved world's hash did not. **Control, run:** with the version set back to 15, this test passed with the old numbers. Windows only.
// The same days on the graphics branch:
// A replaced package (2026-11-16; protocol 12): the stream hash changed once, for the protocol version in the welcome (12, was 11); the length and the saved world did not,
// and with the version put back to 11 the old hash, 1_716_639_404_753_635_118, came back.
// Packs a client keeps as files (2026-11-22; protocol 13): the stream hash changed once, for the protocol version in the welcome (13, was 12); the length and the saved world did not,
// and with the version put back to 12 the old hash, 1_716_639_404_753_635_118, came back (no pack is replicated here, so no list is sent).
// Whether the packs are the whole (2026-11-23; protocol 14): the stream hash changed once, for the protocol version in the welcome (14, was 13); the length and the saved world did not,
// and with the version put back to 13 the old hash, 10_928_414_660_542_349_572, came back.
// Pack hashes are BLAKE3 (2026-11-26; protocol 15): the stream hash changed once, for the protocol version in the welcome (15, was 14); the length and the saved world did not,
// and the old stream hash, 4_395_887_580_573_967_503, passed with the new hashes while the version was still 14.
// `main` merged into the materials branch (2026-11-30; protocol 16): the length and the saved world are main's, and the stream's hash changed for the version in the welcome. Checked: with the version put back to 13, main's pins passed.
// A planet's materials told to a client (2026-11-30; protocol 17): only the stream's hash changed, for the version in the welcome; with the version put back to 16 the
// old values passed. This session has no planet, so it is told none.
// Materials met away from their planet (2026-12-01; protocol 18): only the stream's hash changed, for the version in the welcome; with the version put back to 17 the
// old values passed. This session has no materials, so it is told none.
// 64 colour families (2026-12-02; protocol 19): only the stream's hash changed, for the version in the welcome; with the version put back to 18 the
// old values passed. This session has no materials, so it is told none.
/// Moved on 2026-12-04 by the declaration of `engine:friction` in the package: 114 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
/// Moved again on 2026-12-06 by the declaration of `engine:restitution`: 153 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// 2026-12-08: the declaration of `engine:strength` makes the package the welcome carries 177 bytes longer, and the stream with it (hash 7_198_666_790_099_649_742 before); the saved world did not move. Control, run: with the declaration taken out, the old pins passed.
// Moved on 2026-12-04 by the declaration of `engine:friction` in the package: 114 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// Moved again on 2026-12-06 by the declaration of `engine:restitution`: 153 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// The graphics branch merged into `main` (2026-12-08; protocol 21): the length predicted before the run as what each side had added to their common base,
// 59,210 + 59,470 - 59,203 = 59,477; the stream's hash is measured.
// Looks by name (2026-12-08; protocol 22): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 21, the old pins passed.
// Screen files in the package (2026-12-08): a game with no screens says so in 2 bytes, predicted from the files before the run: the stream is 59,477 to 59,479. The saved world's hash did not move.
// Languages in the package (2026-12-08): the count of them is one byte more (none yet).
/// Moved on 2026-12-10 by the declarations of the four `engine:squish_*` properties: 596 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// 2026-12-11: the stream's hash (not its length, nor the saved world) moved from 2_776_733_469_053_007_262 by the description of `engine:squish_depth` (at most 900, was 500), which every game's package carries. Control, run: with the old text and depth put back, the old pins passed.
// 2026-12-11 (squishy blocks, phase 5): the declarations of `engine:squish_slow_return`, `squish_firming` and `squish_crumple` make the package 440 bytes longer in every game and move the stream's hash; the saved world's hash did not move. Control, run: with the three taken out, the old pins passed.
// Rails told once (2026-12-15; protocol 23): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 22, the old pins passed.
// Time warp (2026-12-21; protocol 24): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 23, the old pins passed.
// The sky's real dates (2026-12-22; protocol 25): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 24, the old pins passed.
// The calendar in the welcome (2026-12-22): one byte more a welcome, that this world's sky has none; the saved world's hash did not move. **Control, run:** with the byte taken out of the message, the old pins passed.
// Protocol 26 (2026-12-22): only the stream's hash changed, for the version in the welcome. **Control, run:** at 25, with the same code, the old pin passed.
// Bodies seen from far off (2026-12-22; protocol 27): the package ends its screens with the looks of the bodies, which for a game with none is a count of one byte, and the version is in the welcome; the saved world's hash did not move. **Control, run:** with the list taken out of the bytes and the version set back to 26, the old pins passed.
const PINNED: (u64, usize, u64) = (
    1_973_425_745_076_609_931,
    60_695,
    15_563_235_043_056_448_435,
);
