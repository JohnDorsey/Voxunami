//! A whole scripted session of Voxunami Cave, locked bit for bit.
//!
//! The server's side of one player's session is recorded as the stream of frames that player
//! received (a replay file), and the world is saved at the end. Both are hashed and pinned. The
//! session drives every system the game has: block placing and breaking, the classic light and
//! every multiscale scheme, fire, walking, flying, commands and levels. A refactor of how the game's
//! rules are put together (the plugin registrar, Phase 23) must leave both numbers as they are: the
//! same messages in the same order, and the same saved bytes.
//!
//! The script uses fixed tick counts and fixed coordinates, never `Rig::settle` (which steps the
//! server until the client's worker threads are quiet, a number that varies from run to run) and
//! never what the client's mesher has drawn.
//!
//! If a number must change on purpose, say why in the commit, and take it on Windows and on Linux:
//! the two must agree to the bit.

mod common;

use std::path::PathBuf;

use common::{PlayerExt, Rig, above_ground};
use game_shell::GameContent;
use game_shell::KeyCode;
use game_shell::files::record_connection;
use voxel_space::VoxelCoordinate;
use voxunami_cave::content::CaveContent;
use voxunami_cave::game::request_block;
use voxunami_cave::game::request_block_with_state;
use voxunami_cave::plugins::cave_plugins;

/// The height of the highest solid voxel in the column (16, 16) of the world of seed 2024. The
/// terrain generator is frozen, so it does not change; `the_script_assumes_the_ground_it_is_built_on`
/// checks it.
const GROUND: i128 = 102;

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

fn ticks(rig: &mut Rig, player: &mut common::Player, count: usize) {
    for _ in 0..count {
        rig.step();
        player.advance().unwrap();
        // The player watches what is around where they are, as the window does every frame.
        let _ = player.update_view();
    }
}

fn at(x: i128, y: i128, z: i128) -> VoxelCoordinate {
    VoxelCoordinate::new(x, y, z)
}

/// Runs the session and returns the hash of the recorded stream, the number of bytes in it, and the
/// hash of the saved world.
fn session(name: &str, arrangement: usize) -> (u64, usize, u64) {
    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_golden_{}_{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path: PathBuf = directory.join("session.voxreplay");

    let content = CaveContent::new();
    let world = content.new_overworld_world(common::SEED);
    let plugins = arranged(cave_plugins(&content), arrangement);
    let mut rig = Rig::with_plugins(content, world, plugins);
    let connection = rig.connector.connect().unwrap();
    let recorded = record_connection(connection, &path).unwrap();
    let mut player = rig.join_with(recorded, [16.5, GROUND as f64 + 4.0, 16.5], 0.0, 0.0);
    ticks(&mut rig, &mut player, 5);
    player.send_command(&format!("/tp 16.5 {} 16.5", GROUND as f64 + 4.0));
    ticks(&mut rig, &mut player, 5);

    // A lamp on the ground, and the classic light spreading from it.
    request_block(&mut player, at(16, GROUND + 1, 16), "base_blocks:lamp");
    ticks(&mut rig, &mut player, 70);
    // (So that the number locks something: the lamp is there and its light has spread.)
    let overrides = &rig.server.world().main().overrides;
    assert_eq!(
        overrides.get(rig.content.block_channel(), at(16, GROUND + 1, 16)),
        rig.content.blocks.lamp
    );
    assert_eq!(
        overrides.get(rig.content.light_channel(), at(16, GROUND + 2, 16)),
        u32::from(base_blocks::LAMP_EMISSION) - 1
    );

    // Fires far from the lamp (its light would hide theirs near it), which spread by chance and go out.
    let far = 44;
    player.send_command(&format!("/tp {}.5 {} 16.5", 16 + far, GROUND + 4));
    ticks(&mut rig, &mut player, 3);
    for (dx, dz) in [(0, 0), (2, 0), (-2, 0), (0, 2), (0, -2)] {
        request_block(
            &mut player,
            at(16 + far + dx, GROUND + 1, 16 + dz),
            "base_blocks:fire",
        );
    }
    ticks(&mut rig, &mut player, 3);
    // (So that the number locks the fire's light: a flame gives light where the lamp's does not reach.)
    let overrides = &rig.server.world().main().overrides;
    assert_eq!(
        overrides.get(rig.content.block_channel(), at(16 + far, GROUND + 1, 16)),
        rig.content.blocks.fire
    );
    assert!(
        overrides.get(rig.content.light_channel(), at(16 + far, GROUND + 1, 16))
            >= u32::from(base_blocks::FIRE_EMISSION) - 2
    );
    ticks(&mut rig, &mut player, 250);
    player.send_command(&format!("/tp 16.5 {} 16.5", GROUND + 4));
    ticks(&mut rig, &mut player, 3);

    // Shaped blocks, and breaking one.
    request_block(&mut player, at(18, GROUND + 3, 16), "base_blocks:stone");
    request_block_with_state(&mut player, at(19, GROUND + 3, 16), "base_blocks:wood", 1);
    request_block_with_state(&mut player, at(20, GROUND + 3, 16), "base_blocks:stone", 3);
    ticks(&mut rig, &mut player, 5);
    request_block(&mut player, at(18, GROUND + 3, 16), "base_blocks:air");
    ticks(&mut rig, &mut player, 5);

    // The other lights: every scheme the game has, and one with odd widths, then back to classic.
    for command in [
        "/light multiscale",
        "/light multiscale 32",
        "/light multiscale 8 1 3 7 17",
        "/light classic",
    ] {
        player.send_command(command);
        ticks(&mut rig, &mut player, 50);
    }

    // Commands the game answers, and one it does not.
    for command in ["/light", "/level", "/level list", "/nonsense"] {
        player.send_command(command);
        ticks(&mut rig, &mut player, 2);
    }

    // Items: two stones built in creative, then in survival broken from out of reach of picking up; the one
    // above falls onto the other's place and they join, and a player who walks up to them has both.
    request_block(&mut player, at(22, GROUND + 1, 16), "base_blocks:stone");
    request_block(&mut player, at(22, GROUND + 2, 16), "base_blocks:stone");
    ticks(&mut rig, &mut player, 5);
    player.send_command("/gamemode survival");
    ticks(&mut rig, &mut player, 3);
    request_block(&mut player, at(22, GROUND + 2, 16), "base_blocks:air");
    ticks(&mut rig, &mut player, 3);
    request_block(&mut player, at(22, GROUND + 1, 16), "base_blocks:air");
    ticks(&mut rig, &mut player, 20);
    // (So that the number locks something: both are one stack on the ground, and nothing is held yet.)
    let kind = voxunami_cave::items::dropped_item_kind();
    let lying: Vec<_> = rig
        .server
        .world()
        .entities()
        .iter()
        .filter(|entity| entity.kind == kind)
        .map(|entity| {
            entity
                .components
                .get::<entities::ItemStack>()
                .unwrap()
                .unwrap()
        })
        .collect();
    assert_eq!(
        lying,
        [entities::ItemStack::new(
            "base_blocks:stone".parse().unwrap(),
            2
        )]
    );
    player.send_command(&format!("/tp 22.5 {} 16.5", GROUND + 3));
    ticks(&mut rig, &mut player, 8);
    let held = rig
        .server
        .world()
        .entities()
        .iter()
        .find(|entity| entity.kind == player_presence::player_kind())
        .and_then(|entity| entity.components.get::<entities::Inventory>().unwrap())
        .expect("the player has an inventory");
    assert_eq!(held.count_of(&"base_blocks:stone".parse().unwrap()), 2);
    player.send_command(&format!("/tp 16.5 {} 16.5", GROUND + 4));
    ticks(&mut rig, &mut player, 3);

    // Walking: falling, walking about and jumping, then flying again and teleporting.
    player.send_command("/fly");
    ticks(&mut rig, &mut player, 100);
    for (keys, yaw, count) in [
        (&[KeyCode::KeyW][..], 0.4, 60),
        (&[KeyCode::KeyW, KeyCode::Space][..], 0.4, 30),
        (&[KeyCode::KeyW, KeyCode::ControlLeft][..], -1.0, 60),
    ] {
        player.camera.yaw = yaw;
        player.hold(keys);
        ticks(&mut rig, &mut player, count);
    }
    player.hold(&[]);
    player.send_command("/fly");
    player.send_command("/tp 20 140 20");
    ticks(&mut rig, &mut player, 20);
    drop(player); // closes the recording

    let stream = std::fs::read(&path).unwrap();
    let registries = rig.content.registries();
    let saved = rig.server.save(&registries).unwrap().world;
    let _ = std::fs::remove_dir_all(&directory);
    (hash(&stream), stream.len(), hash(&saved))
}

#[test]
fn the_script_assumes_the_ground_it_is_built_on() {
    let mut rig = Rig::new();
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    let camera = above_ground(&player, 16, 16, 3.0);
    // The camera is 3 above the voxel over the ground.
    assert_eq!(common::voxels_of(&camera)[1].floor() as i128 - 4, GROUND);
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

/// Stream hash, stream length, saved-world hash. The stream changed once in Phase 25c, and only in
/// the reply to the unknown command `/nonsense`, which now lists `/help` and the commands' arguments
/// (49 bytes longer; checked by restoring the old text, which gave the old hash); the saved world did not.
/// Phase 27c: the stream hash changed once, for the protocol version in the welcome (3, was 2); the length and the
/// saved world did not, and setting the version back to 2 gave the old hash.
/// Phase 27e: the stream hash changed once, and the length by 38 bytes (the challenge frame: kind, 32 bytes, framing) for the
/// protocol version (4, was 3) and the challenge, and because a join takes a tick longer, so the game has run a tick more
/// when the player arrives. Checked, not assumed: the old code with an idle server tick before each join, and this stream
/// with the challenge taken out and the welcome's version set back to 3, give the same hash and the same saved world (which did change, because the world is a tick older when the player is in it).
/// Phase 27f: players are entities. The stream no longer has the `Players` message (every player's pose, told to everyone every
/// tick whatever they watched); it has the entity messages for the players in the region the client watches (so the scripts
/// now ask for their view each tick, as a window does, which Cave's already did), and the saved world holds its players.
/// Checked by what the stream holds, not by a control run: one player spawned once and 120 changes as it moves.
/// Phase 27g: the player kind has an inventory component, nine empty slots told to clients: 28 bytes (a 17 byte
/// identifier and 11 bytes of value) in each spawn of a player, and a different saved world (the players in it hold one). Besides that, the world
/// description names the new entity kind (27 bytes) and the player is told the game mode when it joins (a 30 byte frame):
/// +85 bytes, 7,177,754 to 7,177,839 (checked before the script below was added). The script then grew an items
/// segment: two stones built, broken in survival, falling, joining into a stack of 2, and collected (asserted), and
/// the world is left in survival, so it saves its game mode: 7,177,839 to 7,181,819.
/// Phase 28: the welcome carries the package data (how every block looks, the view channels), and the protocol version is 5. The
/// package is 1,345 bytes and its length takes 2 more: 7,181,819 to 7,183,166, the saved world is the same. The hash changes with the bytes.
/// Phase 29: Cave declares the property `voxunami_cave:placeable` and sets it on the six blocks a player can place, so its package grows
/// from 1,345 to 1,647 bytes (+302): 7,183,166 to 7,183,468; the saved world is the same.
/// Phase 32h (a walker slides along terrain walls): the walking stage had the player stand still against a hillside wall for about a
/// hundred steps (the controller lost the slide, see `walking.rs`); now it slides on, so the stream holds the moves it did not have:
/// the stream hash changed and the length by 1,478 bytes (7,183,468 to 7,184,946); the saved world did not (the session ends with a
/// teleport, which is probably why). Checked by tracing the old code: in this session the first move of a step came out as under a
/// tenth of what was asked at 104 steps, all at one place, to the bit, which is the walker stuck on the hillside wall.
/// Phase 32h: the command `/ship` is in the reply to `/nonsense`, which lists the commands: 29 bytes, 7,183,468 to 7,183,497; the saved
/// world is the same. Checked by a control run: with the plugin of the command left out of the list the old values came back.
/// Both together (the slide, then the command): 7,183,468 + 1,478 + 29 = 7,184,975 bytes. Taken on Windows and Linux; the two agree.
/// Phase 32g, after: `/tp` tells the player where they are (`PlayerPlaced`, so that the client watches around the new place even when it is
/// far from the camera). The script teleports six times and each message is 45 bytes: +270, 7,183,468 to 7,183,738; the saved world is the same.
/// All three together (the slide, the command, the teleports): 7,183,468 + 1,478 + 29 + 270 = 7,185,245 bytes.
/// Docking, part 1 (2026-10-22): the engine declares three more block properties (`engine:marked_face`, `engine:mark_color`, `engine:docking_face`), and the welcome carries them in
/// the package's schema: 432 bytes, measured by encoding the three declarations alone (not assumed), 7,185,245 to 7,185,677. The saved world is the same, and no message changed, so the protocol
/// version stays 6.
/// Docking, part 2 (2026-10-22): Cave has a block more, the creative-only dev docking port. The welcome grows by 395 bytes, 7,185,677 to 7,186,072: the package by 364 (the block's
/// definition 207, its entry 32 and the declaration of the property `voxunami_cave:creative_only` 125, measured by encoding each alone) and, read and not measured separately, 31
/// for its item (the 30 characters of its identifier and a length). The saved world changes too, as a world file lists the blocks of its game.
/// Every block in every orientation (2026-10-22): the solid blocks and the lamp have a state for each way they stand (stone, dirt, grass and wood have 19: whole, six
/// slabs, twelve stairs), so their definitions carry more shapes. The welcome grows by 528 bytes, 7,186,072 to 7,186,600, all of it the package, which went from 2,443 to
/// 2,971 bytes (measured by encoding it). The saved world is the same: the numbers of the states it holds are the same.
/// Gravity of 5 metres a second a second and a jump of 3.6 (2026-10-22; was 32 and 9, a jump of the same height). The welcome and the package are the same bytes, and the saved
/// world is the same (every player ends where they stood); the stream is 210 bytes longer, 7,186,600 to 7,186,810, and its hash is not the same: the players fall and jump more
/// slowly, so the stream holds more ticks of their motion. (Read from what changed, and not measured separately.)
/// Orientation, one channel for every block (2026-10-22): the game has a channel more, `base_blocks:block_orientation`, and the engine declares three more block properties
/// (`engine:mark_both_ends`, `engine:front_face`, `engine:axis_face`). The stream is 619 bytes longer, 7,186,810 to 7,187,429, with the same 6,934 frames, and the saved world
/// is not the same (its bricks have a channel more). Measured, by recording the stream of this script with the code before and after and comparing them frame by frame: the welcome
/// is 74 bytes longer: the package by 39 (measured by encoding it, 2,971 to 3,010 bytes; +466 for the three declarations, measured by encoding them alone, and so -427 for the
/// shorter list of shapes of the solid blocks, which now have seven states and not nineteen, read and not measured separately) and 35 for the channel in the description of the world; 109 frames that carry a whole brick are 5 bytes longer each (the new channel of
/// the brick: 545), and 5,747 frames of changes to a brick have the same length and another digest of the brick (the digest covers the channels, and there is one more). Nothing else
/// differs: 74 + 545 = 619.
/// Orientations are `f64` (Phase 38a, 2026-10-23; protocol 7, the sections that hold poses at version 2): a pose is 16 bytes longer. Measured by recording the stream of the script with the code before and after and comparing the frames one by one: the same number of frames, every frame the same except those that carry a pose, and the welcome (version 7, same length):
/// 6,934 frames, 6,765 identical; 169 poses in 168 of the other 169 frames (3 spawns and 165 changes, one frame carrying two; the 169th is the welcome), 169 x 16 = 2,704: 7,187,429 to 7,190,133. The saved world changed (it holds the players' poses).
/// Planets as ships (Phase 39c, 2026-10-24; protocol 8): the welcome says version 8 (same length) and a ship that is told of has a byte more for its terrain. The stream hash moved once, for the version: the code of the commit before with only the version raised to 8 gives this hash, and the length is the same, so none of the frames of this script tells of a ship. The saved world is the same.
/// A planet generator in the table (Phase 39d, 2026-10-24; `base_blocks:small_planet_v1`, registered after the rolling hills so that the hills keep their number): the welcome lists the generators of the world, and so does the
/// saved world. The stream grows by 28 bytes, 7,190,133 to 7,190,161, which is the identifier (a byte for its length and 27 for the name) and nothing else (measured by the length, not frame by frame);
/// the saved world's hash changed with its table of generators. Taken on Windows; Linux is checked to agree.
/// The empty generator in the table (Phase 39f, 2026-10-24; `base_blocks:empty_v1`, after the planet's, for the space of a new world): the same again, 21 bytes more, 7,190,161 to 7,190,182, which is the identifier (20 characters and a byte
/// for their number) and nothing else (measured by the length, not frame by frame). The script runs in the overworld alone (`new_overworld_world`), as it always did: a new world is space with a planet in it.
/// The clock (`engine:clock`, 2026-10-26, Phase 40a): the saved world hash moved once more, because a world that has ticked writes its time, and these sessions end at a tick. The stream
/// (its hash and its length) did not move: the clock is not in any message. Windows and Linux agree.
/// Coordinates of up to 128 bits (2026-10-27; protocol 9, the plain sections at version 2, the sections that hold poses and the generators at version 3): a coordinate is a length byte and
/// the bytes of its zigzag value, and the octree of generator assignments is 116 levels deep where it was 56. Measured as the 2048 script was: the stream recorded with the code of the
/// commit before and with this, and every message decoded and compared: 6,934 messages in both, 6,927 the same value for value; the welcome (it says version 9 and carries the world
/// description, whose sections are the new versions) and six `player_presence:placed` messages (a game message, whose payload holds a brick: one byte longer for each coordinate,
/// `6, 0, 0` before and `1, 6, 0, 0` after) differ. The bytes 7,190,182 to 7,203,981, 13,799 more, are the same values written longer. The saved world is different (the same sections, at
/// the new versions). Windows and Linux agree.
/// The great rivers (2026-10-27): a block (`base_blocks:great_river_water`), a generator (`base_blocks:great_rivers_v1`) and a command (`/river`). The stream grows by 152 bytes, 7,203,981 to
/// 7,204,133, and the saved world's hash changes with its tables of blocks and generators. Measured by control runs, not assumed: with the block and the generator left out of the plugin and the
/// command in, the stream is 7,203,997 (16 bytes: the command in the reply to `/nonsense`) and the saved world is the old one to the hash; with the generator alone it is 28 bytes more (the
/// identifier, 27 characters and a length), with the block alone 108 more; 16 + 28 + 108 = 152. The session runs in the overworld alone, so nothing of the river is in it.
/// Places (2026-10-27): `/tp` goes to places, and `/river` is gone (it was the first of them). Only the list of the commands in the reply to `/nonsense` is in the stream: `/river [WHERE], `
/// is 16 bytes fewer and `/tp [WHERE] [NUMBERS...]` for `/tp X Y Z` 15 more, so 7,204,133 to 7,204,132 (worked out before it was run, and the run gave it). The `/tp` the script does
/// are of the old form and answer as they did. The saved world is the same.
/// The world's clock in the welcome (2026-10-28; protocol 10): the welcome carries a `u64` more, the time of the world at its tick, and says version 10. Predicted before the run and then seen
/// in all four pinned streams: 8 bytes more (7,204,132 to 7,204,140) and the saved world the same to the hash (nothing is saved that was not). The stream hash moved for those 8 bytes and the version.
/// Cave's generators are Cave's (2026-10-30; the F5 move out of `terrain` and `base_blocks`): their identifiers are `voxunami_cave:...` where they were `base_blocks:...`, and that is all that
/// changed. Checked, not assumed: with the five identifiers (four generators and the planet family) written back as they were, this session gave the old values below to the digit; with the new ones it is
/// 10 bytes longer (the welcome and the saved world name them) and the hashes differ because the bytes do.
/// Rapier in f64 (2026-11-01): the stream hash is 17_151_338_716_148_404_135 before and the stream 7,204,150 bytes, 600 fewer now. The saved world is the same to the hash, which is the control that
/// matters: what was built, broken and grown is what it was, and only the numbers the solver gives (the poses and speeds of ships and bodies in the stream) differ. The 600 bytes are not
/// accounted for message by message; they are in the size of the messages that carry those numbers, and the arrangement test below, which runs the same session with the plugins listed in
/// other orders, gives the same values as this one.
/// Positions and angles are `f64` (2026-11-02; protocol 11, the sections that hold poses at version 4, the terrain at 3): the stream is 7,205,917 bytes where it was 7,203,550, 2,367 more (the offsets and
/// angles are 4 and 8 bytes longer, and the numbers the solver gives are not the ones they were), and the saved world is different (the sections are the new versions). Control, as for the other
/// two games' sessions but by the end state, because the solver's numbers are in this stream: the old build and this one printed every entity at the end of the script (the player, and the stack of
/// stone they picked up and dropped): every coordinate is the same to the 9 decimals printed. Hashes before: 18_195_685_852_877_378_881 and 7_542_728_601_885_368_666.
/// Faces in colours of their own are a field of a definition and not three properties (block-textures step 1, 2026-11-07): the package loses the declarations of `engine:marked_face`,
/// `engine:mark_color` and `engine:mark_both_ends` and gains, for each block, a count of coloured faces (and the three face properties are of a kind of their own, one byte). Voxunami Cave's package is
/// 3,088 bytes before and 2,642 now (446 fewer, measured by `block_golden.rs`, which pins the package), and the stream is 446 bytes shorter, 7,205,917 to 7,205,471: the
/// welcome is the only place the package is in it. Predicted from the package pin before the run and then seen. The saved world is the same to the hash (10_204_815_550_639_449_865): nothing is saved that was not.
/// Blocks carry their pictures' base name and whether their colour follows them (block-textures step 3, 2026-11-07): two bytes more for each block in the package, a flag for the texture and a flag for the colour.
/// Voxunami Cave has 9 blocks: its package is 2,642 bytes before and 2,660 now (measured by `block_golden.rs`, which pins the package), and the stream is 18 bytes longer, 7,205,471 to 7,205,489: the
/// welcome is the only place the package is in it. Predicted from the number of blocks before the run and then seen. The saved world is the same to the hash (10_204_815_550_639_449_865): nothing is saved that was not.
/// Textures on the base blocks and the dev docking port (block-textures step 3, 2026-11-07): their `color` is gone from their files and follows their pictures, and each names its pictures (`base_blocks:stone`,
/// `base_blocks:log`, ...), which the package carries. Cave's package is 2,660 bytes before and 2,782 now (measured by `block_golden.rs`, which pins the package), and the stream is 122 bytes longer, 7,205,489 to 7,205,611:
/// the welcome is the only place the package is in it, and the colours are the same width as the colours they replace. Predicted from the package pin before the run and then seen. The saved world is the same to the hash
/// (10_204_815_550_639_449_865): nothing is saved that was not.
/// The package carries the pictures of the blocks (block-textures step 4, 2026-11-07): the tiles as raw pixels, smallest size first, after the ambient light, and a block that has pictures says where its
/// three are. Nine blocks cost a flag each, the six that have pictures say where their three are (6 bytes each), and the nine tiles of 16 by 16 are 9 x 1,024 bytes with 3 bytes for the list: 9 + 36 + 9,219 = 9,264 bytes. Voxunami Cave's package is 2,782 bytes before and 12,046 now (measured by `block_golden.rs`, which pins the package), and the stream is 9264 bytes longer, 7,205,611 to 7,214,875: the
/// welcome is the only place the package is in it. Predicted by counting the bytes before the run and then seen. The saved world is the same to the hash (10_204_815_550_639_449_865): nothing is saved that was not.
/// The docking port has a line, its top, as well as a front (2026-11-08, so that its top goes away from the surface it is put against, as a log's does): one more property, which is its name (17 bytes: the lengths of the namespace and of the
/// name and their 15 letters), a flag that it is for every state, its value (a face) and a count of the states it is set for, 17 + 1 + 1 + 1 = 20 bytes. I predicted 2, forgetting that a property is written by its name, and counted after the run. Voxunami Cave's package is
/// 12,046 bytes before and 12,066 now (measured by `block_golden.rs`), and the stream is 20 bytes longer, 7,214,875 to 7,214,895: the welcome is the only place the package is in it. The saved world is the same to the hash (10_204_815_550_639_449_865).
/// The dev command seat and the dev rocket engine, merged from the branch that made them (2026-11-08; there they were two blocks and a message, and their colours the old mark properties, here they are the
/// `face_colors` of their definitions): the package is 12,066 bytes before and 12,399 now (+333, measured by `block_golden.rs`, which also pins the table, where the seat's back and bottom are one palette entry and the engine's
/// exhaust another), and the stream is 396 bytes longer, 7,214,895 to 7,215,291. **The saved world's hash, 17_018_755_794_665_956_377, is the one the branch that made the seat and the engine pinned for the same script**: the saved world
/// names the blocks and not their colours, so the two ways of colouring them give the same world. These numbers were measured, not predicted. *Believed, not checked:* the 63 bytes of the stream that are not the package are the
/// declaration of the flight readout's message that branch added to the welcome.
/// Leaves and glass (2026-11-08): two blocks of the base blocks, numbered 8 and 9 (the dev blocks became 10 to 12), two placeable items, two more bytes in each of the 13 definitions (whether light passes, and the transparency mode) and the two pictures (16 by 16, 1,024 bytes each of
/// pixels) in the package, which is 12,399 bytes before and 14,669 now (+2,270, measured by `block_golden.rs`, which also pins the table), and the stream is 2,307 bytes longer, 7,215,291 to 7,217,598. *Believed, not checked:* the 37 bytes of the stream that are not the package are the two
/// items. **The saved world's hash moved** (17_018_755_794_665_956_377 to 14_691_099_892_887_363_969), because the world names the blocks it knows and the registry has two more; the script does not place a leaf or a pane. (The stream hash
/// had also moved before this, with the pictures edited since 2026-11-07: a baseline run at the commit before leaves and glass failed `block_golden.rs` too, so the stream was most likely stale, and was not run separately.)
/// The dev ball joint (2026-11-09, `decisions/joints-and-cars.md`, step 2): the engine declares `engine:joint_face` and Cave has one block more, which is a placeable item. The package is 14,669 bytes before and 15,038 now (+369:
/// the declaration 198 and the block with its entry 171, `block_golden.rs`), and the stream is 398 bytes longer, 7,217,598 to 7,217,996: the 29 more are the item (its 28 characters and a length), as with the dev
/// docking port's. Predicted before the run (369 + 29 = 398) and then seen. **The saved world's hash moved** (14_691_099_892_887_363_969 to 15_594_210_036_057_493_535), as predicted, because the world names the blocks
/// it knows and the registry has one more; the script does not place the joint. Taken on Windows; Linux (WSL) gives the same stream hash, length and saved world hash, and the same package and block table.
/// The suit thrusters (2026-11-11): Cave has a command more, `/thrusters`, and the script sends `/nonsense`, whose answer lists every command: the stream is 12 bytes longer, 7,217,996 to 7,218,008 (", /thrusters" is
/// 12 characters), predicted from the cause before the new number was taken. **The saved world's hash did not move.** Taken on Windows; Linux has not been run for this change.
/// Companion pictures (2026-11-12): the package the stream carries has a byte of flags before each picture, 11 bytes more, 7,218,008 to 7,218,019 (the same 11 as the package pin in `block_golden.rs`, seen and not
/// predicted); the saved world's hash did not move. Windows only.
/// Bumps (2026-11-12): dirt has a normal picture, so the package grew by 1,024 bytes (`block_golden.rs`) and the stream by 1,025, 7,218,019 to 7,219,044, predicted as 1,024 and seen as 1,025. **Believed, not
/// measured:** the extra byte is the length of the welcome frame, a LEB128 number, taking a third byte as the frame passes 16,383 (the package alone is 16,073, and the frame has the rest of the welcome
/// round it; an earlier note above says the same of a package that grew). The saved world's hash did not move. Windows only.
/// Ambient occlusion (2026-11-13): the stream's hash moved to 1_351_320_025_595_871_517 and nothing else did (the length 7,219,044 and the saved world are the same: only the blue of dirt's normal picture changed, in the package at the start of the stream).
/// The lamp's picture (2026-11-13): the stream is 1,049 bytes longer (the package's 1,048 and one more, that I believe is the frame's length number as before, not measured), its hash moved to 6_558_331_654_068_808_049, and the saved world's did not.
/// The placeholder specular pictures (2026-11-13): the stream is exactly 2,048 bytes longer (the package's, 7,220,093 to 7,222,141; no length number crossed a byte boundary), its hash moved to 15_826_922_587_325_389_508, and the saved world's did not.
/// A ship may be told of as far away (2026-11-17; protocol 12): the stream's hash moved to 139_190_248_021_624_789 and nothing else did (the length and the saved world are the same: the version in the welcome is the only byte that
/// changed). With the version put back to 11 the old hash, 15_826_922_587_325_389_508, came back.
/// Free regions in an interest (2026-11-23; protocol 13): the stream is 5 bytes longer (7,222,141 to 7,222,146: the count of free regions in each of its 5 `InterestChanged`), its hash moved to 15_858_216_659_142_805_030 for that and for the
/// version in the welcome, and the saved world's did not. Checked by taking the stream apart: with the count taken out of those frames and the welcome's version put back to 12, the old hash, 139_190_248_021_624_789, and the old length came back.
/// Chat and nicknames (2026-11-24; protocol 14): the welcome says what the server made of the player's name ("player": a length byte and six letters), 7 bytes more (7_222_146 to 7_222_153, predicted), and says version 14, so the stream's hash moved to 5_683_406_848_498_704_113; the saved world's did not. Checked by taking the stream apart (`docs/history/spikes/scripting/take_apart_recording.py`: the welcome with its version put back to 13 and its nickname taken out, the records' lengths and checksums made again): the old length and the old hash, 15_858_216_659_142_805_030, came back.
/// Subcommands in `CommandSpec` (2026-11-25, scripting phase 3): `/level` is a tree, and the list of commands in the reply to `/nonsense` shows it as `/level [list|go]` where it showed `/level [SUBCOMMAND...]`: 6 bytes fewer (7_222_153 to 7_222_147, worked out from the two strings, 13 characters and 7), and the stream hash moved to 16_710_668_691_826_245_687; the saved world's did not. Control run, not assumed: with the old text for that one line put back the old hash and length came back to the digit.
/// The command `/joint` (2026-11-23, `decouple`): the script sends `/nonsense`, whose answer lists every command, and the list has ", /joint ACTION" more: 15 bytes, 7,222,141 to 7,222,156, predicted from
/// the cause before the new numbers were taken. The saved world's hash did not move. **Control:** with the command's registration taken out, the old hash, length and saved world come back. Windows only.
/// `/joint` got an optional argument (2026-11-24, `immobilize [SECONDS]`): the list has " [SECONDS]" more, 10 bytes, 7,222,156 to 7,222,166, predicted from the cause; the saved world's hash did not move. **Control:** with the optional
/// argument left out of the registration, the old hash and length came back (checked).
/// Both together (the merge of 2026-11-24): the lengths add, 7,222,146 + 25 = 7,222,171; the hash is measured.
/// The dev hinge joint (2026-11-25): the engine declares `engine:hinge_face` and Cave has one block more, a placeable item. The stream is 480 bytes longer, 7,222,171 to 7,222,651: the package's 450 (`block_golden.rs`) and
/// the 30 of the item (its 29 characters and a length), predicted before the run and seen. **The saved world's hash moved** (15_594_210_036_057_493_535 to 13_405_604_663_063_795_900), because the world names the blocks it
/// knows and the registry has one more; the script does not place the joint. Windows only.
/// The dev axle joint (2026-11-25): the stream is 255 bytes longer, 7,222,651 to 7,222,906: the package's 226 (`block_golden.rs`) and the 29 of the item (its 28 characters and a length). The saved world's hash moved (the registry has one
/// more block). Windows only.
// Both together (the merge of 2026-11-29): main's 7,222,906, plus chat's 7, less the 6 of the `/level` line: 7,222,907; the hash is measured.
// The cave's commands as trees (2026-11-29): the list of commands in the reply to `/nonsense` names their subcommands (`/gamemode [creative|survival]`, `/joint lock|unlock|...`, `/light [classic|multiscale]`, `/ship create|push|...`), 10 + 24 + 5 + 46 = 85 bytes more, 7,222,907 to 7,222,992; the sum of the four strings is what the run gave. The saved world's hash did not move.
// `/perm` (2026-11-29, scripting phase 4a): the player of this session is root, being in the process, so the list of commands in the reply to `/nonsense` names `/perm [group]`, `, ` and 13 bytes, 15 in all, 7,222,992 to 7,223,007, as predicted. The saved world's hash did not move (a world with no op saves nothing of permissions).
// Rules (2026-11-30, scripting phase 4b): that entry names ten more subcommands, `|grant|deny|revoke|ban|unban|why|what|who|rules|log`, 51 bytes, 7,223,007 to 7,223,058, as predicted; with those 51 taken out of the reply again the old hashes came back. The saved world's hash did not move (rules are the server's, not the world's).
// `/shared_variable` (2026-12-03, scripting phase 6): the list of commands in the reply to `/nonsense` names it and its subcommands, `, /shared_variable grant|revoke|list|rules|why`, 46 bytes, 7,223,058 to 7,223,104, as counted. **Control:** with the command left out of the list (that one line), this test and `play.rs` passed with the old numbers. The saved world's hash did not move (no shared variable is made). Windows only.
// `/shared_function` (2026-12-07, scripting phase 7): the list of commands in the reply to `/nonsense` names it and its subcommands, `, /shared_function call|grant|revoke|list|rules|why`, 51 bytes, 7,223,104 to 7,223,155, as predicted from the string (2 + 16 + 1 + 32). The stream's hash moved to 15_566_521_966_114_396_544; the saved world's did not (no function is made, so no section is written). **Control, run:** with the command left out of the list (that one line), this test passed with the old numbers, to the digit. Windows only.
// Marks (2026-12-07): that entry names three more subcommands, `|mark|unmark` and `|calls`, 12 + 6 = 18 bytes, 7,223,155 to 7,223,173, as predicted from the strings. The stream's hash moved to 121_018_833_340_437_326; the saved world's did not (marks are the server's, not the world's). **Control, run:** with the three left out of the command's tree, this test passed with the old numbers. Windows only.
// Loans (2026-12-07): that entry names two more subcommands, `|lend|take_back`, 15 bytes, 7,223,173 to 7,223,188, as predicted. The stream's hash moved to 14_922_073_175_431_588_958; the saved world's did not (loans are the server's). **Control, run:** with the two left out of the command's tree, this test passed with the old numbers. Windows only.
// Protocol 15 (2026-12-07, code may be 8,192 bytes): the welcome says version 15, so the stream's hash moved; its length and the saved world's hash did not. **Control, run:** with the version set back to 14, this test passed with the old numbers. Windows only.
// Screens (2026-12-08): the list of commands in that reply names `/screen dismiss`, `, ` and 15 bytes, 17 in all, 7,223,188 to 7,223,205, and the welcome says protocol 20 (the stream's hash moved to 8_747_270_668_784_147_205). **Control, run:** with the command left out of the list and the version put back to 15, this test passed with the old numbers. The saved world's hash did not move. Windows only.
// The same days on the graphics branch:
// A replaced package (2026-11-16; protocol 12): the stream hash changed once, for the protocol version in the welcome (12, was 11); the length and the saved world did not,
// and with the version put back to 11 the old hash, 15_826_922_587_325_389_508, came back.
// `/reload` (2026-11-16): the reply to an unknown command lists the commands, and `, /reload` is 9 bytes: the stream is exactly 9 longer, its hash moved to 2_788_844_366_013_613_380,
// the saved world's did not, and with the plugin taken out the old hash, 139_190_248_021_624_789, came back (run).
// The leaves' specular picture painted again (owner, 2026-11-18; see `block_golden.rs`): the package is in the stream, with the same length, so the stream hash moved to
// 4_187_105_416_434_774_926, and the stream's length and the saved world's hash did not.
// The owner's five companions in the package (2026-11-18; see `block_golden.rs`): the stream is exactly 5,120 bytes longer (7,222,150 to 7,227,270), its hash moved to 2_646_309_225_932_220_837,
// and the saved world's did not.
// Packs a client keeps as files (2026-11-22; protocol 13): the stream hash changed once, for the protocol version in the welcome (13, was 12); the length and the saved world did not,
// and with the version put back to 12 the old hash, 2_646_309_225_932_220_837, came back (no pack is replicated here, so no list is sent).
// Whether the packs are the whole (2026-11-23; protocol 14): the stream hash changed once, for the protocol version in the welcome (14, was 13); the length and the saved world did not,
// and with the version put back to 13 the old hash, 8_352_820_050_690_785_866, came back.
// Pack hashes are BLAKE3 (2026-11-26; protocol 15): the stream hash changed once, for the protocol version in the welcome (15, was 14); the length and the saved world did not,
// and the old stream hash, 13_343_156_623_870_405_502, passed with the new hashes while the version was still 14.
// `/dev_discover_material` (2026-11-30): the reply to an unknown command lists the commands, and `, /dev_discover_material [ID...]` is 32 bytes: the stream is exactly
// 32 longer (7,227,270 to 7,227,302), its hash moved from 13_200_870_550_492_368_805, the saved world's did not, and with the plugin left out the old pins passed (run). Windows only.
// `main` merged into the materials branch (2026-11-30; protocol 16): predicted before the run as what each side added to the base of both, 7,222,141: the branch's 5,161 (`/reload`, the owner's
// pictures, `/dev_discover_material`) and main's 765 (free regions, `/joint`, the hinge and axle joints), 7,228,067; the saved world is main's (the branch had not moved it).
// Seen as predicted, length and saved world; the stream's hash is measured, 18_205_416_422_950_708_265.
// A planet's materials told to a client (2026-11-30; protocol 17): only the stream's hash changed, for the version in the welcome; with the version put back to 16 the
// old values passed. This session has no planet, so it is told none.
// Materials met away from their planet (2026-12-01; protocol 18): only the stream's hash changed, for the version in the welcome; with the version put back to 17 the
// old values passed. This session has no materials, so it is told none.
// 64 colour families (2026-12-02; protocol 19): only the stream's hash changed, for the version in the welcome; with the version put back to 18 the
// old values passed. This session has no materials, so it is told none.
/// Moved on 2026-12-04 by the declaration of `engine:friction` in the package: 114 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
/// Moved again on 2026-12-06 by the declaration of `engine:restitution`: 153 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// 2026-12-08: the declaration of `engine:strength` and the strengths of blocks makes the package the welcome carries 377 bytes longer, and the stream with it (hash 10_242_951_601_821_913_209 before); the saved world did not move. Control, run: with both taken out, the old pins passed.
// Moved on 2026-12-04 by the declaration of `engine:friction` in the package: 114 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// Moved again on 2026-12-06 by the declaration of `engine:restitution`: 153 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
// The graphics branch merged into `main` (2026-12-08; protocol 21): the length predicted before the run as what each side had added to their common base,
// 7,223,205 + 7,228,334 - 7,222,906 = 7,228,633; the stream's hash is measured.
// Looks by name (2026-12-08; protocol 22): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 21, the old pins passed.
// Screen files in the package (2026-12-08): Cave's two screens and its looks are 1,103 bytes, predicted from the files before the run: the stream is 7,228,633 to 7,229,736. The saved world's hash did not move.
// Languages in the package (2026-12-08): the count of them is one byte more (none yet).
/// Moved on 2026-12-10 by the declarations of the four `engine:squish_*` properties: 596 bytes more in the stream; the saved world's hash did not move (see `block_golden.rs`).
/// Moved on 2026-12-10 by the three squishy dev blocks: 664 bytes more in the stream, and the saved world's hash, which lists the blocks (see `block_golden.rs`).
// 2026-12-11: the stream's hash (not its length, nor the saved world) moved from 8_107_331_406_773_343_436 by the description of `engine:squish_depth` (at most 900, was 500), which every game's package carries, and by the dev waterbed being 800 deep. Control, run: with the old text and depth put back, the old pins passed.
// 2026-12-11 (squishy blocks, phase 5): the declarations of `engine:squish_slow_return`, `squish_firming` and `squish_crumple` make the package 440 bytes longer in every game and move the stream's hash; the saved world's hash did not move. Control, run: with the three taken out, the old pins passed.
// Rails told once (2026-12-15; protocol 23): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 22, the old pins passed.
// Time warp (2026-12-21; protocol 24): the version in the welcome, and `/time [show|rate|set|skip]` in the reply to an unknown command, which this session asks for: the list is 28 bytes longer (7,231,814 to 7,231,842, predicted before the run from the text). The saved world's hash did not move. **Control, run:** with the version set back to 23 and the command taken out, the old pins passed.
// The sky's real dates (2026-12-22; protocol 25): only the stream's hash changed, for the version in the welcome. **Control, run:** with the version set back to 24, the old pins passed.
// The calendar in the welcome (2026-12-22): one byte more a welcome, that this world's sky has none; the saved world's hash did not move. **Control, run:** with the byte taken out of the message, the old pins passed.
// Protocol 26 (2026-12-22): only the stream's hash changed, for the version in the welcome. **Control, run:** at 25, with the same code, the old pin passed.
// Bodies seen from far off (2026-12-22; protocol 27): the package ends its screens with the looks of the bodies, 340 bytes for the 11 of Cave (a count of 1, and for each its name and 5 bytes), and the version is in the welcome; the saved world's hash did not move. **Control, run:** with the list taken out of the bytes and the version set back to 26, the old pins passed.
const PINNED: (u64, usize, u64) = (
    15_952_547_124_689_112_535,
    7_232_183,
    7_538_707_499_472_836_009,
);
