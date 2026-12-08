//! The screens of a pack in a game being played (`docs/specs/pack-screens-spec.md`, section 5): opened by a key and by
//! `.screen`, the question before a button's command is sent, one screen opening another, and a script showing a screen of
//! a pack's by name.

mod common;

use common::{Player, Rig, SEED};
use game_shell::screen::{Screen, ScreenKey, ScreenText, Source};
use game_shell::{GameContent, KeyCode, RawFile, RawPack};
use ui::{Node, Panel};
use voxunami_cave::content::CaveContent;
use voxunami_cave::plugins::cave_plugins;

fn pack() -> RawPack {
    let file = |name: &str, text: &str| RawFile {
        name: name.to_owned(),
        text: text.to_owned(),
    };
    RawPack {
        folder: "menus".to_owned(),
        manifest: r#"{"id": "menus"}"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: Vec::new(),
        textures: Vec::new(),
        screens: vec![
            file(
                "main",
                r#"{"type": "screen", "key": "KeyJ", "title": "Menu", "children": [
                    {"type": "button", "text": "Survive", "command": "/gamemode survival"},
                    {"type": "button", "text": "More", "open": "menus:more"},
                    {"type": "button", "text": "Done", "close": true}]}"#,
            ),
            file(
                "more",
                r#"{"type": "screen", "title": "More", "children": [
                    {"type": "button", "text": "Back", "open": "menus:main"}]}"#,
            ),
            // (the game's own key E wins over this one)
            file(
                "greedy",
                r#"{"type": "screen", "key": "KeyE", "title": "Greedy"}"#,
            ),
            file(
                "shop",
                r#"{"type": "screen", "title": {"value": "coins"}, "children": [
                    {"type": "button", "text": "Buy", "action": "buy"}]}"#,
            ),
        ],
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
    }
}

fn setup() -> (Rig, Player) {
    let mut content = CaveContent::new();
    content.apply_packs(&[pack()]).unwrap();
    let world = content.new_overworld_world(SEED);
    let plugins = cave_plugins(&content);
    let mut rig = Rig::with_plugins(content, world, plugins);
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    (rig, player)
}

fn tick(rig: &mut Rig, player: &mut Player, count: usize) {
    for _ in 0..count {
        rig.step();
        player.advance().unwrap();
    }
}

fn screen(player: &mut Player) -> Screen {
    player.screen(&ScreenText::default())
}

/// The panel that has the player's input, with where it came from.
fn modal(player: &mut Player) -> Option<(Source, Panel)> {
    let screen = screen(player);
    let at = screen.modal()?;
    Some((screen.sources[at], screen.uis[at].root.clone()))
}

fn title(player: &mut Player) -> Option<String> {
    modal(player).and_then(|(_, panel)| panel.title)
}

/// Presses the button with this number of the panel that has the input.
fn press(player: &mut Player, number: usize) {
    let screen = screen(player);
    let action = screen
        .key(&mut None, ScreenKey::Number(number))
        .expect("there is such a button");
    player.apply_screen_action(action);
}

fn escape(player: &mut Player) {
    let screen = screen(player);
    let action = screen
        .key(&mut None, ScreenKey::Dismiss)
        .expect("it can be put away");
    player.apply_screen_action(action);
}

fn in_survival(player: &mut Player) -> bool {
    matches!(
        player.live_value("voxunami_cave:survival"),
        Some(ui::Data::Truth(true))
    )
}

#[test]
fn a_key_opens_a_packs_screen_and_a_command_is_sent_only_after_the_player_has_seen_it_and_agreed() {
    let (mut rig, mut player) = setup();
    assert_eq!(modal(&mut player), None);
    player.key_pressed(KeyCode::KeyJ);
    assert_eq!(title(&mut player).as_deref(), Some("Menu"));
    assert!(matches!(modal(&mut player), Some((Source::Opened, _))));

    press(&mut player, 1);
    let (source, question) = modal(&mut player).unwrap();
    assert_eq!(source, Source::Confirm);
    assert_eq!(question.title.as_deref(), Some("Send this command?"));
    assert!(
        matches!(&question.children[0], Node::Label { text, .. } if text == "/gamemode survival"),
        "{question:?}"
    );
    // the same number again says no: a number pressed twice sends nothing
    press(&mut player, 1);
    tick(&mut rig, &mut player, 3);
    assert!(!in_survival(&mut player));
    assert_eq!(title(&mut player).as_deref(), Some("Menu"), "still open");

    // Escape says no too
    press(&mut player, 1);
    escape(&mut player);
    tick(&mut rig, &mut player, 3);
    assert!(!in_survival(&mut player));

    press(&mut player, 1);
    press(&mut player, 2);
    tick(&mut rig, &mut player, 3);
    assert!(
        in_survival(&mut player),
        "{:?}",
        player.take_command_replies()
    );
}

#[test]
fn a_button_opens_another_screen_or_puts_it_away_and_keys_and_the_window_command_open_it_again() {
    let (_rig, mut player) = setup();
    player.key_pressed(KeyCode::KeyJ);
    press(&mut player, 2);
    assert_eq!(title(&mut player).as_deref(), Some("More"));
    press(&mut player, 1);
    assert_eq!(title(&mut player).as_deref(), Some("Menu"));
    press(&mut player, 3);
    assert_eq!(title(&mut player), None);

    assert_eq!(
        player.client_command(".screen").as_deref(),
        Some("you can open menus:greedy, menus:main, menus:more")
    );
    player.client_command(".screen menus:main");
    assert_eq!(title(&mut player).as_deref(), Some("Menu"));
    player.key_pressed(KeyCode::KeyJ);
    assert_eq!(title(&mut player), None, "its key puts it away");
    player.client_command(".screen menus:main");
    escape(&mut player);
    assert_eq!(title(&mut player), None);
    assert!(
        player
            .client_command(".screen menus:shop")
            .is_some_and(|said| said.starts_with("there is no screen \"menus:shop\" to open")),
        "a script's screen is not the player's to open"
    );

    // E is the inventory's: the pack's screen that asked for it is not opened by it
    player.key_pressed(KeyCode::KeyE);
    assert_eq!(modal(&mut player), None);
    assert!(
        screen(&mut player)
            .uis
            .iter()
            .any(|ui| ui.root.title.as_deref() == Some("Inventory"))
    );
}

#[test]
fn a_script_shows_a_packs_screen_by_name_and_wires_its_buttons() {
    let (mut rig, mut player) = setup();
    player.take_command_replies();
    let run = |rig: &mut Rig, player: &mut Player, line: &str| {
        player.send_command(line);
        tick(rig, player, 3);
        player.take_command_replies()
    };
    let said = run(
        &mut rig,
        &mut player,
        ">s = server.screens.show(get_calling_player(), 'menus:shop', values={'coins': 7}, actions={'buy': lambda screen: screen.set(coins=6)})",
    );
    assert_eq!(said, Vec::<String>::new());
    assert_eq!(title(&mut player).as_deref(), Some("7"));
    press(&mut player, 1);
    tick(&mut rig, &mut player, 3);
    assert_eq!(title(&mut player).as_deref(), Some("6"));

    for (name, why) in [
        (
            "menus:main",
            "ValueError: menus:main is shown by a player's own window, not by a script",
        ),
        (
            "voxunami_cave:hotbar",
            "ValueError: voxunami_cave:hotbar is shown by a player's own window, not by a script",
        ),
        (
            "menus:gone",
            "LookupError: there is no screen \"menus:gone\"",
        ),
    ] {
        let said = run(
            &mut rig,
            &mut player,
            &format!(">server.screens.show(get_calling_player(), '{name}')"),
        );
        assert_eq!(said, [why], "{name}");
    }
}

#[test]
fn a_players_own_folder_changes_what_their_window_draws_and_one_with_a_mistake_is_left_out() {
    let (_rig, mut player) = setup();
    let folder = std::env::temp_dir().join(format!("voxunami_cave_own_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let write = |path: &str, text: &str| {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    // their own screen, a change to the server's, a replacement of the game's, and a look
    write(
        "screens/notes.json",
        r#"{"type": "screen", "key": "KeyK", "title": "My notes", "style": "my:paper"}"#,
    );
    write(
        "screen_additions/more.json",
        r#"{"to": "menus:more", "children": [{"type": "button", "text": "Fly", "command": "/fly"}]}"#,
    );
    write(
        "screens/voxunami_cave/hotbar.json",
        r#"{"type": "screen", "shown": "always", "title": "Mine"}"#,
    );
    write(
        "styles/mine.json",
        r#"{"my:paper": {"panel": [200, 190, 160]}}"#,
    );

    player.use_interface_folder(Some(folder.clone()));
    player.key_pressed(KeyCode::KeyK);
    // (a screen with no button takes no input: it is drawn all the same)
    let notes = {
        let screen = screen(&mut player);
        let at = screen
            .sources
            .iter()
            .position(|source| *source == Source::Opened)
            .expect("the notes are drawn");
        screen.uis[at].root.clone()
    };
    assert_eq!(notes.title.as_deref(), Some("My notes"));
    assert_eq!(notes.color, ui::Color([200, 190, 160]));
    assert!(
        screen(&mut player)
            .uis
            .iter()
            .any(|ui| ui.root.title.as_deref() == Some("Mine")),
        "the hotbar is theirs"
    );
    // what a button they added would send is asked about like any other
    player.client_command(".screen menus:more");
    press(&mut player, 2);
    assert!(matches!(modal(&mut player), Some((Source::Confirm, _))));
    escape(&mut player);

    // a mistake anywhere leaves the whole folder out, and the server's screens are as they were
    write("styles/broken.json", "{");
    player.use_interface_folder(Some(folder.clone()));
    assert!(
        screen(&mut player)
            .uis
            .iter()
            .all(|ui| ui.root.title.as_deref() != Some("Mine"))
    );
    assert!(
        player
            .client_command(".screen my:notes")
            .is_some_and(|said| said.starts_with("there is no screen"))
    );
    std::fs::remove_dir_all(&folder).unwrap();
}
