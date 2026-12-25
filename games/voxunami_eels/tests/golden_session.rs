//! A whole scripted session of Voxunami Eels, locked bit for bit: the stream of frames the first
//! player receives (a replay file) and the saved world, hashed and pinned. Two players swim, steer and
//! die over several rounds.
//!
//! The script uses fixed tick counts. A change to how the game's rules are put together must leave the
//! numbers as they are; if one must change on purpose, say why in the commit, and take it on Windows
//! and on Linux, where it must agree to the bit.

use game_shell::GameContent;
use game_shell::Identity;
use game_shell::files::record_connection;
use game_shell::session::{Mode, Session};
use game_shell::view::camera_at;
use transport::Connection;
use voxunami_eels::content::ContentEels;
use voxunami_eels::eel::Steer;
use voxunami_eels::game::{Eels, steer};
use voxunami_eels::round::{COUNTDOWN_TICKS, OVER_TICKS, STEP_TICKS};

const VIEW_RADIUS: i128 = 3;

type Player = Session<Box<dyn Connection>, Eels>;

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

fn ticks(server: &mut server::Server, players: &mut [&mut Player], count: u32) {
    for _ in 0..count {
        server.step();
        for player in players.iter_mut() {
            player.advance().unwrap();
            // The players watch what is around where they are, as the window does every frame (and so are told
            // of the players there).
            let _ = player.update_view();
        }
    }
}

fn session(name: &str, arrangement: usize) -> (u64, usize, u64) {
    let directory = std::env::temp_dir().join(format!(
        "voxunami_eels_golden_{}_{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("session.voxreplay");

    let content = ContentEels::new();
    let world = content.new_world(1);
    let (mut server, connector) = game_shell::host::build_server_with_plugins::<Eels>(
        &content,
        world,
        VIEW_RADIUS,
        arranged(
            <Eels as game_shell::GameDefinition>::plugins(&content),
            arrangement,
        ),
    )
    .unwrap();
    let start = camera_at([32.5, 40.0, 32.5], 0.0, 0.0);
    let recorded = record_connection(connector.connect().unwrap(), &path).unwrap();
    let mut first = Session::<_, Eels>::connect(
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
    let second_connection: Box<dyn Connection> = Box::new(connector.connect().unwrap());
    let mut second = Session::<_, Eels>::connect(
        second_connection,
        &Identity::from_secret([2; 32]),
        "player",
        Mode::Playing,
        VIEW_RADIUS,
        start,
        || {
            server.step();
        },
    )
    .unwrap();

    // The countdown, then both swim; each steers about and rolls; one runs into a wall; a new round.
    ticks(
        &mut server,
        &mut [&mut first, &mut second],
        COUNTDOWN_TICKS + 3,
    );
    for (index, turn) in [
        Steer::Left,
        Steer::Roll,
        Steer::Up,
        Steer::Right,
        Steer::Down,
        Steer::Left,
    ]
    .into_iter()
    .enumerate()
    {
        ticks(&mut server, &mut [&mut first, &mut second], 4 * STEP_TICKS);
        steer(&mut first, turn);
        if index % 2 == 0 {
            steer(&mut second, Steer::Right);
        }
    }
    // Swim on until the walls and bodies have decided the round, and into the next.
    ticks(&mut server, &mut [&mut first, &mut second], 90 * STEP_TICKS);
    ticks(
        &mut server,
        &mut [&mut first, &mut second],
        OVER_TICKS + COUNTDOWN_TICKS + 10,
    );
    steer(&mut second, Steer::Up);
    ticks(&mut server, &mut [&mut first, &mut second], 30 * STEP_TICKS);
    drop(second);
    ticks(&mut server, &mut [&mut first], 20);
    drop(first); // closes the recording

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
/// Checked by what the stream holds, not by a control run: two players spawned, one despawned when the script has them leave, 265 changes of pose or look.
/// Phase 27g: the player kind has an inventory component, nine empty slots told to clients: 28 bytes (a 17 byte
/// identifier and 11 bytes of value) in each spawn of a player, and a different saved world (the players in it hold one). Two spawns here: 2 x 28 = 56 bytes: 70,676 to 70,732.
/// Phase 28: the welcome carries the package data (how every block looks, the view channels), and the protocol version is 5. The
/// package is 648 bytes and its length takes 2 more: 70,732 to 71,382, the saved world is the same. The hash changes with the bytes.
/// Docking, part 1 (2026-10-22): the engine declares three more block properties (`engine:marked_face`, `engine:mark_color`, `engine:docking_face`), and the welcome carries them in
/// the package's schema: 432 bytes, measured by encoding the three declarations alone (not assumed), 71,382 to 71,814. The saved world is the same, and no message changed, so the protocol
/// version stays 6.
/// Orientation, one channel for every block (2026-10-22): the engine declares three more block properties (`engine:mark_both_ends`, `engine:front_face`, `engine:axis_face`) and the
/// package data says whether the game has an orientation channel (the eels has none: one byte). The welcome grows by 467 bytes, 71,814 to 72,281: 466 for the declarations,
/// measured by encoding them alone, and 1 for that byte. The saved world is the same.
/// Orientations are `f64` (Phase 38a, 2026-10-23; protocol 7, the sections that hold poses at version 2): a pose is 16 bytes longer. Measured by recording the stream of the script with the code before and after and comparing the frames one by one: the same number of frames, every frame the same except those that carry a pose, and the welcome (version 7, same length):
/// 1,274 frames, 1,007 identical; 531 poses in 266 of the other 267 frames (one spawn and 265 changes; the 267th is the welcome), 531 x 16 = 8,496, and 3 bytes for frames whose length now takes a byte more in the recording:
/// 72,281 to 80,780. The saved world changed (it holds the players' poses).
/// Planets as ships (Phase 39c, 2026-10-24; protocol 8): the welcome says version 8 (same length) and a ship that is told of has a byte more for its terrain. The stream hash moved once, for the version: the code of the commit before with only the version raised to 8 gives this hash, and the length is the same, so none of the frames of this script tells of a ship. The saved world is the same.
/// Coordinates of up to 128 bits (2026-10-27; protocol 9, the plain sections at version 2, the sections that hold poses and the generators at version 3): a coordinate is a length byte and
/// the bytes of its zigzag value. Measured as the 2048 script was: the stream recorded with the code of the commit before and with this, and every message decoded and compared: 1,274 in both,
/// 1,273 the same value for value, the welcome different (version 9, and the world description, whose sections are the new versions). The bytes 80,780 to 82,541, 1,761 more, are the same
/// values written longer. The saved world is different (the same sections, at the new versions).
/// The world's clock in the welcome (2026-10-28; protocol 10): the welcome carries a `u64` more, the time of the world at its tick, and says version 10. Predicted before the run and then seen
/// in all four pinned streams: 8 bytes more (82,541 to 82,549) and the saved world the same to the hash (nothing is saved that was not). The stream hash moved for those 8 bytes and the version.
/// Positions and angles are `f64` (2026-11-02; protocol 11, the sections that hold poses at version 4): the offset of a position and the angles of a look are 8 bytes where they were 4, and a
/// position is worked out in `f64`. Measured by a control: with the wire put back to the `f32` form, the version put back to 10, and (in the eels) the camera worked out in `f32` as it was, with the
/// sum of the cell and the offset rounded to `f32` before it is carried into a brick (what `translated` did; in `f64` the carry comes first, and the remainder is exact) and the pull
/// strength the `f32` it was, the stream gave the hash and the length above, 9_878_055_937_370_023_847 and 82_549, to the bit. Before the carry was put back 56 bytes of 82,549 differed, in 22 places, each by the rounding of the sum that is made before the carry (the one that was
/// compared byte by byte), and nothing else did. The saved world moved as the sections that hold poses are version 4.
/// Faces in colours of their own are a field of a definition and not three properties (block-textures step 1, 2026-11-07): the package loses the declarations of `engine:marked_face`,
/// `engine:mark_color` and `engine:mark_both_ends` and gains, for each block, a count of coloured faces (and the three face properties are of a kind of their own, one byte). Voxunami Eels's package is
/// 1,547 bytes before and 1,189 now (358 fewer, measured by `block_golden.rs`, which pins the package), and the stream is 358 bytes shorter, 89,282 to 88,924: the
/// welcome is the only place the package is in it. Predicted from the package pin before the run and then seen. The saved world is the same to the hash (9_505_268_344_403_703_823): nothing is saved that was not.
/// Blocks carry their pictures' base name and whether their colour follows them (block-textures step 3, 2026-11-07): two bytes more for each block in the package, a flag for the texture and a flag for the colour.
/// Voxunami Eels has 5 blocks: its package is 1,189 bytes before and 1,199 now (measured by `block_golden.rs`, which pins the package), and the stream is 10 bytes longer, 88,924 to 88,934: the
/// welcome is the only place the package is in it. Predicted from the number of blocks before the run and then seen. The saved world is the same to the hash (9_505_268_344_403_703_823): nothing is saved that was not.
/// The package carries the pictures of the blocks (block-textures step 4, 2026-11-07): the tiles as raw pixels, smallest size first, after the ambient light, and a block that has pictures says where its
/// three are. A block with no pictures costs one byte (a flag) and the list of sizes one byte: 5 blocks and the list, 6 bytes. Voxunami Eels's package is 1,199 bytes before and 1,205 now (measured by `block_golden.rs`, which pins the package), and the stream is 6 bytes longer, 88,934 to 88,940: the
/// welcome is the only place the package is in it. Predicted by counting the bytes before the run and then seen. The saved world is the same to the hash (9_505_268_344_403_703_823): nothing is saved that was not.
/// Leaves and glass (2026-11-08): a definition carries two more bytes (whether light passes, and the transparency mode), so Voxunami Eels's package of 5 blocks is 1,205 bytes before and 1,215 now (+10, measured by `block_golden.rs`), and the stream is 10 bytes longer, 88,940 to 88,950. The saved world is the same to the hash.
/// The engine declares one more block property, `engine:joint_face` (the dev ball joint, 2026-11-09): every game's package carries the declaration, 198 bytes (measured in Cave's package, then predicted for this one
/// and seen: 1,215 to 1,413 in `block_golden.rs`), and the stream is 198 bytes longer, 88,950 to 89,148, the welcome being the only place the package is in it. The saved world is the same to the hash (9_505_268_344_403_703_823),
/// as predicted: nothing is saved that was not.
/// A ship may be told of as far away (2026-11-17; protocol 12): the stream's hash moved to 14_850_974_223_715_851_973 and nothing else did (the length and the saved world are the same: the version in the welcome is the only byte that
/// changed). With the version put back to 11 the old hash, 3_053_214_642_131_070_801, came back.
/// Free regions in an interest (2026-11-23; protocol 13): the stream is 6 bytes longer (89,148 to 89,154: the count of free regions in each of its 6 `InterestChanged`), its hash moved to 13_366_224_951_903_892_245 for that and for the
/// version in the welcome, and the saved world's did not. Checked by taking the stream apart: with the count taken out of those frames and the welcome's version put back to 12, the old hash, 14_850_974_223_715_851_973, and the old length came back.
/// Chat and nicknames (2026-11-24; protocol 14): the welcome says what the server made of the player's name ("player": a length byte and six letters), 7 bytes more (89_154 to 89_161, predicted), and says version 14, so the stream's hash moved to 14_000_659_265_247_381_773; the saved world's did not. Checked by taking the stream apart (`docs/history/spikes/scripting/take_apart_recording.py`: the welcome with its version put back to 13 and its nickname taken out, the records' lengths and checksums made again): the old length and the old hash, 13_366_224_951_903_892_245, came back.
/// The declaration of `engine:hinge_face` (the dev hinge joint, 2026-11-25): the welcome carries the package, which is 210 bytes longer (`block_golden.rs`), so the stream is 210 longer, 89,154 to 89,364 (predicted as the
/// package's growth before the run, and seen); the saved world's hash did not move. Windows only.
/// `engine:joint_line_face` (2026-11-25): the package in the welcome is 24 bytes longer, so is the stream; the saved world did not move. Windows only.
// Both together (the merge of 2026-11-29, chat from this branch and the joints from main): the lengths add, main's plus chat's 7 = 89_395; the hash is measured.
// Protocol 15 (2026-12-07, code may be 8,192 bytes): the welcome says version 15, so the stream's hash moved; its length and the saved world's hash did not. **Control, run:** with the version set back to 14, this test passed with the old numbers. Windows only.
// Protocol 20 (2026-12-08, screens): the welcome says version 20, so the stream's hash moved to 6_515_235_092_396_956_556; its length and the saved world's hash did not. **Control, run:** with the version set back to 15, this test passed with the old numbers. Windows only.
// The same days on the graphics branch:
// A replaced package (2026-11-16; protocol 12): the stream hash changed once, for the protocol version in the welcome (12, was 11); the length and the saved world did not,
// and with the version put back to 11 the old hash, 3_053_214_642_131_070_801, came back.
// Packs a client keeps as files (2026-11-22; protocol 13): the stream hash changed once, for the protocol version in the welcome (13, was 12); the length and the saved world did not,
// and with the version put back to 12 the old hash, 14_850_974_223_715_851_973, came back (no pack is replicated here, so no list is sent).
// Whether the packs are the whole (2026-11-23; protocol 14): the stream hash changed once, for the protocol version in the welcome (14, was 13); the length and the saved world did not,
// and with the version put back to 13 the old hash, 14_316_692_214_916_422_161, came back.
// Pack hashes are BLAKE3 (2026-11-26; protocol 15): the stream hash changed once, for the protocol version in the welcome (15, was 14); the length and the saved world did not,
// and the old stream hash, 13_086_851_253_479_125_993, passed with the new hashes while the version was still 14.
// `main` merged into the materials branch (2026-11-30; protocol 16): the length and the saved world are main's, and the stream's hash changed for the version in the welcome. Checked: with the version put back to 13, main's pins passed.
// A planet's materials told to a client (2026-11-30; protocol 17): only the stream's hash changed, for the version in the welcome; with the version put back to 16 the
// old values passed. This session has no planet, so it is told none.
// Materials met away from their planet (2026-12-01; protocol 18): only the stream's hash changed, for the version in the welcome; with the version put back to 17 the
// old values passed. This session has no materials, so it is told none.
// 64 colour families (2026-12-02; protocol 19): only the stream's hash changed, for the version in the welcome; with the version put back to 18 the
// old values passed. This session has no materials, so it is told none.
/// Moved on 2026-12-04 by the declaration of `engine:friction` in the package: 114 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
/// Moved again on 2026-12-06 by the declaration of `engine:restitution`: 153 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// 2026-12-08: the declaration of `engine:strength` makes the package the welcome carries 177 bytes longer, and the stream with it (hash 254_578_618_923_642_160 before); the saved world did not move. Control, run: with the declaration taken out, the old pins passed.
// Moved on 2026-12-04 by the declaration of `engine:friction` in the package: 114 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// Moved again on 2026-12-06 by the declaration of `engine:restitution`: 153 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// The graphics branch merged into `main` (2026-12-08; protocol 21): the length predicted before the run as what each side had added to their common base,
// 89,395 + 89,655 - 89,388 = 89,662; the stream's hash is measured.
// Looks by name (2026-12-08; protocol 22): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 21, the old pins passed.
// Screen files in the package (2026-12-08): a game with no screens says so in 2 bytes, predicted from the files before the run: the stream is 89,662 to 89,664. The saved world's hash did not move.
// Languages in the package (2026-12-08): the count of them is one byte more (none yet).
/// Moved on 2026-12-10 by the declarations of the four `engine:squish_*` properties: 596 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// 2026-12-11: the stream's hash (not its length, nor the saved world) moved from 1_781_355_069_077_658_226 by the description of `engine:squish_depth` (at most 900, was 500), which every game's package carries. Control, run: with the old text and depth put back, the old pins passed.
// 2026-12-11 (squishy blocks, phase 5): the declarations of `engine:squish_slow_return`, `squish_firming` and `squish_crumple` make the package 440 bytes longer in every game and move the stream's hash; the saved world's hash did not move. Control, run: with the three taken out, the old pins passed.
// Rails told once (2026-12-15; protocol 23): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 22, the old pins passed.
// Time warp (2026-12-21; protocol 24): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 23, the old pins passed.
// The sky's real dates (2026-12-22; protocol 25): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 24, the old pins passed.
// The calendar in the welcome (2026-12-22): one byte more a welcome, that this world's sky has none; the saved world's hash did not move. **Control, run:** with the byte taken out of the message, the old pins passed.
// Protocol 26 (2026-12-22): only the stream's hash changed, for the version in the welcome. **Control, run:** at 25, with the same code, the old pin passed.
// Bodies seen from far off (2026-12-22; protocol 27): the package ends its screens with the looks of the bodies, which for a game with none is a count of one byte, and the version is in the welcome; the saved world's hash did not move. **Control, run:** with the list taken out of the bytes and the version set back to 26, the old pins passed.
const PINNED: (u64, usize, u64) = (7_509_493_786_783_240_675, 90_880, 9_505_268_344_403_703_823);
