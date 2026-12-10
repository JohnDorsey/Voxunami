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

/// Chooses the second button of the question with the keyboard and presses it.
fn say_yes(player: &mut Player) {
    let screen = screen(player);
    let mut focus = None;
    screen.key(&mut focus, ScreenKey::Next);
    screen.key(&mut focus, ScreenKey::Next);
    let action = screen
        .key(&mut focus, ScreenKey::Activate)
        .expect("the button that sends it is chosen");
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
    assert_eq!(question.title.as_deref(), Some("Run this command?"));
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

    // no number says yes: the key that pressed the button, pressed again, sends nothing
    press(&mut player, 1);
    assert_eq!(
        screen(&mut player).key(&mut None, ScreenKey::Number(2)),
        None
    );
    say_yes(&mut player);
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

/// A running server reads its packs again: the screens a player's window draws, and those a script can show, follow.
#[test]
fn a_reload_gives_the_players_the_new_screens_and_scripts_can_show_them() {
    use std::time::{Duration, Instant};

    use game_shell::Identity;
    use game_shell::host::{HostSettings, ServerThread};
    use game_shell::session::{Mode, Session};
    use game_shell::view::camera_at;
    use transport::Connection;
    use voxunami_cave::game::Cave;

    let directory = std::env::temp_dir().join(format!(
        "voxunami_cave_screens_reload_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    let write = |path: &str, text: &str| {
        let path = directory.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let banner =
        |words: &str| format!(r#"{{"type": "screen", "shown": "always", "title": "{words}"}}"#);
    write("live/pack.json", r#"{"id": "live"}"#);
    write("live/screens/banner.json", &banner("before"));

    let owner = Identity::from_secret([71; 32]);
    let content = game_shell::content_with_packs::<Cave>(Some(&directory)).unwrap();
    let world = content.new_overworld_world(SEED);
    let mut settings = HostSettings::of_the_player(common::VIEW_RADIUS, owner.player_key());
    settings.packs = Some(directory.clone());
    let host = ServerThread::<Cave>::start(content, world, settings).unwrap();
    let mut player = Session::<_, Cave>::connect(
        Box::new(host.connect().unwrap()) as Box<dyn Connection>,
        &owner,
        "player",
        Mode::Playing,
        common::VIEW_RADIUS,
        camera_at([16.5, 110.0, 16.5], 0.0, 0.0),
        || std::thread::sleep(Duration::from_millis(1)),
    )
    .unwrap();

    let titles = |player: &mut common::Player| -> Vec<String> {
        screen(player)
            .uis
            .iter()
            .filter_map(|ui| ui.root.title.clone())
            .collect()
    };
    let wait_for = |player: &mut common::Player, wanted: &str| {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            player.advance().unwrap();
            let now = titles(player);
            if now.iter().any(|title| title == wanted) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "gave up waiting for {wanted}: {now:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_for(&mut player, "before");

    write("live/screens/banner.json", &banner("after"));
    write(
        "live/screens/later.json",
        r#"{"type": "screen", "title": "shown by a script"}"#,
    );
    player.send_command("/reload");
    wait_for(&mut player, "after");
    player.send_command(">server.screens.show(get_calling_player(), 'live:later') and None");
    wait_for(&mut player, "shown by a script");
    drop(player);
    drop(host);
    let _ = std::fs::remove_dir_all(&directory);
}

/// What is under the pointer, when the window is asked to say.
#[test]
fn the_inspector_names_the_file_and_place_of_what_is_under_the_pointer() {
    use game_shell::screen::Whose;

    let (_rig, mut player) = setup();
    // not asked for: nothing is worked out
    assert!(screen(&mut player).traces.is_empty());
    assert_eq!(
        player.client_command(".screen inspect").as_deref(),
        Some(
            "inspecting: point at a part of a screen to see where it was written (.screen inspect again to stop)"
        )
    );
    let shown = player.screen(&ScreenText {
        status: vec!["where".to_owned()],
        ..ScreenText::default()
    });
    let size = (1280, 720);
    let laid = shown.layout(size, 2, None, &[]);
    // the slots of the hotbar: one part of the drawn screen for each of the blocks that can be placed, all written at
    // children[0].children[0], so what is found is the row of the repeat it was made for
    let slots: Vec<&ui::PartArea> = laid
        .areas
        .iter()
        .filter(|part| {
            part.path.len() == 1
                && part.area.width > 0
                && shown.sources[part.ui] == Source::Overlay(0)
        })
        .collect();
    assert!(slots.len() >= 2, "{:?}", laid.areas);
    let third = slots[1];
    let found = shown
        .inspected(&laid, third.area.x + 1, third.area.y + 1)
        .expect("the pointer is on a part");
    let Whose::File {
        screen: name,
        origin,
    } = &found.whose
    else {
        panic!("{:?}", found.whose);
    };
    assert_eq!(name.as_str(), "voxunami_cave:hotbar");
    assert_eq!(origin.path, "children[0].children[0]");
    assert_eq!(origin.rows, [1]);
    assert_eq!(found.area, third.area);
    // what the window itself puts on the screen is said to be the window's
    let status = laid
        .areas
        .iter()
        .find(|part| shown.sources[part.ui] == Source::Status)
        .expect("the status line is on the screen");
    let found = shown
        .inspected(&laid, status.area.x, status.area.y)
        .unwrap();
    assert!(matches!(found.whose, Whose::Code), "{:?}", found.whose);
    // the same again, off: nothing is kept
    player.client_command(".screen inspect");
    assert!(screen(&mut player).traces.is_empty());
}

#[test]
fn the_inspector_follows_a_screen_the_player_opens_and_says_what_it_was_written_as() {
    use game_shell::screen::Whose;

    let (_rig, mut player) = setup();
    player.client_command(".screen inspect");
    player.client_command(".screen menus:main");
    let shown = screen(&mut player);
    let laid = shown.layout((1280, 720), 2, None, &[]);
    let opened = shown
        .sources
        .iter()
        .position(|source| *source == Source::Opened)
        .unwrap();
    // the second button, "More": written at children[1]
    let more = laid.area_of(opened, &[1]).unwrap();
    let found = shown.inspected(&laid, more.x, more.y).unwrap();
    let Whose::File {
        screen: name,
        origin,
    } = &found.whose
    else {
        panic!("{:?}", found.whose);
    };
    assert_eq!(name.as_str(), "menus:main");
    assert_eq!(
        (origin.path.as_str(), origin.rows.is_empty()),
        ("children[1]", true)
    );
    assert_eq!(
        found.caption(),
        "menus:main children[1]",
        "what the pointer is over, as it is said at the bottom"
    );
    // the panel itself, by its border
    let whole = laid.area_of(opened, &[]).unwrap();
    let found = shown.inspected(&laid, whole.x, whole.y).unwrap();
    assert_eq!(found.caption(), "menus:main (the screen itself)");
    // and what is drawn over it: the outline is of the part, and the words are on the screen
    let draws = shown.inspector_draws(&laid, (more.x, more.y), (1280, 720), 2);
    assert!(
        draws.iter().any(|draw| matches!(draw, ui::Draw::Text { text, .. } if text.contains("menus:main children[1]"))),
        "{draws:?}"
    );
}
