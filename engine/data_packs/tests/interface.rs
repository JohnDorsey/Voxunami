//! Screen and look files in packs (`docs/specs/pack-screens-spec.md`, section 2): what a pack adds and replaces, and
//! every problem told with its file and the place in it.

use block_models::{BlockDefinition, PropertySchema};
use data_packs::{
    BodyContext, GameInterface, InterfaceFiles, Loaded, RawFile, RawPack, load_packs,
    read_interface,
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
        screen_additions: Vec::new(),
        languages: Vec::new(),
    }
}

/// A game of the namespace `game` with one screen and one file of looks.
fn game() -> InterfaceFiles {
    InterfaceFiles {
        screens: [(id("game:hud"), HELLO.to_owned())].into(),
        styles: vec![r#"{"game:panel": {"panel": [1, 2, 3]}}"#.to_owned()],
        languages: Default::default(),
    }
}

fn load(packs: &[RawPack]) -> Result<Loaded, Vec<String>> {
    load_packs(
        packs,
        &[(id("game:stone"), BlockDefinition::cube([0.5; 3]))],
        &[],
        &GameInterface {
            files: game(),
            live_values: Vec::new(),
        },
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
        "my_pack/screens/given.json: a screen that a player's window shows must use only live values, whose names have a namespace, not \"coins\"",
        "my_pack/screens/pressed.json: a screen that is always shown takes no input, so it must have no button, no key and no takes_input",
        "my_pack/screens/sometimes.json: shown: must say \"always\"",
        "my_pack/screens/typo.json: children[0]: a label must have only these keys: type, name, text, style, if, unless (not \"txt\")",
        "my_pack/styles/colours.json: my_pack:slot.panel: a colour must be three whole numbers",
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

/// A pack with more than screens and looks.
fn with_additions_and_languages(
    folder: &str,
    depends_on: &[&str],
    additions: &[(&str, &str)],
    languages: &[(&str, &str)],
) -> RawPack {
    RawPack {
        screen_additions: files(additions),
        languages: files(languages),
        ..pack(folder, depends_on, &[], &[])
    }
}

const WITH_A_PANEL: &str = r#"{"type": "screen", "children": [{"type": "panel", "name": "rows", "children": [{"type": "label", "text": "first"}]}]}"#;

#[test]
fn additions_put_parts_at_the_end_of_a_screen_or_of_a_panel_it_names_after_every_replacement() {
    let replacing = pack("a_pack", &["game"], &[("game/hud", WITH_A_PANEL)], &[]);
    let adding = with_additions_and_languages(
        "b_pack",
        &["game"],
        &[
            (
                "end",
                r#"{"to": "game:hud", "children": [{"type": "label", "text": "last"}]}"#,
            ),
            (
                "row",
                r#"{"to": "game:hud", "into": "rows", "children": [{"type": "label", "text": "second"}]}"#,
            ),
        ],
        &[],
    );
    // (the order the packs are listed in does not matter: the one adding does not depend on the one replacing)
    for packs in [
        [replacing.clone(), adding.clone()],
        [adding.clone(), replacing.clone()],
    ] {
        let loaded = load(&packs).unwrap();
        let read = read_interface(&loaded.interface).unwrap();
        let filled = read.screens[&id("game:hud")]
            .screen
            .filled(&Default::default())
            .unwrap();
        let drawn = filled.drawn(&read.styles, &|_| ui::Color::BLACK, &mut |_| 0);
        let shown = format!("{:?}", drawn.root);
        let place = |word: &str| {
            shown
                .find(word)
                .unwrap_or_else(|| panic!("{word}: {shown}"))
        };
        assert!(place("first") < place("second"), "{shown}");
        assert!(place("second") < place("last"), "{shown}");
    }
}

#[test]
fn an_addition_to_what_is_not_there_is_an_error_unless_it_says_it_is_optional() {
    let adding =
        |text: &str| with_additions_and_languages("my_pack", &["game"], &[("a", text)], &[]);
    let said = |text: &str| load(&[adding(text)]).unwrap_err();
    assert_eq!(
        said(r#"{"to": "game:gone", "children": []}"#),
        ["my_pack/screen_additions/a.json: to: there is no screen game:gone"]
    );
    assert_eq!(
        said(r#"{"to": "game:hud", "into": "rows", "children": []}"#),
        ["my_pack/screen_additions/a.json: into: the screen game:hud has no panel named \"rows\""]
    );
    let loaded = load(&[adding(
        r#"{"to": "game:gone", "children": [], "optional": true}"#,
    )])
    .unwrap();
    assert_eq!(
        loaded.warnings,
        ["my_pack/screen_additions/a.json: skipped: there is no screen game:gone"]
    );
    assert_eq!(loaded.interface.screens, game().screens);
    assert_eq!(
        said(r#"{"to": "game:hud", "childs": []}"#),
        [
            "my_pack/screen_additions/a.json: an addition must have only these keys: to, into, children, optional (not \"childs\")"
        ]
    );
    // what is added is checked as part of the screen it goes into
    let problems = said(r#"{"to": "game:hud", "children": [{"type": "lable"}]}"#);
    assert!(
        problems[0]
            .starts_with("my_pack/screen_additions/a.json: children[1]: a part must be one of panel, label, button, bar, swatch, space, each, not \"lable\""),
        "{problems:?}"
    );
}

#[test]
fn languages_hold_translations_by_key_and_a_later_pack_wins() {
    let first = with_additions_and_languages(
        "a_pack",
        &["game"],
        &[],
        &[("de", r#"{"game:stone": "Stein", "a_pack:hello": "Hallo"}"#)],
    );
    let second = with_additions_and_languages(
        "b_pack",
        &["game"],
        &[],
        &[
            ("de", r#"{"game:stone": "Fels"}"#),
            ("fr", r#"{"game:stone": "pierre"}"#),
        ],
    );
    let loaded = load(&[second, first]).unwrap();
    let read = read_interface(&loaded.interface).unwrap();
    assert_eq!(read.languages["de"][&id("game:stone")], "Fels");
    assert_eq!(read.languages["de"][&id("a_pack:hello")], "Hallo");
    assert_eq!(read.languages["fr"][&id("game:stone")], "pierre");

    let said = |name: &str, text: &str| {
        load(&[with_additions_and_languages(
            "my_pack",
            &[],
            &[],
            &[(name, text)],
        )])
        .unwrap_err()
    };
    assert_eq!(
        said("de", r#"{"game:stone": "Stein"}"#),
        [
            "my_pack/languages/de.json: game:stone: \"game\" is a namespace this pack does not depend on (add it to \"depends_on\" in pack.json)"
        ]
    );
    assert_eq!(
        said("de", r#"{"hello": "Hallo"}"#),
        ["my_pack/languages/de.json: hello: a key must be an identifier like pack:name"]
    );
    assert_eq!(
        said("de", r#"{"my_pack:a": 3}"#),
        [
            "my_pack/languages/de.json: my_pack:a: a translation must be a text of at most 80 letters"
        ]
    );
}

/// The game with one live value of its own: a list of things with names.
fn load_with_values(screen: &str) -> Result<Loaded, Vec<String>> {
    let things = ui::Data::List(vec![ui::Data::Map(vec![(
        "name".to_owned(),
        ui::Data::Text("a".to_owned()),
    )])]);
    load_packs(
        &[pack("my_pack", &[], &[("a", screen)], &[])],
        &[],
        &[],
        &GameInterface {
            files: InterfaceFiles::default(),
            live_values: vec![data_packs::LiveValue {
                name: "game:things",
                summary: "things",
                sample: things,
            }],
        },
        &PropertySchema::new(),
        &BodyContext::NONE,
    )
    .map_err(|errors| errors.0.iter().map(ToString::to_string).collect())
}

#[test]
fn the_values_a_screen_asks_for_are_checked_as_it_loads() {
    let of_things = |field: &str, more: &str| {
        format!(
            r#"{{"type": "screen", "children": [{{"type": "each", "list": {{"value": "game:things"}}, "as": "thing", "children": [{{"type": "label", "text": {{"value": "thing.{field}"}}}}], "empty": [{more}]}}]}}"#
        )
    };
    load_with_values(&of_things("name", "")).unwrap();
    load_with_values(r#"{"type": "screen", "title": {"value": "engine:position"}}"#).unwrap();
    assert_eq!(
        load_with_values(&of_things("nmae", "")).unwrap_err(),
        [
            "my_pack/screens/a.json: children[0].children[0].text: the value \"thing.nmae\" has no such field"
        ]
    );
    // what shows only when the list is empty is checked too
    let misspelt_in_empty = of_things(
        "name",
        r#"{"type": "label", "text": {"value": "engine:positon"}}"#,
    );
    assert_eq!(
        load_with_values(&misspelt_in_empty).unwrap_err(),
        [
            "my_pack/screens/a.json: there is no live value engine:positon (did you mean \"engine:position\"?)"
        ]
    );
    assert_eq!(
        load_with_values(
            r#"{"type": "screen", "title": {"value": "engine:position"}, "children": [{"type": "label", "text": {"value": "coins"}}]}"#
        )
        .unwrap_err(),
        ["my_pack/screens/a.json: a file must use live values or given ones, not both: this one has engine:position and coins"]
    );
    // given values are the script's to get right, when it shows the screen
    load_with_values(r#"{"type": "screen", "title": {"value": "coins"}}"#).unwrap();
}
