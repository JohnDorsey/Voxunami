//! The Voxunami launcher: one program that starts any of the games, and opens a recording with the
//! game that made it.
//!
//! ```text
//! voxunami                      lists the games
//! voxunami cave [options]       plays Voxunami Cave
//! voxunami replay FILE [options]  watches a recording, in whichever game made it
//! ```
//!
//! Games are compile-time crates listed in [`GAMES`]; adding a game is adding a line there.

use std::path::Path;

use namespaced_id::NamespacedId;

type Command = fn(Vec<String>) -> Result<(), String>;

/// A game the launcher can start.
#[derive(Debug)]
pub struct Game {
    /// What to type after `voxunami`.
    pub command: &'static str,
    pub title: &'static str,
    /// The id recordings of the game carry in their welcome.
    pub id: fn() -> NamespacedId,
    pub play: Command,
    pub serve: Command,
    pub prepare_ships: Command,
    pub replay: Command,
    pub check_packs: Command,
    pub pack_schemas: Command,
    pub draw_screen: Command,
}

pub const GAMES: &[Game] = &[
    Game {
        command: "cave",
        title: "Voxunami Cave: the Minecraft-like game",
        id: voxunami_cave::game_id,
        play: |arguments| voxunami_cave::run_play(arguments),
        serve: |arguments| voxunami_cave::run_serve(arguments),
        prepare_ships: |arguments| voxunami_cave::run_prepare_ships(arguments),
        replay: |arguments| voxunami_cave::run_replay(arguments),
        check_packs: |arguments| voxunami_cave::run_check_packs(arguments),
        pack_schemas: |arguments| voxunami_cave::run_pack_schemas(arguments),
        draw_screen: |arguments| voxunami_cave::run_draw_screen(arguments),
    },
    Game {
        command: "2048",
        title: "Voxunami 2048: 3D 2048",
        id: voxunami_2048::game_id,
        play: |arguments| voxunami_2048::run_play(arguments),
        serve: |arguments| voxunami_2048::run_serve(arguments),
        prepare_ships: |arguments| voxunami_2048::run_prepare_ships(arguments),
        replay: |arguments| voxunami_2048::run_replay(arguments),
        check_packs: |arguments| voxunami_2048::run_check_packs(arguments),
        pack_schemas: |arguments| voxunami_2048::run_pack_schemas(arguments),
        draw_screen: |arguments| voxunami_2048::run_draw_screen(arguments),
    },
    Game {
        command: "eels",
        title: "Voxunami Eels: 3D Tron with flat eels",
        id: voxunami_eels::game_id,
        play: |arguments| voxunami_eels::run_play(arguments),
        serve: |arguments| voxunami_eels::run_serve(arguments),
        prepare_ships: |arguments| voxunami_eels::run_prepare_ships(arguments),
        replay: |arguments| voxunami_eels::run_replay(arguments),
        check_packs: |arguments| voxunami_eels::run_check_packs(arguments),
        pack_schemas: |arguments| voxunami_eels::run_pack_schemas(arguments),
        draw_screen: |arguments| voxunami_eels::run_draw_screen(arguments),
    },
];

fn usage() -> String {
    let mut text = String::from(
        "Voxunami launcher\n\nUsage:\n  voxunami GAME [options]         play a game (GAME --help for its options)\n  voxunami GAME --join HOST       play on someone else's server\n  voxunami serve GAME [options]   run a dedicated server for a game\n  voxunami prepare-ships GAME --world FILE\n                                  make the ships of a world ready to be seen from afar\n  voxunami replay FILE [options]  watch a recording, in the game that made it\n  voxunami check-pack GAME DIR    check data packs the way a server loads them\n  voxunami pack-schema GAME DIR   write the JSON Schemas of pack files\n  voxunami draw-screen GAME SCREEN FILE.png\n                                  draw a screen of a game or its packs into a picture\n  voxunami check-shader-pack DIR  check a shader pack, or a folder of them\n\nGames:\n",
    );
    for game in GAMES {
        text.push_str(&format!("  {:<8} {}\n", game.command, game.title));
    }
    text
}

/// Runs the launcher with the command line after the program name.
pub fn run(arguments: impl IntoIterator<Item = String>) -> Result<(), String> {
    let mut arguments: Vec<String> = arguments.into_iter().collect();
    if arguments.is_empty() {
        print!("{}", usage());
        return Ok(());
    }
    let command = arguments.remove(0);
    match command.as_str() {
        "help" | "--help" | "-h" => {
            print!("{}", usage());
            Ok(())
        }
        "replay" => replay(arguments),
        "serve" => serve(arguments),
        "prepare-ships" => for_game(arguments, "prepare-ships", |game| game.prepare_ships),
        "check-pack" => for_game(arguments, "check-pack", |game| game.check_packs),
        "pack-schema" => for_game(arguments, "pack-schema", |game| game.pack_schemas),
        "draw-screen" => for_game(arguments, "draw-screen", |game| game.draw_screen),
        "check-shader-pack" => game_shell::run_check_shader_packs(arguments),
        other => match GAMES.iter().find(|game| game.command == other) {
            Some(game) => (game.play)(arguments),
            None => Err(format!("unknown command {other:?}\n\n{}", usage())),
        },
    }
}

/// Runs a dedicated server for the game named first.
fn serve(arguments: Vec<String>) -> Result<(), String> {
    for_game(arguments, "serve", |game| game.serve)
}

/// Runs a command of the game named first, with the rest of the arguments.
fn for_game(
    mut arguments: Vec<String>,
    command_name: &str,
    command: fn(&Game) -> Command,
) -> Result<(), String> {
    if arguments.is_empty() {
        return Err(format!(
            "which game? usage: voxunami {command_name} GAME [options]\n\n{}",
            usage()
        ));
    }
    let name = arguments.remove(0);
    match GAMES.iter().find(|game| game.command == name) {
        Some(game) => command(game)(arguments),
        None => Err(format!("unknown game {name:?}\n\n{}", usage())),
    }
}

/// Opens a recording with the game that made it, found from the recording itself.
fn replay(arguments: Vec<String>) -> Result<(), String> {
    let Some(file) = arguments
        .first()
        .filter(|argument| !argument.starts_with("--"))
    else {
        return Err("which recording? usage: voxunami replay FILE [options]".to_owned());
    };
    let welcome =
        replay::read_welcome(Path::new(file)).map_err(|error| format!("{file}: {error}"))?;
    match GAMES.iter().find(|game| (game.id)() == welcome.game) {
        Some(game) => (game.replay)(arguments),
        None => Err(format!(
            "{file} was recorded by {}, which this launcher does not have",
            welcome.game
        )),
    }
}

#[cfg(test)]
mod tests {
    use protocol::{ClientId, Nickname, PROTOCOL_VERSION, ServerMessage, Tick, Welcome};
    use replay::ReplayWriter;

    use super::*;

    fn arguments(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    fn recording_of(game: &str, name: &str) -> String {
        let welcome = ServerMessage::Welcome(Welcome {
            protocol_version: PROTOCOL_VERSION,
            game: game.parse().unwrap(),
            client: ClientId::new(1),
            nickname: Nickname::sanitized("player"),
            ticks_per_second: 20,
            tick: Tick::ZERO,
            world_clock: 0,
            world_description: Vec::new(),
            package: Vec::new(),
        });
        let path =
            std::env::temp_dir().join(format!("launcher_test_{}_{name}", std::process::id()));
        let mut writer = ReplayWriter::new(Vec::new()).unwrap();
        writer.append(&welcome.encode()).unwrap();
        std::fs::write(&path, writer.into_inner()).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn no_command_and_help_list_the_games() {
        assert!(run(arguments("")).is_ok());
        assert!(run(arguments("help")).is_ok());
        let text = usage();
        for game in GAMES {
            assert!(text.contains(game.command) && text.contains(game.title));
        }
    }

    #[test]
    fn an_unknown_command_is_an_error_that_lists_the_games() {
        let error = run(arguments("pong")).unwrap_err();
        assert!(
            error.contains("\"pong\"") && error.contains("cave"),
            "{error}"
        );
    }

    #[test]
    fn a_game_command_reaches_the_game() {
        // The game's own help is printed and succeeds; a bad option reaches the game's parser.
        assert!(run(arguments("cave --help")).is_ok());
        let error = run(arguments("cave --bogus")).unwrap_err();
        assert!(
            error.contains("--bogus") && error.contains("Usage: voxunami cave"),
            "{error}"
        );
    }

    #[test]
    fn every_game_has_a_distinct_command_and_id_and_answers_help() {
        for game in GAMES {
            assert!(run(vec![game.command.to_owned(), "--help".to_owned()]).is_ok());
            let error = run(vec![game.command.to_owned(), "--bogus".to_owned()]).unwrap_err();
            assert!(error.contains("--bogus"), "{}: {error}", game.command);
        }
        let commands: std::collections::BTreeSet<_> = GAMES.iter().map(|g| g.command).collect();
        let ids: std::collections::BTreeSet<_> = GAMES.iter().map(|g| (g.id)()).collect();
        assert_eq!(commands.len(), GAMES.len());
        assert_eq!(ids.len(), GAMES.len());
    }

    #[test]
    fn serve_needs_a_game_that_exists_and_reaches_its_options() {
        assert!(run(arguments("serve")).unwrap_err().contains("which game"));
        assert!(run(arguments("serve pong")).unwrap_err().contains("pong"));
        for game in GAMES {
            let serve = |option: &str| {
                run(vec![
                    "serve".to_owned(),
                    game.command.to_owned(),
                    option.to_owned(),
                ])
            };
            assert!(serve("--help").is_ok());
            let error = serve("--bogus").unwrap_err();
            assert!(error.contains("--bogus"), "{error}");
        }
    }

    #[test]
    fn prepare_ships_needs_a_game_that_exists_and_reaches_its_options() {
        assert!(
            run(arguments("prepare-ships"))
                .unwrap_err()
                .contains("which game")
        );
        assert!(
            run(arguments("prepare-ships pong"))
                .unwrap_err()
                .contains("pong")
        );
        for game in GAMES {
            let prepare = |option: &str| {
                run(vec![
                    "prepare-ships".to_owned(),
                    game.command.to_owned(),
                    option.to_owned(),
                ])
            };
            assert!(prepare("--help").is_ok());
            let error = prepare("--bogus").unwrap_err();
            assert!(error.contains("--bogus"), "{error}");
        }
    }

    #[test]
    fn replay_needs_a_file_that_exists_and_a_game_the_launcher_has() {
        assert!(
            run(arguments("replay"))
                .unwrap_err()
                .contains("which recording")
        );
        assert!(
            run(arguments("replay --help"))
                .unwrap_err()
                .contains("which recording")
        );
        assert!(run(arguments("replay /no/such/file.voxreplay")).is_err());

        let foreign = recording_of("some_other_game:game", "foreign");
        let error = run(vec!["replay".to_owned(), foreign.clone()]).unwrap_err();
        assert!(error.contains("some_other_game:game"), "{error}");
        std::fs::remove_file(foreign).unwrap();
    }

    #[test]
    fn replay_hands_a_recording_to_the_game_that_made_it() {
        let ours = recording_of("voxunami_cave:game", "ours");
        // The game reads the file and gets as far as loading the world described in the welcome,
        // which this stub recording lacks: proof it was dispatched to the cave game.
        let error = run(vec![
            "replay".to_owned(),
            ours.clone(),
            "--screenshot".to_owned(),
            format!("{ours}.png"),
        ])
        .unwrap_err();
        assert!(error.contains("world description"), "{error}");
        std::fs::remove_file(ours).unwrap();
    }

    /// A folder of the tests' own, made fresh and removed afterwards.
    /// A PNG picture, 8 pixels on a side, of one colour: enough for a pack's pictures to be read.
    const PICTURE: [u8; 76] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 6,
        0, 0, 0, 196, 15, 190, 139, 0, 0, 0, 19, 73, 68, 65, 84, 120, 218, 99, 216, 178, 101, 223,
        127, 124, 152, 97, 100, 40, 0, 0, 174, 177, 201, 65, 89, 50, 116, 217, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("launcher_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, relative: &str, text: &str) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn write_bytes(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        fn argument(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn check_pack_passes_good_packs_and_reports_every_problem_of_bad_ones_with_its_file() {
        let good = Scratch::new("good_packs");
        good.write(
            "my_pack/pack.json",
            r#"{ "id": "my_pack", "depends_on": ["base_blocks"] }"#,
        );
        good.write(
            "my_pack/blocks/marble.json",
            r#"{ "color": [0.9, 0.9, 0.95] }"#,
        );
        assert_eq!(
            run(vec!["check-pack".into(), "cave".into(), good.argument()]),
            Ok(())
        );

        let bad = Scratch::new("bad_packs");
        bad.write("my_pack/pack.json", r#"{ "id": "my_pack" }"#);
        bad.write("my_pack/blocks/one.json", r#"{ "colour": [0, 0, 0] }"#);
        bad.write("my_pack/blocks/two.json", r#"{ "color": [0, 0, 7] }"#);
        let error = run(vec!["check-pack".into(), "cave".into(), bad.argument()]).unwrap_err();
        for expected in [
            "my_pack/blocks/one.json: /colour: unknown key \"colour\" (did you mean \"color\"?)",
            "my_pack/blocks/one.json: missing \"color\"",
            "my_pack/blocks/two.json: /color/2: 7 is outside 0 to 1",
            "3 problems in 1 pack; nothing was loaded",
        ] {
            assert!(error.contains(expected), "{expected:?} is not in\n{error}");
        }
        // A directory that is not there, and no game.
        assert!(
            run(vec![
                "check-pack".into(),
                "cave".into(),
                "/no/such/directory".into()
            ])
            .unwrap_err()
            .contains("cannot read this folder")
        );
        assert!(
            run(vec!["check-pack".into()])
                .unwrap_err()
                .contains("which game")
        );
        assert!(
            run(vec!["check-pack".into(), "pong".into()])
                .unwrap_err()
                .contains("pong")
        );
    }

    /// The first JSON code block after the line that starts with `heading`.
    fn json_block_after(document: &str, heading: &str) -> String {
        let after = document
            .split_once(&format!("\n{heading}"))
            .unwrap_or_else(|| panic!("pack-format.md has no heading {heading:?}"))
            .1;
        let block = after
            .split_once("```json\n")
            .unwrap_or_else(|| panic!("no JSON block after {heading:?}"))
            .1;
        block.split_once("```").expect("a block ends").0.to_owned()
    }

    /// A guide that a modder follows must be right: every example it gives in full is written into a pack and
    /// checked the way a server loads it, so the guide cannot drift from the loader.
    #[test]
    fn the_examples_in_the_pack_format_guide_pass_check_pack() {
        let guide = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../docs/reference/pack-format.md"
        ))
        .expect("the guide is in docs/");
        let packs = Scratch::new("guide_examples");
        // The guide's `pack.json` depends on `other_pack`, which must exist for the example to load.
        packs.write("other_pack/pack.json", r#"{ "id": "other_pack" }"#);
        packs.write(
            "my_pack/pack.json",
            &json_block_after(&guide, "## `pack.json`"),
        );
        packs.write(
            "my_pack/blocks/marble.json",
            &json_block_after(&guide, "## A block"),
        );
        packs.write(
            "my_pack/patches/dim_lamps.json",
            &json_block_after(&guide, "## A patch"),
        );
        packs.write(
            "my_pack/blocks/marble_slab.json",
            &json_block_after(&guide, "## Pictures"),
        );
        // The pictures that block names: a top and a side (the bottom is the top's).
        packs.write_bytes("my_pack/textures/marble_top.png", &PICTURE);
        packs.write_bytes("my_pack/textures/marble_side.png", &PICTURE);
        packs.write(
            "my_pack/bodies/moon.json",
            &json_block_after(&guide, "## A body"),
        );
        packs.write(
            "my_pack/bodies/comet.json",
            &json_block_after(&guide, "**An ellipse, in full**"),
        );
        // The screens of the guide are a pack's that depends on the game whose screens they change.
        packs.write(
            "hud_pack/pack.json",
            r#"{ "id": "hud_pack", "depends_on": ["voxunami_cave", "base_blocks"] }"#,
        );
        for (file, after) in [
            (
                "hud_pack/screens/dashboard.json",
                "**A screen** that is part",
            ),
            (
                "hud_pack/screen_additions/position.json",
                "**An addition** puts",
            ),
            ("hud_pack/styles/colours.json", "**Looks** are names"),
            ("hud_pack/languages/de.json", "**A language** file"),
        ] {
            packs.write(file, &json_block_after(&guide, after));
        }
        assert_eq!(
            run(vec!["check-pack".into(), "cave".into(), packs.argument()]),
            Ok(())
        );
        let picture = packs.0.join("dashboard.png");
        assert_eq!(
            run(vec![
                "draw-screen".into(),
                "cave".into(),
                "hud_pack:dashboard".into(),
                picture.to_string_lossy().into_owned(),
                "--packs".into(),
                packs.argument(),
                "--size".into(),
                "320x200".into(),
                "--language".into(),
                "de".into(),
            ]),
            Ok(())
        );
        let written = std::fs::read(&picture).expect("the picture was written");
        assert!(written.starts_with(&[0x89, b'P', b'N', b'G']));
        // the same with every part outlined: a picture of its own, from the same screen
        let outlined = packs.0.join("dashboard_outlined.png");
        assert_eq!(
            run(vec![
                "draw-screen".into(),
                "cave".into(),
                "hud_pack:dashboard".into(),
                outlined.to_string_lossy().into_owned(),
                "--packs".into(),
                packs.argument(),
                "--size".into(),
                "320x200".into(),
                "--language".into(),
                "de".into(),
                "--inspect".into(),
            ]),
            Ok(())
        );
        let with_outlines = std::fs::read(&outlined).expect("the picture was written");
        assert!(with_outlines.starts_with(&[0x89, b'P', b'N', b'G']));
        assert_ne!(with_outlines, written);
    }

    #[test]
    fn pack_schema_writes_the_schemas_that_name_the_games_properties_and_values() {
        let scratch = Scratch::new("schemas");
        let out = scratch.0.join("schemas");
        assert_eq!(
            run(vec![
                "pack-schema".into(),
                "cave".into(),
                out.to_string_lossy().into_owned()
            ]),
            Ok(())
        );
        for name in ["pack.schema.json", "block.schema.json", "patch.schema.json"] {
            let text = std::fs::read_to_string(out.join(name)).unwrap();
            assert!(text.contains("\"$schema\""), "{name}");
            assert!(text.ends_with('\n'));
        }
        // the files that make an interface, with the values this game's window offers
        for name in [
            "screen.schema.json",
            "screen_addition.schema.json",
            "style.schema.json",
            "language.schema.json",
        ] {
            let text = std::fs::read_to_string(out.join(name)).unwrap();
            assert!(text.contains("\"$schema\""), "{name}");
            assert!(text.ends_with('\n'));
        }
        let screen = std::fs::read_to_string(out.join("screen.schema.json")).unwrap();
        for value in ["engine:position", "voxunami_cave:selected"] {
            assert!(screen.contains(value), "{value}");
        }
        let block = std::fs::read_to_string(out.join("block.schema.json")).unwrap();
        for property in [
            "base_blocks:emission",
            "base_blocks:flammability",
            "base_blocks:passable",
            "engine:density",
        ] {
            assert!(block.contains(property), "{property}");
        }
    }

    #[test]
    fn the_pack_commands_have_help() {
        for command in ["check-pack", "pack-schema"] {
            assert_eq!(
                run(vec![command.into(), "cave".into(), "--help".into()]),
                Ok(())
            );
        }
    }
}
