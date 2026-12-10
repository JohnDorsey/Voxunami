//! The generated schemas of interface files against the loader: they must agree about every file that is only a matter
//! of shape. What is beyond what a schema can say is listed with the reason, and the schema must accept those files
//! while the loader refuses them.

use block_models::{BlockDefinition, PropertySchema};
use data_packs::{
    BodyContext, GameInterface, InterfaceFiles, InterfaceSchemas, LiveValue, RawFile, RawPack,
    interface_schemas, load_packs,
};
use jsonschema::Validator;
use namespaced_id::NamespacedId;
use serde_json::{Value, json};

fn id(text: &str) -> NamespacedId {
    text.parse().unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Screen,
    Addition,
    Style,
    Language,
}
use Kind::{Addition, Language, Screen, Style};

fn values() -> Vec<LiveValue> {
    let one = |name: &'static str, summary: &'static str, sample: ui::Data| LiveValue {
        name,
        summary,
        sample,
    };
    vec![
        one(
            "test:things",
            "some things",
            ui::Data::List(vec![ui::Data::Map(vec![(
                "name".to_owned(),
                ui::Data::Text("a".to_owned()),
            )])]),
        ),
        one("test:ready", "whether it is", ui::Data::Truth(true)),
        one("test:amount", "how many", ui::Data::Integer(3)),
        one(
            "test:block",
            "which block",
            ui::Data::Text("game:stone".to_owned()),
        ),
        one("test:level", "how full", ui::Data::Float(0.5)),
        one("test:words", "some words", ui::Data::Text("hi".to_owned())),
    ]
}

fn validators() -> &'static [Validator; 4] {
    static VALIDATORS: std::sync::OnceLock<[Validator; 4]> = std::sync::OnceLock::new();
    VALIDATORS.get_or_init(|| {
        let InterfaceSchemas {
            screen,
            addition,
            style,
            language,
        } = interface_schemas(&values());
        [screen, addition, style, language]
            .map(|schema| jsonschema::validator_for(&schema).expect("a schema that compiles"))
    })
}

fn schema_accepts(kind: Kind, instance: &Value) -> bool {
    validators()[kind as usize].is_valid(instance)
}

const HELLO: &str = r#"{"type": "screen", "children": [{"type": "label", "text": "hello"}]}"#;

fn raw(list: &[(&str, &str)]) -> Vec<RawFile> {
    list.iter()
        .map(|(name, text)| RawFile {
            name: (*name).to_owned(),
            text: (*text).to_owned(),
        })
        .collect()
}

/// What the loader says of a file placed where its kind goes, in a pack that depends on the game.
fn loader_says(kind: Kind, text: &str) -> Result<(), String> {
    let mut pack = RawPack {
        folder: "my_pack".to_owned(),
        manifest: r#"{ "id": "my_pack", "depends_on": ["game"] }"#.to_owned(),
        blocks: Vec::new(),
        patches: Vec::new(),
        bodies: Vec::new(),
        textures: Vec::new(),
        screens: Vec::new(),
        styles: Vec::new(),
        screen_additions: Vec::new(),
        languages: Vec::new(),
    };
    match kind {
        Screen => pack.screens = raw(&[("x", text)]),
        Addition => pack.screen_additions = raw(&[("x", text)]),
        Style => pack.styles = raw(&[("x", text)]),
        Language => pack.languages = raw(&[("de", text)]),
    }
    load_packs(
        &[pack],
        &[(id("game:stone"), BlockDefinition::cube([0.5; 3]))],
        &[],
        &GameInterface {
            files: InterfaceFiles {
                screens: [(id("game:hud"), HELLO.to_owned())].into(),
                styles: Vec::new(),
                languages: Default::default(),
            },
            live_values: values(),
        },
        &PropertySchema::new(),
        &BodyContext::NONE,
    )
    .map(|_| ())
    .map_err(|errors| {
        errors
            .0
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })
}

fn loader_accepts(kind: Kind, text: &str) -> bool {
    loader_says(kind, text).is_ok()
}

struct Case {
    kind: Kind,
    why: &'static str,
    text: &'static str,
    /// `None`: the schema and the loader agree and `accepted` says which.
    beyond_the_schema: Option<&'static str>,
    accepted: bool,
}

const fn ok(kind: Kind, why: &'static str, text: &'static str) -> Case {
    Case {
        kind,
        why,
        text,
        beyond_the_schema: None,
        accepted: true,
    }
}

const fn bad(kind: Kind, why: &'static str, text: &'static str) -> Case {
    Case {
        kind,
        why,
        text,
        beyond_the_schema: None,
        accepted: false,
    }
}

const fn beyond(kind: Kind, why: &'static str, text: &'static str, reason: &'static str) -> Case {
    Case {
        kind,
        why,
        text,
        beyond_the_schema: Some(reason),
        accepted: false,
    }
}

/// A screen with one part in it.
macro_rules! part {
    ($part:literal) => {
        concat!(r#"{"type": "screen", "children": ["#, $part, "]}")
    };
}

fn corpus() -> Vec<Case> {
    vec![
        // ---- screens ----
        ok(Screen, "the smallest", r#"{"type": "screen"}"#),
        ok(
            Screen,
            "naming its schema",
            r#"{"$schema": "x.json", "type": "screen"}"#,
        ),
        ok(Screen, "a label", HELLO),
        bad(Screen, "no type", r#"{"children": []}"#),
        bad(Screen, "the wrong type", r#"{"type": "panel"}"#),
        bad(
            Screen,
            "an unknown key",
            r#"{"type": "screen", "titel": "x"}"#,
        ),
        bad(Screen, "not a dictionary", "[]"),
        ok(
            Screen,
            "every key of a screen",
            r#"{"type": "screen", "name": "a", "title": "T", "place": "top_end", "direction": "row", "style": "good", "takes_input": false, "if": {"value": "test:ready"}, "unless": {"value": "test:ready"}, "children": []}"#,
        ),
        bad(
            Screen,
            "a place that is not one",
            r#"{"type": "screen", "place": "left"}"#,
        ),
        bad(
            Screen,
            "a direction that is not one",
            r#"{"type": "screen", "direction": "diagonal"}"#,
        ),
        bad(
            Screen,
            "a style that is not a name",
            r#"{"type": "screen", "style": "red"}"#,
        ),
        ok(
            Screen,
            "a style of a pack's",
            r#"{"type": "screen", "style": "my_pack:red"}"#,
        ),
        bad(
            Screen,
            "takes_input as a text",
            r#"{"type": "screen", "takes_input": "yes"}"#,
        ),
        bad(
            Screen,
            "an if that is not a value",
            r#"{"type": "screen", "if": true}"#,
        ),
        bad(
            Screen,
            "a title of a number",
            r#"{"type": "screen", "title": 3}"#,
        ),
        ok(
            Screen,
            "a title that a language may translate",
            r#"{"type": "screen", "title": {"key": "my_pack:title", "fallback": "Menu", "with": {"n": {"value": "test:words"}, "m": "x"}}}"#,
        ),
        bad(
            Screen,
            "a keyed text without a fallback",
            r#"{"type": "screen", "title": {"key": "my_pack:title"}}"#,
        ),
        bad(
            Screen,
            "a keyed text whose key is no identifier",
            r#"{"type": "screen", "title": {"key": "title", "fallback": "x"}}"#,
        ),
        bad(
            Screen,
            "a keyed text with something else in it",
            r#"{"type": "screen", "title": {"key": "my_pack:t", "fallback": "x", "more": 1}}"#,
        ),
        bad(
            Screen,
            "a title of a text that is too long",
            concat!(
                r#"{"type": "screen", "title": ""#,
                "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
                r#""}"#
            ),
        ),
        bad(
            Screen,
            "a keyed text put into a keyed text",
            r#"{"type": "screen", "title": {"key": "my_pack:t", "fallback": "x", "with": {"a": {"key": "my_pack:u", "fallback": "y"}}}}"#,
        ),
        // parts
        bad(Screen, "a part with no type", part!(r#"{"text": "x"}"#)),
        bad(
            Screen,
            "a part of a type there is not",
            part!(r#"{"type": "lable", "text": "x"}"#),
        ),
        bad(
            Screen,
            "a part that is a screen",
            part!(r#"{"type": "screen"}"#),
        ),
        bad(Screen, "a part that is a text", part!(r#""x""#)),
        ok(
            Screen,
            "a panel",
            part!(
                r#"{"type": "panel", "name": "rows", "title": "T", "direction": "row", "style": "muted", "children": [{"type": "space", "size": 4}]}"#
            ),
        ),
        bad(
            Screen,
            "a panel with a text key",
            part!(r#"{"type": "panel", "text": "x"}"#),
        ),
        bad(
            Screen,
            "a label without text",
            part!(r#"{"type": "label"}"#),
        ),
        bad(
            Screen,
            "a label with an action",
            part!(r#"{"type": "label", "text": "x", "action": "a"}"#),
        ),
        ok(
            Screen,
            "a label of a value",
            part!(r#"{"type": "label", "text": {"value": "test:words"}}"#),
        ),
        bad(
            Screen,
            "a value with a field too many",
            part!(r#"{"type": "label", "text": {"value": "a.b.c.d.e"}}"#),
        ),
        bad(
            Screen,
            "a value of a bad name",
            part!(r#"{"type": "label", "text": {"value": "a b"}}"#),
        ),
        bad(
            Screen,
            "a value with another key",
            part!(r#"{"type": "label", "text": {"value": "a", "or": "b"}}"#),
        ),
        ok(
            Screen,
            "a button with an action",
            part!(r#"{"type": "button", "text": "Go", "action": "go"}"#),
        ),
        ok(
            Screen,
            "a button that runs a command",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "command": "/fly"}]}"#,
        ),
        ok(
            Screen,
            "a button that opens a screen",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "open": "game:hud"}]}"#,
        ),
        ok(
            Screen,
            "a button that closes",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "close": true}]}"#,
        ),
        bad(
            Screen,
            "a button that does nothing",
            part!(r#"{"type": "button", "text": "Go"}"#),
        ),
        bad(
            Screen,
            "a button that does two things",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "command": "/fly", "close": true}]}"#,
        ),
        bad(
            Screen,
            "a button with an action and a command",
            r#"{"type": "screen", "children": [{"type": "button", "text": "Go", "action": "a", "command": "/fly"}]}"#,
        ),
        bad(
            Screen,
            "a command that does not start with a slash",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "command": "fly"}]}"#,
        ),
        bad(
            Screen,
            "a command with a hole",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "command": "/say {>x}"}]}"#,
        ),
        bad(
            Screen,
            "a command that is not ASCII",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "command": "/say é"}]}"#,
        ),
        bad(
            Screen,
            "a command that closes with false",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "close": false}]}"#,
        ),
        bad(
            Screen,
            "an open that is no identifier",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "Go", "open": "other"}]}"#,
        ),
        ok(
            Screen,
            "a bar",
            part!(r#"{"type": "bar", "fraction": 0.5, "width": 20, "style": "good"}"#),
        ),
        ok(
            Screen,
            "a bar of a value",
            part!(r#"{"type": "bar", "fraction": {"value": "test:level"}}"#),
        ),
        bad(
            Screen,
            "a bar without a fraction",
            part!(r#"{"type": "bar"}"#),
        ),
        bad(
            Screen,
            "a bar more than full",
            part!(r#"{"type": "bar", "fraction": 1.5}"#),
        ),
        bad(
            Screen,
            "a bar too wide",
            part!(r#"{"type": "bar", "fraction": 0.5, "width": 41}"#),
        ),
        bad(
            Screen,
            "a bar with a negative width",
            part!(r#"{"type": "bar", "fraction": 0.5, "width": -1}"#),
        ),
        ok(
            Screen,
            "a swatch",
            part!(r#"{"type": "swatch", "block": "game:stone", "count": 3, "selected": true}"#),
        ),
        ok(
            Screen,
            "a swatch of values",
            part!(
                r#"{"type": "swatch", "block": {"value": "test:block"}, "count": {"value": "test:amount"}, "selected": {"value": "test:ready"}}"#
            ),
        ),
        bad(
            Screen,
            "a swatch without a block",
            part!(r#"{"type": "swatch"}"#),
        ),
        bad(
            Screen,
            "a swatch of a block that is no identifier",
            part!(r#"{"type": "swatch", "block": "stone"}"#),
        ),
        bad(
            Screen,
            "a swatch with a count that is a text",
            part!(r#"{"type": "swatch", "block": "game:stone", "count": "3"}"#),
        ),
        ok(Screen, "a space", part!(r#"{"type": "space", "size": 64}"#)),
        bad(
            Screen,
            "a space too big",
            part!(r#"{"type": "space", "size": 65}"#),
        ),
        bad(
            Screen,
            "a space without a size",
            part!(r#"{"type": "space"}"#),
        ),
        ok(
            Screen,
            "a repeat",
            part!(
                r#"{"type": "each", "list": {"value": "test:things"}, "as": "thing", "children": [{"type": "label", "text": {"value": "thing.name"}}], "empty": [{"type": "label", "text": "none"}]}"#
            ),
        ),
        bad(
            Screen,
            "a repeat without a list",
            part!(r#"{"type": "each", "as": "thing"}"#),
        ),
        bad(
            Screen,
            "a repeat without a name for its item",
            part!(r#"{"type": "each", "list": {"value": "test:things"}}"#),
        ),
        bad(
            Screen,
            "a repeat whose item is named with a colon",
            part!(r#"{"type": "each", "list": {"value": "test:things"}, "as": "a:b"}"#),
        ),
        bad(
            Screen,
            "a repeat over a text",
            part!(r#"{"type": "each", "list": "things", "as": "a"}"#),
        ),
        ok(
            Screen,
            "a part that is shown if",
            part!(r#"{"type": "label", "text": "x", "if": {"value": "test:ready"}}"#),
        ),
        bad(
            Screen,
            "a part whose name has a space",
            part!(r#"{"type": "label", "text": "x", "name": "a b"}"#),
        ),
        // the window's own keys
        ok(
            Screen,
            "shown always",
            r#"{"type": "screen", "shown": "always"}"#,
        ),
        bad(
            Screen,
            "shown sometimes",
            r#"{"type": "screen", "shown": "sometimes"}"#,
        ),
        bad(
            Screen,
            "a key that is no key",
            r#"{"type": "screen", "key": "J"}"#,
        ),
        bad(
            Screen,
            "a key the engine uses",
            r#"{"type": "screen", "key": "KeyW"}"#,
        ),
        ok(
            Screen,
            "a function key",
            r#"{"type": "screen", "key": "F12"}"#,
        ),
        bad(
            Screen,
            "a function key that there is not",
            r#"{"type": "screen", "key": "F13"}"#,
        ),
        ok(
            Screen,
            "a digit key",
            r#"{"type": "screen", "key": "Digit5"}"#,
        ),
        bad(
            Screen,
            "a lower case key",
            r#"{"type": "screen", "key": "Keyj"}"#,
        ),
        // beyond a schema
        beyond(
            Screen,
            "a screen for a script and for a window at once",
            r#"{"type": "screen", "key": "KeyJ", "children": [{"type": "button", "text": "x", "action": "a"}]}"#,
            "a schema cannot tell what kind of screen a file is from its keys, as the loader does",
        ),
        beyond(
            Screen,
            "a window's screen that asks for a value no window offers",
            r#"{"type": "screen", "key": "KeyJ", "title": {"value": "coins"}}"#,
            "which values there are is the game's, and the schema only describes them",
        ),
        beyond(
            Screen,
            "a value that is not one the game offers",
            r#"{"type": "screen", "shown": "always", "title": {"value": "test:thingz"}}"#,
            "a misspelt value is for the loader, which says what it was close to",
        ),
        beyond(
            Screen,
            "two parts of one name",
            r#"{"type": "screen", "children": [{"type": "space", "size": 1, "name": "a"}, {"type": "space", "size": 2, "name": "a"}]}"#,
            "names being free is for the loader",
        ),
        beyond(
            Screen,
            "panels nested too deeply",
            r#"{"type": "screen", "children": [{"type": "panel", "children": [{"type": "panel", "children": [{"type": "panel", "children": [{"type": "panel", "children": [{"type": "panel", "children": [{"type": "panel", "children": [{"type": "panel"}]}]}]}]}]}]}]}"#,
            "how deep a screen nests is a count over the whole tree",
        ),
        beyond(
            Screen,
            "two buttons that ask for one action",
            r#"{"type": "screen", "children": [{"type": "button", "text": "a", "action": "go"}, {"type": "button", "text": "b", "action": "go"}]}"#,
            "an action being unique in a screen is for the loader",
        ),
        // ---- additions ----
        ok(
            Addition,
            "the smallest",
            r#"{"to": "game:hud", "children": []}"#,
        ),
        ok(
            Addition,
            "with a panel to go into",
            r#"{"to": "game:hud", "into": "rows", "optional": true, "children": [{"type": "label", "text": "x"}]}"#,
        ),
        bad(Addition, "no target", r#"{"children": []}"#),
        bad(Addition, "no children", r#"{"to": "game:hud"}"#),
        bad(
            Addition,
            "an unknown key",
            r#"{"to": "game:hud", "childs": []}"#,
        ),
        bad(
            Addition,
            "a target that is no identifier",
            r#"{"to": "hud", "children": []}"#,
        ),
        bad(
            Addition,
            "a part that is wrong",
            r#"{"to": "game:hud", "children": [{"type": "lable"}]}"#,
        ),
        bad(
            Addition,
            "optional as a text",
            r#"{"to": "game:hud", "optional": "yes", "children": []}"#,
        ),
        beyond(
            Addition,
            "an addition to a screen there is not",
            r#"{"to": "game:gone", "children": []}"#,
            "which screens there are is known only when the packs are loaded",
        ),
        beyond(
            Addition,
            "an addition into a panel that is not there",
            r#"{"to": "game:hud", "into": "rows", "children": []}"#,
            "which panels a screen has is known only when the packs are loaded",
        ),
        // ---- looks ----
        ok(Style, "nothing", "{}"),
        ok(
            Style,
            "a look of a pack's",
            r#"{"my_pack:slot": {"panel": [1, 2, 3], "text": [255, 255, 255], "border": [0, 0, 0]}}"#,
        ),
        ok(
            Style,
            "an engine look",
            r#"{"good": {"text": [0, 255, 0]}}"#,
        ),
        ok(Style, "naming its schema", r#"{"$schema": "x.json"}"#),
        bad(
            Style,
            "a look that is not an engine's or a pack's",
            r#"{"shiny": {}}"#,
        ),
        bad(Style, "a look that is a list", r#"{"my_pack:slot": []}"#),
        bad(
            Style,
            "a key that a look does not have",
            r#"{"my_pack:slot": {"pannel": [1, 2, 3]}}"#,
        ),
        bad(
            Style,
            "a colour of two numbers",
            r#"{"my_pack:slot": {"panel": [1, 2]}}"#,
        ),
        bad(
            Style,
            "a colour above 255",
            r#"{"my_pack:slot": {"panel": [1, 2, 256]}}"#,
        ),
        bad(
            Style,
            "a colour of fractions",
            r#"{"my_pack:slot": {"panel": [0.1, 0.2, 0.3]}}"#,
        ),
        bad(
            Style,
            "a colour of a name",
            r#"{"my_pack:slot": {"panel": "red"}}"#,
        ),
        bad(Style, "not a dictionary", "[]"),
        // ---- languages ----
        ok(Language, "nothing", "{}"),
        ok(Language, "a translation", r#"{"my_pack:hello": "Hallo"}"#),
        ok(Language, "naming its schema", r#"{"$schema": "x.json"}"#),
        bad(
            Language,
            "a key that is no identifier",
            r#"{"hello": "Hallo"}"#,
        ),
        bad(
            Language,
            "a translation that is a number",
            r#"{"my_pack:hello": 3}"#,
        ),
        bad(Language, "not a dictionary", "[]"),
        beyond(
            Language,
            "a key of a namespace the pack does not depend on",
            r#"{"other:hello": "Hallo"}"#,
            "what a pack depends on is in its manifest",
        ),
    ]
}

#[test]
fn the_schema_and_the_loader_agree_about_every_file_that_is_only_a_matter_of_shape() {
    for case in corpus() {
        let instance: Value = serde_json::from_str(case.text).expect("a case is JSON");
        let (schema_says, loader_says) = (
            schema_accepts(case.kind, &instance),
            loader_accepts(case.kind, case.text),
        );
        match case.beyond_the_schema {
            None => {
                assert_eq!(
                    loader_says, case.accepted,
                    "the loader on {} ({:?}): {}",
                    case.why, case.kind, case.text
                );
                assert_eq!(
                    schema_says, case.accepted,
                    "the schema on {} ({:?}): {}",
                    case.why, case.kind, case.text
                );
            }
            Some(reason) => {
                assert!(
                    schema_says,
                    "the schema must accept {} ({reason}): {}",
                    case.why, case.text
                );
                assert!(
                    !loader_says,
                    "the loader must refuse {} ({reason}): {}",
                    case.why, case.text
                );
            }
        }
    }
}

#[test]
fn the_schema_of_a_screen_describes_the_values_the_game_offers() {
    let InterfaceSchemas { screen, .. } = interface_schemas(&values());
    let described = screen["$defs"]["value"]["properties"]["value"]["description"]
        .as_str()
        .unwrap();
    assert!(
        described.contains("test:things: some things"),
        "{described}"
    );
    // and the engine's own, which every game offers
    assert!(described.contains("engine:position"), "{described}");
}

#[test]
fn a_schema_has_every_key_the_reader_takes_for_each_part() {
    let InterfaceSchemas { screen, .. } = interface_schemas(&[]);
    for (kind, _, keys) in ui::PART_KINDS {
        let properties = screen["$defs"][kind]["properties"].as_object().unwrap();
        let mut in_schema: Vec<&str> = properties.keys().map(String::as_str).collect();
        in_schema.sort_unstable();
        // (a button also has what only a window's file may say)
        in_schema.retain(|key| !["command", "open", "close"].contains(key) || kind != "button");
        let mut from_reader = keys.to_vec();
        from_reader.sort_unstable();
        assert_eq!(in_schema, from_reader, "{kind}");
    }
}

const GOOD_SCRIPT_SCREEN: &str = r#"{"$schema": "x.json", "type": "screen", "name": "shop", "title": {"key": "my_pack:shop", "fallback": "Shop", "with": {"n": {"value": "coins"}}}, "place": "top", "direction": "column", "style": "good", "takes_input": true, "if": {"value": "ready"}, "children": [
    {"type": "panel", "name": "rows", "title": "T", "direction": "row", "style": "muted", "children": [{"type": "space", "size": 4}]},
    {"type": "label", "text": {"value": "coins"}, "style": "warning", "name": "one"},
    {"type": "button", "text": "Go", "action": "go", "name": "two"},
    {"type": "bar", "fraction": 0.5, "width": 20, "style": "bad", "name": "three"},
    {"type": "swatch", "block": "game:stone", "count": 3, "selected": true},
    {"type": "each", "list": {"value": "items"}, "as": "thing", "children": [{"type": "label", "text": {"value": "thing.name"}}], "empty": [{"type": "label", "text": "none"}]}
]}"#;

const GOOD_WINDOW_SCREEN: &str = r#"{"type": "screen", "key": "KeyJ", "title": "Menu", "children": [
    {"type": "button", "text": "Fly", "command": "/fly"},
    {"type": "button", "text": "Other", "open": "game:hud"},
    {"type": "button", "text": "Done", "close": true},
    {"type": "label", "text": {"value": "engine:position"}}
]}"#;

const GOOD_ADDITION: &str = r#"{"$schema": "x.json", "to": "game:hud", "optional": true, "children": [{"type": "label", "text": "x"}]}"#;

const GOOD_STYLE: &str = r#"{"my_pack:slot": {"panel": [1, 2, 3], "text": [4, 5, 6], "border": [7, 8, 9]}, "good": {"text": [0, 255, 0]}}"#;

const GOOD_LANGUAGE: &str = r#"{"my_pack:hello": "Hallo", "my_pack:bye": "Tschüss"}"#;

/// Every place in a value that can be replaced, as a JSON pointer.
fn places(value: &Value, here: String, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let path = format!("{here}/{}", key.replace('~', "~0").replace('/', "~1"));
                found.push(path.clone());
                places(inner, path, found);
            }
        }
        Value::Array(list) => {
            for (index, inner) in list.iter().enumerate() {
                let path = format!("{here}/{index}");
                found.push(path.clone());
                places(inner, path, found);
            }
        }
        _ => {}
    }
}

fn replacements() -> Vec<Value> {
    // (not null: the loader takes a key that holds null as left out, and the schema asks that it be)
    vec![
        json!(true),
        json!(false),
        json!("x"),
        json!("always"),
        json!("engine:position"),
        json!("my_pack:x"),
        json!("/fly"),
        json!(0),
        json!(1),
        json!(-1),
        json!(300),
        json!(2.5),
        json!([]),
        json!({}),
        json!([0, 0, 0]),
        json!({"value": "test:things"}),
        json!({"type": "label", "text": "x"}),
    ]
}

/// A good file damaged in every place that can be, by every replacement there is: each is judged by both.
fn every_damage(text: &str) -> Vec<Value> {
    let good: Value = serde_json::from_str(text).unwrap();
    let mut found = Vec::new();
    places(&good, String::new(), &mut found);
    let mut every = Vec::new();
    for path in &found {
        for replacement in replacements() {
            let mut damaged = good.clone();
            *damaged.pointer_mut(path).expect("the place exists") = replacement;
            every.push(damaged);
        }
    }
    every
}

/// Why a loader may refuse what a schema accepts: the value, the screen or the namespace named is not there, a value is
/// of the wrong kind for where it is put, or the file is for a window and a script at once. Each is something known only
/// to the game and the packs it loads with.
const BEYOND_A_SCHEMA: [&str; 17] = [
    "there is no live value",
    "there is no value",
    "must use live values or given ones",
    "must use only live values",
    "for a script to wire up",
    "there is no screen",
    "has no panel named",
    "does not depend on",
    "is not a screen a player opens",
    "must be True or False",
    "must be a list",
    "must be a block like",
    "must be a count",
    "must be a number from 0 to 1",
    "has no such field",
    "must be something that can be shown as a text",
    "is not allowed",
];

/// What the schema says of a damaged file is what the loader says, except where the loader's reason is one of those
/// above, which only the game and its packs can know.
fn agree(kind: Kind, damaged: &Value) -> Result<(), String> {
    let text = damaged.to_string();
    let schema_says = schema_accepts(kind, damaged);
    match loader_says(kind, &text) {
        Ok(()) if !schema_says => Err(format!(
            "the schema refuses what the loader takes: {text} ({kind:?})"
        )),
        Err(reason)
            if schema_says && !BEYOND_A_SCHEMA.iter().any(|beyond| reason.contains(beyond)) =>
        {
            Err(format!(
                "the schema accepts what the loader refuses for a reason a schema could say: {reason}: {text} ({kind:?})"
            ))
        }
        _ => Ok(()),
    }
}

/// Every damage of a good file is judged alike. Returns how many there were.
fn sweep(kind: Kind, good: &str) -> usize {
    let every = every_damage(good);
    for damaged in &every {
        if let Err(problem) = agree(kind, damaged) {
            panic!("{problem}");
        }
    }
    every.len()
}

#[test]
fn a_screen_for_a_script_damaged_in_every_place_is_judged_alike() {
    assert!(sweep(Screen, GOOD_SCRIPT_SCREEN) > 1_000);
}

#[test]
fn a_screen_for_a_window_damaged_in_every_place_is_judged_alike() {
    assert!(sweep(Screen, GOOD_WINDOW_SCREEN) > 300);
}

#[test]
fn an_addition_damaged_in_every_place_is_judged_alike() {
    assert!(sweep(Addition, GOOD_ADDITION) > 100);
}

#[test]
fn a_file_of_looks_damaged_in_every_place_is_judged_alike() {
    assert!(sweep(Style, GOOD_STYLE) > 300);
}

#[test]
fn a_language_damaged_in_every_place_is_judged_alike() {
    assert!(sweep(Language, GOOD_LANGUAGE) > 30);
}

#[test]
fn the_good_files_the_damage_starts_from_are_good() {
    for (kind, text) in [
        (Screen, GOOD_SCRIPT_SCREEN),
        (Screen, GOOD_WINDOW_SCREEN),
        (Addition, GOOD_ADDITION),
        (Style, GOOD_STYLE),
        (Language, GOOD_LANGUAGE),
    ] {
        let instance: Value = serde_json::from_str(text).unwrap();
        assert!(schema_accepts(kind, &instance), "{kind:?}: {text}");
        assert!(loader_accepts(kind, text), "{kind:?}: {text}");
    }
}

#[test]
fn a_key_that_holds_null_is_left_out_by_the_loader_and_refused_by_the_schema() {
    // The reader is the scripts' too, where None is how a value is left out, so it takes null as absent. A file of JSON
    // that says null is much more likely a slip than a wish, and the schema says so while an editor is open.
    let text = r#"{"type": "screen", "children": null}"#;
    assert!(loader_accepts(Screen, text));
    assert!(!schema_accepts(
        Screen,
        &serde_json::from_str(text).unwrap()
    ));
}

#[test]
fn the_limits_of_a_file_are_the_schemas_to_the_letter() {
    let letters = |count: usize| "a".repeat(count);
    let with = |count: usize| {
        let given: Vec<String> = (0..count)
            .map(|index| format!("\"p{index}\": \"x\""))
            .collect();
        format!(
            r#"{{"type": "screen", "title": {{"key": "my_pack:t", "fallback": "x", "with": {{{}}}}}}}"#,
            given.join(", ")
        )
    };
    let command = |count: usize| {
        format!(
            r#"{{"type": "screen", "key": "KeyJ", "children": [{{"type": "button", "text": "x", "command": "/{}"}}]}}"#,
            letters(count - 1)
        )
    };
    let cases = [
        (
            format!(r#"{{"type": "screen", "title": "{}"}}"#, letters(80)),
            true,
        ),
        (
            format!(r#"{{"type": "screen", "title": "{}"}}"#, letters(81)),
            false,
        ),
        (with(8), true),
        (with(9), false),
        (command(200), true),
        (command(201), false),
    ];
    for (text, accepted) in cases {
        let instance: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            loader_accepts(Screen, &text),
            accepted,
            "the loader: {text}"
        );
        assert_eq!(
            schema_accepts(Screen, &instance),
            accepted,
            "the schema: {text}"
        );
    }
}
