//! Screen and look files in packs (`docs/specs/pack-screens-spec.md`, section 2): what a pack adds and replaces, and
//! every problem told with its file and the place in it.

use block_models::{BlockDefinition, PropertySchema};
use data_packs::{
    BodyContext, InterfaceFiles, Loaded, RawFile, RawPack, load_packs, read_interface,
};
use namespaced_id::NamespacedId;

fn id(text: &str) -> NamespacedId {
    text.parse().unwrap()
}

const HELLO: &str = r#"{"type": "screen", "children": [{"type": "label", "text": "hello"}]}"#;

fn files(list: &[(&str, &str)]) -> Vec<RawFile> {
    list.iter()
        .map(|(name, text)| RawFile {
            name: (*name).to_owned(),
            text: (*text).to_owned(),
        })
        .collect()
}

fn pack(
    folder: &str,
    depends_on: &[&str],
    screens: &[(&str, &str)],
    styles: &[(&str, &str)],
) -> RawPack {
    let dependencies = depends_on
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    RawPack {
        folder: folder.to_owned(),
        manifest: format!(r#"{{ "id": "{folder}", "depends_on": [{dependencies}] }}"#),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: Vec::new(),
        textures: Vec::new(),
        screens: files(screens),
        styles: files(styles),
    }
}

/// A game of the namespace `game` with one screen and one file of looks.
fn game() -> InterfaceFiles {
    InterfaceFiles {
        screens: [(id("game:hud"), HELLO.to_owned())].into(),
        styles: vec![r#"{"game:panel": {"panel": [1, 2, 3]}}"#.to_owned()],
    }
}

fn load(packs: &[RawPack]) -> Result<Loaded, Vec<String>> {
    load_packs(
        packs,
        &[(id("game:stone"), BlockDefinition::cube([0.5; 3]))],
        &[],
        &game(),
        &PropertySchema::new(),
        &BodyContext::NONE,
    )
    .map_err(|errors| errors.0.iter().map(ToString::to_string).collect())
}

fn names(loaded: &Loaded) -> Vec<&str> {
    loaded
        .interface
        .screens
        .keys()
        .map(NamespacedId::as_str)
        .collect()
}

#[test]
fn with_no_packs_the_games_own_screens_and_looks_are_what_there_is() {
    assert_eq!(load(&[]).unwrap().interface, game());
}

#[test]
fn a_pack_adds_screens_in_its_own_namespace_and_looks_after_the_games() {
    let loaded = load(&[pack(
        "my_pack",
        &[],
        &[("guide", HELLO)],
        &[("colours", r#"{"my_pack:slot": {"text": [9, 9, 9]}}"#)],
    )])
    .unwrap();
    assert_eq!(names(&loaded), ["game:hud", "my_pack:guide"]);
    assert_eq!(loaded.interface.styles.len(), 2);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let read = read_interface(&loaded.interface).unwrap();
    assert_eq!(
        read.styles.names().collect::<Vec<_>>(),
        ["game:panel", "my_pack:slot"]
    );
}

#[test]
fn a_pack_that_depends_on_the_game_replaces_its_screen_and_the_server_is_told() {
    let other = r#"{"type": "screen", "children": [{"type": "label", "text": "other"}]}"#;
    let loaded = load(&[pack("my_pack", &["game"], &[("game/hud", other)], &[])]).unwrap();
    assert_eq!(names(&loaded), ["game:hud"]);
    assert!(loaded.interface.screens[&id("game:hud")].contains("other"));
    assert_eq!(
        loaded.warnings,
        ["my_pack/screens/game/hud.json: replaces the screen game:hud"]
    );
}

#[test]
fn a_pack_may_not_speak_for_a_namespace_it_does_not_depend_on() {
    let problems = load(&[pack(
        "my_pack",
        &[],
        &[("game/hud", HELLO)],
        &[("colours", r#"{"game:panel": {"text": [9, 9, 9]}}"#)],
    )])
    .unwrap_err();
    let why = "\"game\" is a namespace this pack does not depend on (add it to \"depends_on\" in pack.json)";
    assert_eq!(
        problems,
        [
            format!("my_pack/screens/game/hud.json: {why}"),
            format!("my_pack/styles/colours.json: {why}"),
        ]
    );
}

#[test]
fn every_problem_is_told_with_its_file_and_where_in_it() {
    let problems = load(&[pack(
        "my_pack",
        &[],
        &[
            ("broken", "{"),
            (
                "typo",
                r#"{"type": "screen", "children": [{"type": "label", "txt": "x"}]}"#,
            ),
            (
                "pressed",
                r#"{"type": "screen", "shown": "always", "children": [{"type": "button", "text": "x", "action": "a"}]}"#,
            ),
            (
                "given",
                r#"{"type": "screen", "shown": "always", "title": {"value": "coins"}}"#,
            ),
            ("sometimes", r#"{"type": "screen", "shown": "sometimes"}"#),
        ],
        &[("colours", r#"{"my_pack:slot": {"panel": "red"}}"#)],
    )])
    .unwrap_err();
    let starts = [
        "my_pack/screens/broken.json: this is not JSON: ",
        "my_pack/screens/given.json: a screen that is always shown can only use live values, whose names have a namespace: not \"coins\"",
        "my_pack/screens/pressed.json: a screen that is always shown takes no input, so it has no button and no takes_input",
        "my_pack/screens/sometimes.json: shown: it can only say \"always\"",
        "my_pack/screens/typo.json: children[0]: a label has no \"txt\"",
        "my_pack/styles/colours.json: my_pack:slot.panel: a colour is three whole numbers",
    ];
    assert_eq!(problems.len(), starts.len(), "{problems:#?}");
    for (problem, start) in problems.iter().zip(starts) {
        assert!(
            problem.starts_with(start),
            "{problem}\nshould begin\n{start}"
        );
    }
}

#[test]
fn an_editors_schema_key_is_left_out_of_what_is_kept() {
    let with_schema = r#"{"$schema": "../screen.schema.json", "type": "screen"}"#;
    let loaded = load(&[pack("my_pack", &[], &[("a", with_schema)], &[])]).unwrap();
    assert_eq!(
        loaded.interface.screens[&id("my_pack:a")],
        r#"{"type":"screen"}"#
    );
}
