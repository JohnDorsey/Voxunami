//! The JSON Schemas of pack files, generated from what the game declares: the property keys and kinds, the shape
//! names and the sides. Nothing here is written out by hand for a particular game, so a schema cannot drift from
//! the properties a game has; editors that read a schema complete and check pack files as they are typed.
//!
//! A schema can say what shape a file has, not everything the loader checks: that a box is not empty, that a state
//! number is one the block has, that a block's name is free, that a dependency exists and is not a cycle, and that a
//! `test` holds are for the loader (`check-pack` says them all).

use block_models::{PropertyKind, PropertySchema, engine};
use serde_json::{Value, json};

use crate::block::transparency_words;
use crate::body::{
    BodyContext, GREATEST_EXTENT_BRICKS, GREATEST_MASS, POSITION_LIMIT, SMALLEST_ORBIT_RATIO,
};
use crate::face_colors::{FACE_GROUPS, face_color_keys};
use crate::shape::{FACE_NAMES, SHAPE_NAMES};

/// The schemas of the four kinds of file a pack has.
#[derive(Clone, Debug, PartialEq)]
pub struct PackSchemas {
    /// For `pack.json`.
    pub manifest: Value,
    /// For the files in `blocks/`.
    pub block: Value,
    /// For the files in `patches/`.
    pub patch: Value,
    /// For the files in `bodies/`.
    pub body: Value,
}

const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";
/// A part of an identifier: see `namespaced_id`.
const PART: &str = "[a-z][a-z0-9_]{0,63}";

fn part_pattern() -> String {
    format!("^{PART}$")
}

fn identifier_pattern() -> String {
    format!("^{PART}:{PART}$")
}

fn color() -> Value {
    json!({
        "type": "array",
        "minItems": 3,
        "maxItems": 3,
        "items": { "type": "number", "minimum": 0, "maximum": 1 },
        "description": "red, green, blue, each from 0 to 1"
    })
}

fn face_colors() -> Value {
    let mut properties = serde_json::Map::new();
    for key in face_color_keys() {
        let description = if FACE_GROUPS.contains(&key) {
            format!(
                "the colour of {}, as the block is made",
                match key {
                    "top" => "the top (+y)",
                    "bottom" => "the bottom (-y)",
                    _ => "the four sides",
                }
            )
        } else {
            format!("the colour of the {key} face, as the block is made; beats its group")
        };
        properties.insert(
            key.to_owned(),
            json!({ "$ref": "#/$defs/color", "description": description }),
        );
    }
    json!({
        "type": "object",
        "minProperties": 1,
        "additionalProperties": false,
        "properties": properties,
        "description": "faces that are drawn in a colour of their own, by group (top, side, bottom) or by one face; an exact face beats its group"
    })
}

fn shape() -> Value {
    let sides: Vec<&str> = FACE_NAMES.iter().map(|(name, _)| *name).collect();
    json!({
        "description": "a named shape, or boxes in eighths of a voxel",
        "oneOf": [
            { "enum": ["full", "empty"] },
            {
                "type": "string",
                "pattern": format!("^(half|stair):({})$", sides.join("|")),
                "description": format!("{} take a side", &SHAPE_NAMES[2..].join(" and "))
            },
            {
                "type": "object",
                "required": ["boxes"],
                "additionalProperties": false,
                "properties": {
                    "boxes": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "array",
                            "minItems": 6,
                            "maxItems": 6,
                            "items": { "type": "integer", "minimum": 0, "maximum": 8 },
                            "description": "min x, min y, min z, max x, max y, max z"
                        }
                    }
                }
            }
        ]
    })
}

/// The schema of one property's value in a block file.
fn property_value(declaration: &block_models::PropertyDeclaration) -> Value {
    let mut value = match declaration.kind {
        PropertyKind::Bool => json!({ "type": "boolean" }),
        PropertyKind::Integer { minimum, maximum } => {
            json!({ "type": "integer", "minimum": minimum, "maximum": maximum })
        }
        PropertyKind::Face => json!({
            "oneOf": [
                { "type": "integer", "minimum": 0, "maximum": 6 },
                { "enum": engine::FACE_WORDS }
            ]
        }),
    };
    let default = match declaration.kind {
        PropertyKind::Bool => (declaration.default != 0).to_string(),
        PropertyKind::Integer { .. } => declaration.default.to_string(),
        PropertyKind::Face => usize::try_from(declaration.default)
            .ok()
            .and_then(|code| engine::FACE_WORDS.get(code))
            .map_or_else(
                || declaration.default.to_string(),
                |word| (*word).to_owned(),
            ),
    };
    value["description"] = json!(format!("{} (default {default})", declaration.doc));
    value
}

fn properties_object(schema: &PropertySchema) -> Value {
    let mut properties = serde_json::Map::new();
    for declaration in schema.iter() {
        properties.insert(declaration.id.to_string(), property_value(declaration));
    }
    json!({ "type": "object", "properties": properties, "additionalProperties": false })
}

fn manifest() -> Value {
    json!({
        "$schema": DIALECT,
        "title": "A Voxunami pack",
        "type": "object",
        "required": ["id"],
        "additionalProperties": false,
        "properties": {
            "$schema": { "type": "string" },
            "id": {
                "type": "string",
                "pattern": part_pattern(),
                "not": { "const": "engine" },
                "description": "the pack's name, also the namespace of the blocks it adds; the folder has the same name"
            },
            "depends_on": {
                "type": "array",
                "uniqueItems": true,
                "items": { "type": "string", "pattern": part_pattern(), "not": { "const": "engine" } },
                "description": "packs, or plugins that have blocks, that load before this one"
            },
            "format": {
                "const": 1,
                "description": "the pack format this pack is written for; 1 is the only one so far"
            },
            "version": {
                "type": "string",
                "minLength": 1,
                "description": "the author's own version of the pack, as they write it"
            },
            "replicate": {
                "type": "boolean",
                "description": "whether a client is sent this pack as a file and keeps it (the default), or only what the pack made of the game's package; not a way to keep anything secret"
            }
        }
    })
}

fn block(schema: &PropertySchema) -> Value {
    json!({
        "$schema": DIALECT,
        "title": "A Voxunami block",
        "description": "one block of a pack; its name is the file's name",
        "type": "object",
        "anyOf": [{ "required": ["color"] }, { "required": ["texture"] }],
        "if": {
            "required": ["transparency"],
            "properties": { "transparency": { "enum": ["leaves", "glass"] } }
        },
        "then": {
            "required": ["sight_through"],
            "properties": { "sight_through": { "const": true } }
        },
        "additionalProperties": false,
        "$defs": { "color": color(), "shape": shape(), "face_colors": face_colors() },
        "properties": {
            "$schema": { "type": "string" },
            "color": { "$ref": "#/$defs/color" },
            "texture": {
                "type": "string",
                "pattern": format!("^({PART}:)?{PART}$"),
                "description": "the base name of the block's pictures: `oak` is a picture of this pack, `other_pack:stone` of another; `oak_top`, `oak_side`, `oak_bottom` or `oak` in the `textures` folder say what each face looks like. `color` may be left out: it is then the average of the pictures"
            },
            "sight_through": {
                "type": "boolean",
                "default": false,
                "description": "whether the block hides nothing behind it (glass, leaves, air)"
            },
            "light_through": {
                "type": "boolean",
                "default": false,
                "description": "whether light passes through the block and the voxel holds light itself (glass, leaves, air)"
            },
            "transparency": {
                "enum": transparency_words(),
                "default": "opaque",
                "description": "how a block that is `sight_through` draws its pictures and faces: `opaque` draws a picture whole and no faces but the outside of a body of the block; `leaves` cuts holes where the picture is clear and draws the faces between its voxels and from behind; `glass` cuts holes and draws faces from behind but not between its voxels. A mode other than `opaque` needs `sight_through`"
            },
            "states": {
                "type": "array",
                "minItems": 1,
                "items": { "$ref": "#/$defs/shape" },
                "description": "the shape of each state, state 0 first; one whole state if left out"
            },
            "state_colors": {
                "type": "array",
                "minItems": 1,
                "items": { "$ref": "#/$defs/color" },
                "description": "the colour each state is drawn in, repeating; every state has `color` if left out"
            },
            "face_colors": { "$ref": "#/$defs/face_colors" },
            "properties": properties_object(schema),
            "state_properties": {
                "type": "object",
                "patternProperties": { "^[0-9]+$": properties_object(schema) },
                "additionalProperties": false,
                "description": "properties that differ in one state, by the state's number"
            }
        }
    })
}

fn body(context: &BodyContext<'_>) -> Value {
    let level = if context.levels.is_empty() {
        json!({ "type": "string", "pattern": identifier_pattern() })
    } else {
        let names: Vec<&str> = context.levels.iter().map(|level| level.as_str()).collect();
        json!({ "enum": names })
    };
    let family = if context.families.is_empty() {
        json!({ "type": "string", "pattern": identifier_pattern() })
    } else {
        let names: Vec<&str> = context
            .families
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        json!({ "enum": names })
    };
    // Each family says how its own parameters are written.
    let parameters: Vec<Value> = context
        .families
        .iter()
        .map(|(name, data)| {
            json!({
                "if": { "properties": { "family": { "const": name.as_str() } }, "required": ["family"] },
                "then": { "properties": { "parameters": data.schema() } }
            })
        })
        .collect();
    // (The orbit's schema is a value of its own: the macro that writes the whole of this would pass its limit of recursion.)
    let spin = json!({
        "type": "object",
        "required": ["axis", "period"],
        "additionalProperties": false,
        "properties": {
            "axis": { "$ref": "#/$defs/direction", "description": "the pole: where the body's own up goes" },
            "period": { "$ref": "#/$defs/period", "description": "seconds for one turn; negative turns the other way" },
            "angle": { "type": "number", "default": 0, "description": "how far it has turned at time 0, in degrees" },
            "precession": {
                "type": "object",
                "required": ["axis", "period"],
                "additionalProperties": false,
                "description": "the slow turn of the axis itself, as the Earth's goes round the ecliptic's pole; the spin's period and angle are then counted from the frame that turns with it",
                "properties": {
                    "axis": { "$ref": "#/$defs/direction", "description": "the direction the spin's axis goes round; at time 0 the axis is where the spin says" },
                    "period": { "$ref": "#/$defs/period", "description": "seconds for the axis to go once round; negative the other way" }
                }
            }
        }
    });
    let orbit = json!({
        "type": "object",
        "required": ["around", "radius"],
        "additionalProperties": false,
        "not": { "required": ["eccentricity", "ratio"] },
        "properties": {
            "around": {
                "description": "what it goes round: a body of the world made before it (such as `my_pack:star`), or a point of the level in voxels",
                "oneOf": [
                    { "type": "string", "pattern": identifier_pattern() },
                    { "type": "array", "minItems": 3, "maxItems": 3, "items": { "type": "number" } }
                ]
            },
            "normal": { "$ref": "#/$defs/direction", "default": [0, 1, 0], "description": "the circle goes counter-clockwise looking down this (up if left out)" },
            "radius": { "type": "number", "exclusiveMinimum": 0, "maximum": POSITION_LIMIT, "description": "voxels: the radius of a circle, the semi-major axis of an ellipse" },
            "eccentricity": { "type": "number", "minimum": 0, "exclusiveMaximum": 1, "default": 0, "description": "how long the ellipse is, from 0 (a circle) up to but not including 1; not with `ratio`" },
            "ratio": { "type": "number", "minimum": SMALLEST_ORBIT_RATIO, "maximum": 1, "default": 1, "description": "1 - eccentricity, for an ellipse so long that its eccentricity has no digits left to say it; not with `eccentricity`" },
            "periapsis": { "type": "number", "default": 0, "description": "where the nearest point of an ellipse is, in degrees from where a circle starts, counter-clockwise looking down the normal" },
            "period": { "$ref": "#/$defs/period", "description": "seconds to go once round; negative goes the other way. Left out, it is worked out from the mass of the body it goes round (not for an orbit round a point)" },
            "phase": { "type": "number", "default": 0, "description": "how far round it is at time 0, in degrees (for an ellipse, the mean anomaly)" }
        }
    });
    json!({
        "$schema": DIALECT,
        "title": "A Voxunami body",
        "description": "one body of a pack, a planet in a level of the world; its name is the file's name",
        "type": "object",
        "required": ["level", "terrain", "extent_bricks"],
        "additionalProperties": false,
        "oneOf": [{ "required": ["mass"] }, { "required": ["surface_gravity"] }],
        "allOf": [{
            "if": { "required": ["rail"], "properties": { "rail": { "required": ["orbit"] } } },
            "then": { "not": { "required": ["position"] } }
        }],
        "properties": {
            "$schema": { "type": "string" },
            "level": {
                "description": "the level it is in, such as `my_game:space`",
                "$ref": "#/$defs/level"
            },
            "position": {
                "type": "array",
                "minItems": 3,
                "maxItems": 3,
                "items": { "type": "number", "minimum": -POSITION_LIMIT, "maximum": POSITION_LIMIT },
                "description": "where its centre is in the level, in voxels: x, y, z (the origin if left out)"
            },
            "terrain": {
                "type": "object",
                "required": ["family", "parameters"],
                "additionalProperties": false,
                "properties": {
                    "family": { "$ref": "#/$defs/family", "description": "the family of terrain generators that makes its ground" },
                    "parameters": { "type": "object", "description": "what the family takes" }
                },
                "allOf": parameters
            },
            "extent_bricks": {
                "type": "integer",
                "minimum": 1,
                "maximum": GREATEST_EXTENT_BRICKS,
                "description": "how many bricks (32 voxels) either way of its centre its ground reaches"
            },
            "mass": {
                "type": "number",
                "exclusiveMinimum": 0,
                "maximum": GREATEST_MASS,
                "description": "how heavy it is, in kilograms (give this or surface_gravity)"
            },
            "surface_gravity": {
                "type": "number",
                "exclusiveMinimum": 0,
                "description": "as heavy as it must be to pull this hard at its surface, in metres a second a second (give this or mass)"
            },
            "atmosphere_radius": {
                "type": "number",
                "exclusiveMinimum": 0,
                "description": "how far from its middle its air reaches, in voxels: in it no ship goes round on a rail. Left out, it has no air"
            },
            "far_look": {
                "type": "object",
                "additionalProperties": false,
                "description": "how it is seen from too far off for its ground to be drawn: a ball of one colour in the sky (a plain grey one that does not shine, if left out)",
                "properties": {
                    "color": {
                        "type": "array",
                        "minItems": 3,
                        "maxItems": 3,
                        "items": { "type": "integer", "minimum": 0, "maximum": 255 },
                        "description": "its colour: red, green, blue"
                    },
                    "shines": { "type": "boolean", "description": "whether it shines by itself, as a star does, and lights the others" }
                }
            },
            "rail": {
                "type": "object",
                "minProperties": 1,
                "additionalProperties": false,
                "description": "how it moves, as a function of the time of the world: a spin, an orbit or both. A body that goes round has its place from its orbit and gives no position",
                "properties": {
                    "spin": spin,
                    "orbit": orbit,
                    "series": {
                        "type": "object",
                        "description": "with an orbit: the computed series that says where the body is in place of the orbit's ellipse (seconds_per_unit, valid, axes, and rectangular or spherical lists of terms; tools/make_series.py writes those of the real solar system)"
                    }
                }
            }
        },
        "$defs": {
            "level": level,
            "family": family,
            "direction": { "type": "array", "minItems": 3, "maxItems": 3, "items": { "type": "number" }, "not": { "const": [0, 0, 0] }, "description": "x, y, z" },
            "period": { "type": "number", "not": { "const": 0 } }
        }
    })
}

fn patch() -> Value {
    let identifier = json!({ "type": "string", "pattern": identifier_pattern() });
    let property_value = json!({ "type": ["boolean", "integer", "string"] });
    let state = json!({ "type": "integer", "minimum": 0 });
    let operation = |properties: Value, required: &[&str]| {
        json!({
            "type": "object",
            "required": required,
            "additionalProperties": false,
            "properties": properties
        })
    };
    json!({
        "$schema": DIALECT,
        "title": "A Voxunami patch",
        "description": "changes to a block that already exists",
        "type": "object",
        "required": ["target", "operations"],
        "additionalProperties": false,
        "$defs": { "color": color(), "shape": shape(), "face_colors": face_colors() },
        "properties": {
            "$schema": { "type": "string" },
            "target": {
                "type": "string",
                "pattern": identifier_pattern(),
                "description": "the block to change, such as `base_blocks:lamp`"
            },
            "optional": {
                "type": "boolean",
                "default": false,
                "description": "skip the patch, and say so, if the block or a property it names is not there"
            },
            "operations": {
                "type": "array",
                "minItems": 1,
                "items": { "oneOf": [
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "property": identifier,
                        "state": state,
                        "value": property_value
                    }), &["op", "property", "value"]),
                    operation(json!({
                        "op": { "const": "remove" },
                        "property": identifier,
                        "state": state
                    }), &["op", "property"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "color" },
                        "value": { "$ref": "#/$defs/color" }
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "sight_through" },
                        "value": { "type": "boolean" }
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "light_through" },
                        "value": { "type": "boolean" }
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "transparency" },
                        "value": { "enum": transparency_words() }
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "const": "remove" },
                        "path": { "const": "transparency" }
                    }), &["op", "path"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "state_colors" },
                        "value": { "type": "array", "minItems": 1, "items": { "$ref": "#/$defs/color" } }
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "const": "remove" },
                        "path": { "const": "state_colors" }
                    }), &["op", "path"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "face_colors" },
                        "value": { "$ref": "#/$defs/face_colors" }
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "enum": ["test", "set"] },
                        "path": { "const": "texture" },
                        "value": identifier
                    }), &["op", "path", "value"]),
                    operation(json!({
                        "op": { "const": "remove" },
                        "path": { "const": "texture" }
                    }), &["op", "path"]),
                    operation(json!({
                        "op": { "const": "remove" },
                        "path": { "const": "face_colors" }
                    }), &["op", "path"]),
                    operation(json!({
                        "op": { "const": "add" },
                        "shape": { "$ref": "#/$defs/shape" }
                    }), &["op", "shape"]),
                ] }
            }
        }
    })
}

impl PackSchemas {
    /// The files to write for editors to read: each name with the schema's text.
    pub fn files(&self) -> [(&'static str, String); 4] {
        let text = |schema: &Value| {
            let mut text = serde_json::to_string_pretty(schema).expect("a schema is JSON");
            text.push('\n');
            text
        };
        [
            ("pack.schema.json", text(&self.manifest)),
            ("block.schema.json", text(&self.block)),
            ("patch.schema.json", text(&self.patch)),
            ("body.schema.json", text(&self.body)),
        ]
    }
}

/// The schemas for a game that declares these properties and has these families of generators and levels.
pub fn pack_schemas(schema: &PropertySchema, bodies: &BodyContext<'_>) -> PackSchemas {
    PackSchemas {
        manifest: manifest(),
        block: block(schema),
        patch: patch(),
        body: body(bodies),
    }
}
