//! The JSON Schemas of the files that make an interface: screens, additions to them, looks and languages. As the
//! schemas of blocks are, they are made from what the code declares and never written out by hand: the keys of every
//! part come from the table the reader goes by (`ui::PART_KINDS`), the limits from the same constants the reader
//! checks, and the live values from what the game offers. A schema cannot drift from the reader without a test saying so.
//!
//! A schema can say what shape a file has, not everything the loader checks: that a screen is not nested too deeply or
//! has too many parts, that names are free, that a value is one the game offers or that a repeat has made, that a
//! window's screen and a script's are not mixed, that an addition's target is a screen there is, that a translation's
//! namespace is one the pack depends on. `check-pack` says all of those.

use serde_json::{Value, json};
use ui::{
    ENGINE_KEYS, MAXIMUM_BAR_CELLS, MAXIMUM_BUTTON_COMMAND, MAXIMUM_NAME, MAXIMUM_PARAMETERS,
    MAXIMUM_SPACE, MAXIMUM_TEXT_CHARACTERS, PART_KINDS, Place, SCREEN_KEYS, Style,
};

use crate::live_values::{LiveValue, engine_live_values};

/// The schemas of the four kinds of file that make an interface.
#[derive(Clone, Debug, PartialEq)]
pub struct InterfaceSchemas {
    /// For the files in `screens/`.
    pub screen: Value,
    /// For the files in `screen_additions/`.
    pub addition: Value,
    /// For the files in `styles/`.
    pub style: Value,
    /// For the files in `languages/`.
    pub language: Value,
}

impl InterfaceSchemas {
    /// Each schema as the text of a file, with its name.
    pub fn files(&self) -> [(&'static str, String); 4] {
        let text = |schema: &Value| {
            let mut text = serde_json::to_string_pretty(schema).expect("a schema is JSON");
            text.push('\n');
            text
        };
        [
            ("screen.schema.json", text(&self.screen)),
            ("screen_addition.schema.json", text(&self.addition)),
            ("style.schema.json", text(&self.style)),
            ("language.schema.json", text(&self.language)),
        ]
    }
}

const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";
/// A part of an identifier: see `namespaced_id`.
const PART: &str = "[a-z][a-z0-9_]{0,63}";

fn identifier() -> Value {
    json!({
        "type": "string",
        "pattern": format!("^{PART}:{PART}$"),
        "description": "an identifier like pack:name"
    })
}

/// A name of a part, an action, or a thing a repeat holds: letters, digits and `_`.
fn name() -> Value {
    json!({
        "type": "string",
        "pattern": format!("^[A-Za-z0-9_]{{1,{MAXIMUM_NAME}}}$"),
        "description": format!("1 to {MAXIMUM_NAME} letters, digits and _")
    })
}

fn text_limit() -> Value {
    json!({ "type": "string", "maxLength": MAXIMUM_TEXT_CHARACTERS })
}

/// What a game's window offers, as a sentence each, for the editor to show beside a `value`.
fn live_value_lines(game: &[LiveValue]) -> String {
    let mut lines: Vec<String> = engine_live_values()
        .iter()
        .chain(game)
        .map(|value| format!("{}: {}", value.name, value.summary))
        .collect();
    lines.sort();
    lines.join("\n")
}

fn definitions(game: &[LiveValue]) -> Value {
    let looks: Vec<String> = Style::ALL
        .iter()
        .map(|style| style.name().to_owned())
        .collect();
    let places: Vec<&str> = Place::ALL.iter().map(|place| place.name()).collect();
    let value_reference = json!({
        "type": "object",
        "required": ["value"],
        "additionalProperties": false,
        "properties": {
            "value": {
                "type": "string",
                "pattern": format!(
                    "^([A-Za-z0-9_]{{1,{MAXIMUM_NAME}}}|{PART}:{PART})(\\.[A-Za-z0-9_]{{1,{MAXIMUM_NAME}}}){{0,{}}}$",
                    ui::MAXIMUM_FIELDS - 1
                ),
                "description": format!(
                    "a value to put here: a name a script gives, or one a player's window offers, with any fields to reach into after dots (ship.name). The window offers:\n{}",
                    live_value_lines(game)
                )
            }
        },
        "description": "a value, filled in when the screen is drawn"
    });
    let keyed_text = json!({
        "type": "object",
        "required": ["key", "fallback"],
        "additionalProperties": false,
        "properties": {
            "key": identifier(),
            "fallback": text_limit(),
            "with": {
                "type": "object",
                "maxProperties": MAXIMUM_PARAMETERS,
                "additionalProperties": {
                    "oneOf": [text_limit(), { "$ref": "#/$defs/value" }]
                },
                "description": "what to put into each {hole} of the fallback"
            }
        },
        "description": "a text that a language may translate: the fallback is shown when it does not"
    });
    let style = json!({
        "type": "string",
        "anyOf": [
            { "enum": looks },
            { "pattern": format!("^{PART}:{PART}$") }
        ],
        "description": "a look: one of the engine's, or a name like pack:name that a file of looks gives"
    });
    let condition = json!({
        "$ref": "#/$defs/value",
        "description": "shown only if this value is true (if) or false (unless)"
    });
    let mut part_cases = Vec::new();
    for (kind, ..) in PART_KINDS {
        part_cases.push(json!({
            "if": { "required": ["type"], "properties": { "type": { "const": kind } } },
            "then": { "$ref": format!("#/$defs/{kind}") }
        }));
    }
    let kinds: Vec<&str> = PART_KINDS.iter().map(|(kind, ..)| *kind).collect();
    json!({
        "identifier": identifier(),
        "name": name(),
        "value": value_reference,
        "text": {
            "oneOf": [text_limit(), { "$ref": "#/$defs/value" }, keyed_text],
            "description": "letters, a value, or a keyed text"
        },
        "style": style,
        "condition": condition,
        "fraction": {
            "oneOf": [
                { "type": "number", "minimum": 0, "maximum": 1 },
                { "$ref": "#/$defs/value" }
            ],
            "description": "from 0 (empty) to 1 (full)"
        },
        "count": {
            "oneOf": [
                { "type": "integer", "minimum": 0, "maximum": u32::MAX },
                { "$ref": "#/$defs/value" }
            ]
        },
        "truth": { "oneOf": [{ "type": "boolean" }, { "$ref": "#/$defs/value" }] },
        "parts": {
            "type": "array",
            "items": { "$ref": "#/$defs/part" }
        },
        "part": {
            "type": "object",
            "required": ["type"],
            "properties": { "type": { "enum": kinds } },
            "allOf": part_cases,
            "description": "one part of a screen; what else it may have depends on its type"
        },
        "panel": part_object("panel", json!({
            "name": { "$ref": "#/$defs/name", "description": "what an addition may name to add into this panel" },
            "title": { "$ref": "#/$defs/text" },
            "children": { "$ref": "#/$defs/parts" },
            "direction": { "enum": ["column", "row"], "default": "column" },
            "style": { "$ref": "#/$defs/style" },
        }), &[]),
        "label": part_object("label", json!({
            "name": { "$ref": "#/$defs/name" },
            "text": { "$ref": "#/$defs/text" },
            "style": { "$ref": "#/$defs/style" },
        }), &["text"]),
        "button": button(),
        "bar": part_object("bar", json!({
            "name": { "$ref": "#/$defs/name" },
            "fraction": { "$ref": "#/$defs/fraction" },
            "width": { "type": "integer", "minimum": 0, "maximum": MAXIMUM_BAR_CELLS, "description": "how many letters wide" },
            "style": { "$ref": "#/$defs/style" },
        }), &["fraction"]),
        "swatch": part_object("swatch", json!({
            "name": { "$ref": "#/$defs/name" },
            "block": {
                "oneOf": [identifier(), { "$ref": "#/$defs/value" }],
                "description": "the block to show, as pack:name"
            },
            "count": { "$ref": "#/$defs/count" },
            "selected": { "$ref": "#/$defs/truth" },
        }), &["block"]),
        "space": part_object("space", json!({
            "name": { "$ref": "#/$defs/name" },
            "size": { "type": "integer", "minimum": 0, "maximum": MAXIMUM_SPACE, "description": "how much room, in pixels, along the way the panel flows" },
        }), &["size"]),
        "each": part_object("each", json!({
            "name": { "$ref": "#/$defs/name" },
            "list": { "$ref": "#/$defs/value", "description": "the value that holds the list to repeat over" },
            "as": { "$ref": "#/$defs/name", "description": "what each item is called inside the repeat" },
            "children": { "$ref": "#/$defs/parts", "description": "made once for every item" },
            "empty": { "$ref": "#/$defs/parts", "description": "shown if the list holds nothing" },
        }), &["list", "as"]),
        "place": { "enum": places },
    })
}

/// A part of one kind: its keys are those the reader accepts, and no others.
fn part_object(kind: &str, mut properties: Value, required: &[&str]) -> Value {
    let table = PART_KINDS
        .iter()
        .find(|(name, ..)| *name == kind)
        .expect("a kind in the table");
    let entries = properties.as_object_mut().expect("an object");
    entries.insert("type".to_owned(), json!({ "const": kind }));
    entries.insert("if".to_owned(), json!({ "$ref": "#/$defs/condition" }));
    entries.insert("unless".to_owned(), json!({ "$ref": "#/$defs/condition" }));
    // the schema says nothing about a key the reader does not take, and the reader takes nothing the schema leaves out
    for key in table.2 {
        assert!(
            entries.contains_key(*key),
            "the schema of {kind} lacks {key}, which the reader takes"
        );
    }
    entries.retain(|key, _| table.2.contains(&key.as_str()));
    let mut required = required.to_vec();
    required.push("type");
    json!({
        "type": "object",
        "required": required,
        "additionalProperties": false,
        "properties": properties,
    })
}

/// A button names what happens when it is pressed in exactly one way: an `action` a script wires up, or a thing the
/// player's window does by itself.
fn button() -> Value {
    let mut button = part_object(
        "button",
        json!({
            "name": { "$ref": "#/$defs/name" },
            "text": { "$ref": "#/$defs/text" },
            "action": {
                "$ref": "#/$defs/name",
                "description": "what the button asks of the script that shows this screen"
            },
        }),
        &["text"],
    );
    let properties = button["properties"].as_object_mut().expect("an object");
    properties.insert(
        "command".to_owned(),
        json!({
            "type": "string",
            "pattern": format!("^/[ -z|~]{{0,{}}}$", MAXIMUM_BUTTON_COMMAND - 1),
            "description": format!("a command to run: a line that starts with / and has no curly brackets and no line breaks, plain ASCII, at most {MAXIMUM_BUTTON_COMMAND} letters. The player is shown it and asked before it runs"),
        }),
    );
    properties.insert(
        "open".to_owned(),
        json!({ "$ref": "#/$defs/identifier", "description": "the screen to open instead, as pack:name" }),
    );
    properties.insert(
        "close".to_owned(),
        json!({ "const": true, "description": "put this screen away" }),
    );
    button["oneOf"] = json!([
        { "required": ["action"] },
        { "required": ["command"] },
        { "required": ["open"] },
        { "required": ["close"] },
    ]);
    button
}

fn screen(game: &[LiveValue]) -> Value {
    // a screen is a panel with a place, and what a file says beyond it
    let mut properties = serde_json::Map::new();
    let mut put = |key: &str, schema: Value| {
        properties.insert(key.to_owned(), schema);
    };
    put(
        "$schema",
        json!({ "description": "the schema an editor checks this file by" }),
    );
    put("type", json!({ "const": "screen" }));
    put(
        "name",
        json!({ "$ref": "#/$defs/name", "description": "what a script may call it" }),
    );
    put("title", json!({ "$ref": "#/$defs/text" }));
    put("children", json!({ "$ref": "#/$defs/parts" }));
    put(
        "place",
        json!({ "$ref": "#/$defs/place", "default": "center", "description": "where on the screen it sits" }),
    );
    put(
        "direction",
        json!({ "enum": ["column", "row"], "default": "column" }),
    );
    put("style", json!({ "$ref": "#/$defs/style" }));
    put(
        "takes_input",
        json!({ "type": "boolean", "description": "whether it asks for the player's mouse and keys though it has no button" }),
    );
    put("if", json!({ "$ref": "#/$defs/condition" }));
    put("unless", json!({ "$ref": "#/$defs/condition" }));
    put(
        "shown",
        json!({ "const": "always", "description": "part of the head-up display: drawn whenever there is something of it to show, never taking input" }),
    );
    put(
        "key",
        json!({
            "type": "string",
            "pattern": "^(Key[A-Z]|Digit[0-9]|F([1-9]|1[0-2]))$",
            "not": { "enum": ENGINE_KEYS },
            "description": format!("the key that opens and closes it, as KeyJ, Digit5 or F6; not {}, which the engine uses", ENGINE_KEYS.join(", "))
        }),
    );
    for key in SCREEN_KEYS {
        assert!(
            properties.contains_key(key),
            "the schema of a screen lacks {key}, which the reader takes"
        );
    }
    json!({
        "$schema": DIALECT,
        "$id": "screen.schema.json",
        "title": "A screen of an interface",
        "description": "a screen: a tree of parts that a game, a pack or a script describes. Anything unknown is an error.",
        "type": "object",
        "required": ["type"],
        "additionalProperties": false,
        "properties": properties,
        "$defs": definitions(game),
    })
}

fn addition(game: &[LiveValue]) -> Value {
    json!({
        "$schema": DIALECT,
        "$id": "screen_addition.schema.json",
        "title": "An addition to another pack's screen",
        "description": "parts added to a screen of the game or another pack, after every pack's own screens are in",
        "type": "object",
        "required": ["to", "children"],
        "additionalProperties": false,
        "properties": {
            "$schema": { "description": "the schema an editor checks this file by" },
            "to": { "$ref": "#/$defs/identifier", "description": "the screen to add to, as pack:name" },
            "into": { "$ref": "#/$defs/name", "description": "the name of a panel of that screen to add into; the screen itself if left out" },
            "children": { "$ref": "#/$defs/parts", "description": "the parts to add, at the end" },
            "optional": { "type": "boolean", "default": false, "description": "if true, an addition to what is not there is skipped with a warning and not an error" }
        },
        "$defs": definitions(game),
    })
}

fn color() -> Value {
    json!({
        "type": "array",
        "minItems": 3,
        "maxItems": 3,
        "items": { "type": "integer", "minimum": 0, "maximum": 255 },
        "description": "red, green, blue, each from 0 to 255"
    })
}

fn look() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "panel": { "$ref": "#/$defs/color", "description": "the colour of a panel with this look" },
            "text": { "$ref": "#/$defs/color", "description": "the colour of letters, and of a bar" },
            "border": { "$ref": "#/$defs/color", "description": "the colour of a panel's edge" },
        },
        "description": "what a look says; what it does not say it takes from the default look"
    })
}

fn style() -> Value {
    let engines: Vec<String> = Style::ALL
        .iter()
        .map(|style| style.name().to_owned())
        .collect();
    json!({
        "$schema": DIALECT,
        "$id": "style.schema.json",
        "title": "A file of looks",
        "description": "looks by name: the engine's own (default, muted, good, warning, bad) or a pack's, as pack:name",
        "type": "object",
        "properties": { "$schema": { "description": "the schema an editor checks this file by" } },
        "propertyNames": {
            "anyOf": [
                { "enum": engines },
                { "const": "$schema" },
                { "pattern": format!("^{PART}:{PART}$") }
            ]
        },
        "additionalProperties": { "$ref": "#/$defs/look" },
        "$defs": { "color": color(), "look": look() },
    })
}

fn language() -> Value {
    json!({
        "$schema": DIALECT,
        "$id": "language.schema.json",
        "title": "A language",
        "description": "the translation of each key a screen asks for. The file is named for the language, as de.json or pt_br.json.",
        "type": "object",
        "properties": { "$schema": { "description": "the schema an editor checks this file by" } },
        "propertyNames": {
            "anyOf": [
                { "const": "$schema" },
                { "pattern": format!("^{PART}:{PART}$") }
            ]
        },
        "additionalProperties": text_limit(),
    })
}

/// The schemas of the interface files for a game that offers these live values to them.
pub fn interface_schemas(game: &[LiveValue]) -> InterfaceSchemas {
    InterfaceSchemas {
        screen: screen(game),
        addition: addition(game),
        style: style(),
        language: language(),
    }
}
