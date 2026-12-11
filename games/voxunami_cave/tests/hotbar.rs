//! Cave's hotbar and inventory panel: panels of the screen that its client plugin builds from what the server has said.

mod common;

use common::{Player, PlayerExt, Rig, above_ground, ground_height};
use game_shell::client_plugin::MouseButton;
use game_shell::screen::{ScreenText, Source};
use game_shell::{GameContent, KeyCode};
use ui::{Anchor, Color, Direction, Node, Panel, Ui};
use voxel_space::VoxelCoordinate;

fn tick(rig: &mut Rig, player: &mut Player, count: usize) {
    for _ in 0..count {
        rig.step();
        player.advance().unwrap();
        let _ = player.update_view();
    }
}

fn hovering(rig: &mut Rig) -> (Player, VoxelCoordinate) {
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.camera = above_ground(&player, 16, 16, 2.0);
    player.teleport_to_camera();
    rig.settle(&mut [&mut player]);
    let ground = ground_height(&player, 16, 16);
    (player, VoxelCoordinate::new(16, ground, 16))
}

/// The panels of the client plugins now on the screen, with where each came from.
fn overlays(player: &mut Player) -> Vec<(usize, Ui)> {
    let screen = player.screen(&ScreenText::default());
    screen
        .sources
        .iter()
        .zip(screen.uis)
        .filter_map(|(source, ui)| match source {
            Source::Overlay(index) => Some((*index, ui)),
            _ => None,
        })
        .collect()
}

/// The swatches of a row panel: colour, count and whether chosen.
fn swatches(panel: &Panel) -> Vec<(Color, Option<u32>, bool)> {
    panel
        .children
        .iter()
        .filter_map(|node| match node {
            Node::Swatch {
                color,
                count,
                selected,
            } => Some((*color, *count, *selected)),
            _ => None,
        })
        .collect()
}

/// The colour a block of the base blocks is drawn in on the screen.
fn byte_color(color: [f32; 3]) -> Color {
    Color(color.map(|component| (component * 255.0).round() as u8))
}

#[test]
fn the_hotbar_is_a_swatch_for_each_block_that_can_be_placed_in_its_colour_with_the_chosen_one_marked()
 {
    let mut rig = Rig::new();
    let (mut player, _) = hovering(&mut rig);
    tick(&mut rig, &mut player, 2);
    let panels = overlays(&mut player);
    let [(0, hotbar)] = &panels[..] else {
        panic!("only the hotbar is up: {panels:?}");
    };
    assert_eq!(hotbar.anchor, Anchor::Bottom);
    assert!(!hotbar.modal);
    assert_eq!(hotbar.root.direction, Direction::Row);
    let shown = swatches(&hotbar.root);
    // Stone, dirt, grass, lamp, wood, fire, leaves, glass, and the dev docking port, command seat, rocket engine, ball joint, hinge joint, axle joint, sponge, rubber and waterbed: in the colours the blocks are drawn in (the table of the game says
    // which: for a block with pictures it is their average), the first chosen, no counts in creative.
    let content = voxunami_cave::content::CaveContent::new();
    let table = content.block_table();
    let ids = content.blocks;
    let package = content.package_data();
    let position_of = |wanted: namespaced_id::NamespacedId| {
        package
            .blocks
            .iter()
            .position(|(identifier, _)| *identifier == wanted)
            .expect("the package has the dev block") as u32
    };
    let port = position_of(voxunami_cave::content::dev_docking_port_id());
    let seat = position_of(voxunami_cave::content::dev_command_seat_id());
    let engine = position_of(voxunami_cave::content::dev_rocket_engine_id());
    let joint = position_of(voxunami_cave::content::dev_ball_joint_id());
    let hinge = position_of(voxunami_cave::content::dev_hinge_joint_id());
    let axle = position_of(voxunami_cave::content::dev_axle_joint_id());
    let [sponge, rubber, waterbed] =
        voxunami_cave::content::squishy_dev_block_ids().map(position_of);
    let expected_colors = [
        table.color(ids.stone),
        table.color(ids.dirt),
        table.color(ids.grass),
        table.color(ids.lamp),
        table.color(ids.wood),
        table.color(ids.fire),
        table.color(ids.leaves),
        table.color(ids.glass),
        table.color(port),
        table.color(seat),
        table.color(engine),
        table.color(joint),
        table.color(hinge),
        table.color(axle),
        table.color(sponge),
        table.color(rubber),
        table.color(waterbed),
    ];
    // (The two that have no pictures are what their files say.)
    assert_eq!(expected_colors[3], [1.0, 0.92, 0.65]);
    assert_eq!(expected_colors[5], [0.95, 0.5, 0.1]);
    // (The seat, the engine and the joint are gunmetal gray, and their brown, red and blue faces are not their colour.)
    assert_eq!(expected_colors[9], [0.17, 0.21, 0.22]);
    assert_eq!(expected_colors[10], [0.17, 0.21, 0.22]);
    assert_eq!(expected_colors[11], [0.17, 0.21, 0.22]);
    // (The hinge is a bronze gray of its own, and the axle a blue gray.)
    assert_eq!(expected_colors[12], [0.21, 0.19, 0.15]);
    assert_eq!(expected_colors[13], [0.15, 0.18, 0.24]);
    // (The sponge is yellow, the rubber red and the waterbed blue.)
    assert_eq!(expected_colors[14], [0.83, 0.7, 0.22]);
    assert_eq!(expected_colors[15], [0.55, 0.12, 0.1]);
    assert_eq!(expected_colors[16], [0.1, 0.35, 0.75]);
    assert_eq!(shown.len(), 17);
    for (index, ((color, count, selected), expected)) in
        shown.iter().zip(expected_colors).enumerate()
    {
        assert_eq!(*color, byte_color(expected), "swatch {index}");
        assert_eq!(*count, None, "creative has no counts");
        assert_eq!(*selected, index == 0);
    }

    // A number key chooses another.
    player.key_pressed(KeyCode::Digit4);
    let panels = overlays(&mut player);
    let chosen: Vec<bool> = swatches(&panels[0].1.root)
        .iter()
        .map(|(_, _, selected)| *selected)
        .collect();
    let only_the_fourth: Vec<bool> = (0..17).map(|index| index == 3).collect();
    assert_eq!(chosen, only_the_fourth);
    // The ninth key chooses the ninth block, the dev docking port; the right square bracket goes on through the dev blocks after it and then round to the first,
    // and the left one back to the last.
    let chosen_index = |player: &mut Player| -> usize {
        let panels = overlays(player);
        let chosen: Vec<bool> = swatches(&panels[0].1.root)
            .iter()
            .map(|(_, _, selected)| *selected)
            .collect();
        assert_eq!(
            chosen.iter().filter(|selected| **selected).count(),
            1,
            "one is always chosen"
        );
        chosen.iter().position(|selected| *selected).unwrap()
    };
    player.key_pressed(KeyCode::Digit9);
    assert_eq!(chosen_index(&mut player), 8);
    for expected in 9..17 {
        player.key_pressed(KeyCode::BracketRight);
        assert_eq!(chosen_index(&mut player), expected);
    }
    player.key_pressed(KeyCode::BracketRight);
    assert_eq!(chosen_index(&mut player), 0);
    player.key_pressed(KeyCode::BracketLeft);
    assert_eq!(chosen_index(&mut player), 16);
    player.key_pressed(KeyCode::BracketLeft);
    assert_eq!(chosen_index(&mut player), 15);
}

/// Which swatch of the hotbar is chosen (one always is).
fn chosen_swatch(player: &mut Player) -> usize {
    let panels = overlays(player);
    let chosen: Vec<bool> = swatches(&panels[0].1.root)
        .iter()
        .map(|(_, _, selected)| *selected)
        .collect();
    assert_eq!(
        chosen.iter().filter(|selected| **selected).count(),
        1,
        "one is always chosen"
    );
    chosen.iter().position(|selected| *selected).unwrap()
}

#[test]
fn the_wheel_chooses_the_next_block_turned_down_and_the_one_before_turned_up_round_the_whole_hotbar()
 {
    let mut rig = Rig::new();
    let (mut player, _) = hovering(&mut rig);
    tick(&mut rig, &mut player, 2);
    assert_eq!(chosen_swatch(&mut player), 0);

    // Down is on to the next, a notch at a time, past the ninth (where the number keys stop) to the last of the seventeen and round to the first.
    for expected in 1..17 {
        player.mouse_pressed(MouseButton::WheelDown);
        assert_eq!(chosen_swatch(&mut player), expected);
    }
    player.mouse_pressed(MouseButton::WheelDown);
    assert_eq!(chosen_swatch(&mut player), 0, "round to the first");

    // Up is back: from the first round to the last, and on to the one before.
    player.mouse_pressed(MouseButton::WheelUp);
    assert_eq!(chosen_swatch(&mut player), 16, "round to the last");
    player.mouse_pressed(MouseButton::WheelUp);
    assert_eq!(chosen_swatch(&mut player), 15);

    // It goes on from where a number key left it, and the block the HUD says is placed is the chosen one.
    player.key_pressed(KeyCode::Digit4);
    player.mouse_pressed(MouseButton::WheelDown);
    assert_eq!(chosen_swatch(&mut player), 4);
    assert!(
        player.hud_text().contains("placing wood"),
        "{}",
        player.hud_text()
    );
}

#[test]
fn in_survival_the_hotbar_counts_what_the_player_has_and_the_inventory_panel_lists_it_on_e() {
    let mut rig = Rig::new();
    let (mut player, _) = hovering(&mut rig);
    player.send_command("/gamemode survival");
    tick(&mut rig, &mut player, 2);
    // Nothing held: every swatch says 0.
    let panels = overlays(&mut player);
    assert!(
        swatches(&panels[0].1.root)
            .iter()
            .all(|(_, count, _)| *count == Some(0))
    );
    assert_eq!(panels.len(), 1, "the inventory is not open");

    // Open it: nothing in it yet.
    player.key_pressed(KeyCode::KeyE);
    let panels = overlays(&mut player);
    assert_eq!(panels.len(), 2);
    let (1, inventory) = &panels[1] else {
        panic!("the inventory comes after the hotbar");
    };
    assert_eq!(inventory.anchor, Anchor::Right);
    assert_eq!(inventory.root.title.as_deref(), Some("Inventory"));
    assert!(
        matches!(&inventory.root.children[..], [Node::Label { text, .. }] if text == "nothing")
    );

    // Break the ground: its item comes into the inventory, and shows in both places.
    player.mouse_pressed(MouseButton::Primary);
    tick(&mut rig, &mut player, 20);
    let panels = overlays(&mut player);
    let held_in_hotbar: Vec<Option<u32>> = swatches(&panels[0].1.root)
        .iter()
        .map(|(_, count, _)| *count)
        .collect();
    assert_eq!(
        held_in_hotbar.iter().flatten().sum::<u32>(),
        1,
        "one block was picked up: {held_in_hotbar:?}"
    );
    let rows: Vec<&Node> = panels[1].1.root.children.iter().collect();
    assert_eq!(rows.len(), 1, "one kind of item is held");
    let Node::Panel(row) = rows[0] else {
        panic!("a row for the item");
    };
    assert_eq!(swatches(row)[0].1, Some(1));
    assert!(
        matches!(&row.children[1], Node::Label { text, .. } if !text.is_empty() && !text.contains('_'))
    );

    // E again puts it away.
    player.key_pressed(KeyCode::KeyE);
    assert_eq!(overlays(&mut player).len(), 1);
}

/// A panel as Cave's screens draw one: the border and the title colour are those of every panel.
fn cave_panel(
    title: Option<&str>,
    color: [u8; 3],
    direction: Direction,
    children: Vec<Node>,
) -> Panel {
    Panel {
        title: title.map(str::to_owned),
        color: Color(color),
        title_color: Color::WHITE,
        border: Color::BORDER,
        direction,
        children,
    }
}

/// Everything of both screens, to the colour: what the files that describe them must come to.
#[test]
fn the_hotbar_and_the_inventory_are_drawn_exactly_so() {
    let mut rig = Rig::new();
    let (mut player, _) = hovering(&mut rig);
    tick(&mut rig, &mut player, 2);
    let package = voxunami_cave::content::CaveContent::new().package_data();
    let color_of = |block: &str| {
        let wanted: namespaced_id::NamespacedId = block.parse().unwrap();
        let definition = package
            .blocks
            .iter()
            .find(|(identifier, _)| *identifier == wanted)
            .and_then(|(_, definition)| definition.as_ref())
            .expect("the package has the block");
        byte_color(definition.color)
    };
    let placeable = package.blocks_with(&voxunami_cave::items::PLACEABLE);
    let hotbar = |count: &dyn Fn(usize) -> Option<u32>| Ui {
        modal: false,
        anchor: Anchor::Bottom,
        root: cave_panel(
            None,
            [15, 15, 20],
            Direction::Row,
            placeable
                .iter()
                .enumerate()
                .map(|(index, block)| Node::Swatch {
                    color: color_of(block.as_str()),
                    count: count(index),
                    selected: index == 0,
                })
                .collect(),
        ),
    };
    let inventory = |rows: Vec<Node>| Ui {
        modal: false,
        anchor: Anchor::Right,
        root: cave_panel(Some("Inventory"), [15, 15, 20], Direction::Column, rows),
    };
    let on_screen = |player: &mut Player| -> Vec<Ui> {
        overlays(player).into_iter().map(|(_, ui)| ui).collect()
    };
    assert_eq!(on_screen(&mut player), [hotbar(&|_| None)]);

    player.send_command("/gamemode survival");
    tick(&mut rig, &mut player, 2);
    player.key_pressed(KeyCode::KeyE);
    let nothing = Node::Label {
        text: "nothing".to_owned(),
        color: Color([180, 180, 180]),
    };
    assert_eq!(
        on_screen(&mut player),
        [hotbar(&|_| Some(0)), inventory(vec![nothing])]
    );

    // The ground under the player is grass: breaking it puts one in the inventory.
    player.mouse_pressed(MouseButton::Primary);
    tick(&mut rig, &mut player, 20);
    let grass = placeable
        .iter()
        .position(|block| block.as_str() == "base_blocks:grass")
        .unwrap();
    let row = Node::Panel(cave_panel(
        None,
        [25, 25, 35],
        Direction::Row,
        vec![
            Node::Swatch {
                color: color_of("base_blocks:grass"),
                count: Some(1),
                selected: false,
            },
            Node::Label {
                text: "grass".to_owned(),
                color: Color::WHITE,
            },
        ],
    ));
    assert_eq!(
        on_screen(&mut player),
        [
            hotbar(&|index| Some(u32::from(index == grass))),
            inventory(vec![row])
        ]
    );
}

/// The names of the fields of a value, and of the first item of a list.
fn shape(data: &ui::Data) -> String {
    match data {
        ui::Data::Map(entries) => {
            let fields: std::collections::BTreeMap<&str, String> = entries
                .iter()
                .map(|(name, value)| (name.as_str(), shape(value)))
                .collect();
            format!("{fields:?}")
        }
        ui::Data::List(items) => format!("[{}]", items.first().map_or(String::new(), shape)),
        // (whether a count is there depends on the world's mode, and a text may be of another length)
        _ => "a value".to_owned(),
    }
}

/// The samples are what packs are checked against, so they must be what the window really gives.
#[test]
fn the_live_values_cave_declares_are_the_ones_its_window_offers_with_the_same_fields() {
    let mut rig = Rig::new();
    let (mut player, _) = hovering(&mut rig);
    player.send_command("/gamemode survival");
    tick(&mut rig, &mut player, 2);
    player.mouse_pressed(MouseButton::Primary);
    tick(&mut rig, &mut player, 20);

    let declared = data_packs::samples(&voxunami_cave::content::live_values());
    assert_eq!(
        player.live_value_names(),
        declared.keys().cloned().collect::<Vec<_>>()
    );
    for (name, sample) in declared {
        let real = player.live_value(&name).expect("it was just listed");
        // a pilot who is not seated has no lines to show the shape of
        if name == "voxunami_cave:flight" {
            let fields = |data: &ui::Data| match data {
                ui::Data::Map(entries) => entries
                    .iter()
                    .map(|(name, _)| name.clone())
                    .collect::<Vec<_>>(),
                other => panic!("{other:?}"),
            };
            assert_eq!(fields(&real), fields(&sample), "{name}");
        } else {
            assert_eq!(shape(&real), shape(&sample), "{name}");
        }
    }
}

/// A pack that adds a line to the inventory and says it all in German.
fn german() -> game_shell::RawPack {
    let file = |name: &str, text: &str| game_shell::RawFile {
        name: name.to_owned(),
        text: text.to_owned(),
    };
    game_shell::RawPack {
        folder: "german".to_owned(),
        manifest: r#"{"id": "german", "depends_on": ["voxunami_cave", "base_blocks"]}"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: Vec::new(),
        textures: Vec::new(),
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: vec![file(
            "players",
            r#"{"to": "voxunami_cave:inventory", "children": [{"type": "label", "text": {"value": "engine:players"}}]}"#,
        )],
        languages: vec![file(
            "de",
            r#"{"voxunami_cave:inventory": "Inventar", "voxunami_cave:nothing": "nichts", "base_blocks:grass": "Gras"}"#,
        )],
    }
}

#[test]
fn a_pack_adds_to_cave_s_inventory_and_the_player_reads_it_in_their_language() {
    let mut content = voxunami_cave::content::CaveContent::new();
    content.apply_packs(&[german()]).unwrap();
    let world = content.new_overworld_world(common::SEED);
    let plugins = voxunami_cave::plugins::cave_plugins(&content);
    let mut rig = Rig::with_plugins(content, world, plugins);
    let (mut player, _) = hovering(&mut rig);
    player.send_command("/gamemode survival");
    tick(&mut rig, &mut player, 2);
    player.key_pressed(KeyCode::KeyE);

    let inventory = |player: &mut Player| {
        let panels = overlays(player);
        let root = panels[1].1.root.clone();
        let words: Vec<String> = root
            .children
            .iter()
            .flat_map(|node| match node {
                Node::Label { text, .. } => vec![text.clone()],
                Node::Panel(row) => row
                    .children
                    .iter()
                    .filter_map(|node| match node {
                        Node::Label { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        (root.title.unwrap_or_default(), words)
    };
    assert_eq!(
        inventory(&mut player),
        (
            "Inventory".to_owned(),
            vec!["nothing".to_owned(), "1".to_owned()]
        )
    );

    assert_eq!(
        player.client_command(".language de").as_deref(),
        Some("screens are in de")
    );
    assert_eq!(
        inventory(&mut player),
        (
            "Inventar".to_owned(),
            vec!["nichts".to_owned(), "1".to_owned()]
        )
    );
    player.mouse_pressed(MouseButton::Primary);
    tick(&mut rig, &mut player, 20);
    assert_eq!(
        inventory(&mut player),
        (
            "Inventar".to_owned(),
            vec!["Gras".to_owned(), "1".to_owned()]
        )
    );

    assert_eq!(
        player.client_command(".language").as_deref(),
        Some("screens are in de; this world has de")
    );
    player.client_command(".language off");
    assert_eq!(inventory(&mut player).1[0], "grass");
}
