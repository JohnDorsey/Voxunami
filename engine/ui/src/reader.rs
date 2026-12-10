//! A screen from plain data: the dictionaries of a script, and the JSON of a pack file later. One reader, so both are the
//! same format. Anything unknown is refused, saying where; nothing is ignored in silence.

use std::collections::BTreeMap;

use namespaced_id::NamespacedId;

use crate::model::{MAXIMUM_DEPTH, MAXIMUM_NODES};
use crate::screen::{
    Flow, Fraction, Part, PartKind, Place, Screen, Section, Slot, Style, Text, under,
};

/// Plain data, as a script or a file holds it.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Nothing,
    Truth(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    List(Vec<Data>),
    /// The keys and what they hold, in the order they were written.
    Map(Vec<(String, Data)>),
}

impl Data {
    /// What it is, for a message that says what was found in place of what was wanted.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Nothing => "None",
            Self::Truth(_) => "True or False",
            Self::Integer(_) => "a whole number",
            Self::Float(_) => "a number",
            Self::Text(_) => "a text",
            Self::List(_) => "a list",
            Self::Map(_) => "a dictionary",
        }
    }
}

/// Why data is not a screen, and where: `children[1]: a button has no "txt" (it has type, name, text, action)`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}{}{problem}", .path, if .path.is_empty() { "" } else { ": " })]
pub struct ReadError {
    pub path: String,
    pub problem: String,
}

fn wrong<T>(path: &str, problem: impl Into<String>) -> Result<T, ReadError> {
    Err(ReadError {
        path: path.to_owned(),
        problem: problem.into(),
    })
}

/// The kinds of part, with what each is called in a message and the keys it may have. The reader goes by this table,
/// and so does the generated schema of screen files, so that the two cannot differ about what a part may say.
pub const PART_KINDS: [(&str, &str, &[&str]); 7] = [
    (
        "panel",
        "a panel",
        &[
            "type",
            "name",
            "title",
            "children",
            "direction",
            "style",
            "if",
            "unless",
        ],
    ),
    (
        "label",
        "a label",
        &["type", "name", "text", "style", "if", "unless"],
    ),
    (
        "button",
        "a button",
        &["type", "name", "text", "action", "if", "unless"],
    ),
    (
        "bar",
        "a bar",
        &["type", "name", "fraction", "width", "style", "if", "unless"],
    ),
    (
        "swatch",
        "a swatch",
        &["type", "name", "block", "count", "selected", "if", "unless"],
    ),
    (
        "space",
        "a space",
        &["type", "name", "size", "if", "unless"],
    ),
    (
        "each",
        "a repeat",
        &[
            "type", "name", "list", "as", "children", "empty", "if", "unless",
        ],
    ),
];

/// The keys of a whole screen.
pub const SCREEN_KEYS: [&str; 10] = [
    "type",
    "name",
    "title",
    "children",
    "place",
    "direction",
    "style",
    "takes_input",
    "if",
    "unless",
];

/// A part as a dictionary: what it holds by key, with what was not asked for left over to be refused.
struct Fields<'data> {
    path: String,
    /// What it is, as `a button`.
    what: &'static str,
    entries: BTreeMap<&'data str, &'data Data>,
}

impl<'data> Fields<'data> {
    /// Takes the dictionary apart, refusing any key that is not among `known`.
    fn new(
        path: &str,
        what: &'static str,
        entries: &'data [(String, Data)],
        known: &[&str],
    ) -> Result<Self, ReadError> {
        let mut fields = BTreeMap::new();
        for (key, value) in entries {
            if !known.contains(&key.as_str()) {
                return wrong(
                    path,
                    format!(
                        "{what} must have only these keys: {} (not {key:?})",
                        known.join(", ")
                    ),
                );
            }
            if fields.insert(key.as_str(), value).is_some() {
                return wrong(path, format!("{key:?} must not be there twice"));
            }
        }
        Ok(Self {
            path: path.to_owned(),
            what,
            entries: fields,
        })
    }

    /// What is under a key, if anything is: `None` for a key that is absent or holds None.
    fn get(&self, key: &str) -> Option<&'data Data> {
        self.entries
            .get(key)
            .copied()
            .filter(|data| **data != Data::Nothing)
    }

    fn need(&self, key: &str) -> Result<&'data Data, ReadError> {
        match self.get(key) {
            Some(data) => Ok(data),
            None => wrong(&self.path, format!("{} must have {key:?}", self.what)),
        }
    }

    fn at(&self, key: &str) -> String {
        under(&self.path, key)
    }

    fn string(&self, key: &str) -> Result<Option<&'data str>, ReadError> {
        match self.get(key) {
            None => Ok(None),
            Some(Data::Text(text)) => Ok(Some(text)),
            Some(other) => wrong(
                &self.at(key),
                format!("must be a text, not {}", other.kind()),
            ),
        }
    }

    fn truth(&self, key: &str) -> Result<bool, ReadError> {
        match self.get(key) {
            None => Ok(false),
            Some(Data::Truth(truth)) => Ok(*truth),
            Some(other) => wrong(
                &self.at(key),
                format!("must be True or False, not {}", other.kind()),
            ),
        }
    }

    /// A whole number from nought, small enough for what holds it.
    fn count<T: TryFrom<i64>>(&self, key: &str) -> Result<Option<T>, ReadError> {
        match self.get(key) {
            None => Ok(None),
            Some(Data::Integer(number)) => match T::try_from(*number) {
                Ok(count) if *number >= 0 => Ok(Some(count)),
                _ => wrong(
                    &self.at(key),
                    format!("must be 0 or more and small enough to be used here, not {number}"),
                ),
            },
            Some(other) => wrong(
                &self.at(key),
                format!("must be a whole number, not {}", other.kind()),
            ),
        }
    }

    /// One of the names there are, or the first if none is given.
    fn one_of<T: Copy>(&self, key: &str, names: &[(&str, T)]) -> Result<T, ReadError> {
        let Some(typed) = self.string(key)? else {
            return Ok(names[0].1);
        };
        match names.iter().find(|(name, _)| *name == typed) {
            Some((_, value)) => Ok(*value),
            None => {
                let there: Vec<&str> = names.iter().map(|(name, _)| *name).collect();
                wrong(
                    &self.at(key),
                    format!("must be one of {}, not {typed:?}", there.join(", ")),
                )
            }
        }
    }

    /// A look: one of the engine's, or a name like `pack:name`.
    fn style(&self) -> Result<Style, ReadError> {
        let Some(typed) = self.string("style")? else {
            return Ok(Style::Default);
        };
        if let Some(style) = Style::ALL.into_iter().find(|style| style.name() == typed) {
            return Ok(style);
        }
        if let Ok(name) = typed.parse() {
            return Ok(Style::Named(name));
        }
        wrong(
            &self.at("style"),
            format!(
                "must be one of default, muted, good, warning, bad, or a name like pack:name, not {typed:?}"
            ),
        )
    }

    fn identifier(&self, key: &str) -> Result<NamespacedId, ReadError> {
        match self.need(key)? {
            Data::Text(text) => text.parse().or_else(|_| {
                wrong(
                    &self.at(key),
                    format!("must be an identifier like pack:name, not {text:?}"),
                )
            }),
            other => wrong(
                &self.at(key),
                format!("must be a text, not {}", other.kind()),
            ),
        }
    }
}

/// A text: a string, `{"value": name}`, or `{"key": ..., "fallback": ..., "with": {...}}`.
fn text(path: &str, data: &Data, inside_a_keyed: bool) -> Result<Text, ReadError> {
    let entries = match data {
        Data::Text(text) => return Ok(Text::Plain(text.clone())),
        Data::Map(entries) => entries,
        other => {
            return wrong(
                path,
                format!(
                    "must be a text, a {{\"value\": ...}} or a {{\"key\": ...}}, not {}",
                    other.kind()
                ),
            );
        }
    };
    if entries.iter().any(|(key, _)| key == "value") {
        let fields = Fields::new(path, "a value", entries, &["value"])?;
        return Ok(Text::Value(
            fields.string("value")?.unwrap_or_default().to_owned(),
        ));
    }
    if inside_a_keyed {
        return wrong(path, "a thing put into a text must be a text or a value");
    }
    let fields = Fields::new(path, "a keyed text", entries, &["key", "fallback", "with"])?;
    let key = fields.identifier("key")?;
    fields.need("fallback")?;
    let fallback = fields.string("fallback")?.unwrap_or_default().to_owned();
    let with = match fields.get("with") {
        None => BTreeMap::new(),
        Some(Data::Map(entries)) => entries
            .iter()
            .map(|(name, data)| {
                let path = under(&fields.at("with"), name);
                Ok((name.clone(), text(&path, data, true)?))
            })
            .collect::<Result<_, ReadError>>()?,
        Some(other) => {
            return wrong(
                &fields.at("with"),
                format!("must be a dictionary, not {}", other.kind()),
            );
        }
    };
    Ok(Text::Keyed {
        key,
        fallback,
        with,
    })
}

/// `{"value": reference}`, where nothing else will do.
fn reference(path: &str, data: &Data) -> Result<String, ReadError> {
    let Data::Map(entries) = data else {
        return wrong(
            path,
            format!("must be a {{\"value\": ...}}, not {}", data.kind()),
        );
    };
    let fields = Fields::new(path, "a value", entries, &["value"])?;
    fields.need("value")?;
    Ok(fields.string("value")?.unwrap_or_default().to_owned())
}

/// The keyed text a value holds, if that is what it is.
pub(crate) fn keyed_text(data: &Data) -> Option<Text> {
    match text("", data, false) {
        Ok(keyed @ Text::Keyed { .. }) => Some(keyed),
        _ => None,
    }
}

fn fraction(path: &str, data: &Data) -> Result<Fraction, ReadError> {
    let number = match data {
        Data::Integer(number) => *number as f64,
        Data::Float(number) => *number,
        Data::Map(entries) => {
            let fields = Fields::new(path, "a value", entries, &["value"])?;
            fields.need("value")?;
            return Ok(Fraction::Value(
                fields.string("value")?.unwrap_or_default().to_owned(),
            ));
        }
        other => {
            return wrong(
                path,
                format!(
                    "must be a number from 0 to 1 or a value, not {}",
                    other.kind()
                ),
            );
        }
    };
    if !(0.0..=1.0).contains(&number) {
        return wrong(path, "must be a number from 0 to 1");
    }
    Ok(Fraction::Permille((number * 1000.0).round() as u16))
}

/// What has been read, so that data too large or too deep is refused before it is all walked.
#[derive(Default)]
struct Reading {
    parts: usize,
}

impl Reading {
    fn section(&mut self, fields: &Fields<'_>, depth: usize) -> Result<Section, ReadError> {
        if depth > MAXIMUM_DEPTH {
            return too_deep(&fields.path);
        }
        let title = fields
            .get("title")
            .map(|data| text(&fields.at("title"), data, false))
            .transpose()?;
        let direction =
            fields.one_of("direction", &[("column", Flow::Column), ("row", Flow::Row)])?;
        let style = fields.style()?;
        let children = self.parts_of(fields, "children", depth)?;
        Ok(Section {
            title,
            direction,
            style,
            children,
        })
    }

    /// The parts under `key`, none if there is no such key.
    fn parts_of(
        &mut self,
        fields: &Fields<'_>,
        key: &str,
        depth: usize,
    ) -> Result<Vec<Part>, ReadError> {
        match fields.get(key) {
            None => Ok(Vec::new()),
            Some(Data::List(parts)) => parts
                .iter()
                .enumerate()
                .map(|(index, part)| {
                    let path = under(&fields.path, &format!("{key}[{index}]"));
                    self.part(&path, part, depth)
                })
                .collect(),
            Some(other) => wrong(
                &fields.at(key),
                format!("must be a list, not {}", other.kind()),
            ),
        }
    }

    fn part(&mut self, path: &str, data: &Data, depth: usize) -> Result<Part, ReadError> {
        self.parts += 1;
        if self.parts > MAXIMUM_NODES {
            return wrong(
                path,
                format!("there must not be more than {MAXIMUM_NODES} parts"),
            );
        }
        let (entries, kind) = typed(path, data)?;
        if kind == "screen" {
            return wrong(path, "a screen must be the whole, and not a part of one");
        }
        let Some((_, what, known)) = PART_KINDS.iter().find(|(name, _, _)| *name == kind) else {
            let kinds: Vec<&str> = PART_KINDS.iter().map(|(name, _, _)| *name).collect();
            return wrong(
                path,
                format!("a part must be one of {}, not {kind:?}", kinds.join(", ")),
            );
        };
        let fields = Fields::new(path, what, entries, known)?;
        let needed_text = |key: &str| text(&fields.at(key), fields.need(key)?, false);
        let kind = match kind {
            "panel" => PartKind::Panel(self.section(&fields, depth + 1)?),
            "label" => PartKind::Label {
                text: needed_text("text")?,
                style: fields.style()?,
            },
            "button" => {
                fields.need("action")?;
                PartKind::Button {
                    text: needed_text("text")?,
                    action: fields.string("action")?.unwrap_or_default().to_owned(),
                }
            }
            "bar" => PartKind::Bar {
                fraction: fraction(&fields.at("fraction"), fields.need("fraction")?)?,
                width: fields.count("width")?.unwrap_or(DEFAULT_BAR_WIDTH),
                style: fields.style()?,
            },
            "swatch" => PartKind::Swatch {
                block: match fields.need("block")? {
                    data @ Data::Map(_) => Slot::Value(reference(&fields.at("block"), data)?),
                    _ => Slot::Given(fields.identifier("block")?),
                },
                count: match fields.get("count") {
                    Some(data @ Data::Map(_)) => {
                        Some(Slot::Value(reference(&fields.at("count"), data)?))
                    }
                    _ => fields.count("count")?.map(Slot::Given),
                },
                selected: match fields.get("selected") {
                    Some(data @ Data::Map(_)) => {
                        Slot::Value(reference(&fields.at("selected"), data)?)
                    }
                    _ => Slot::Given(fields.truth("selected")?),
                },
            },
            "each" => {
                // (a repeat is a level, as a panel is, so that what is nested stays shallow)
                if depth >= MAXIMUM_DEPTH {
                    return too_deep(path);
                }
                let list = reference(&fields.at("list"), fields.need("list")?)?;
                fields.need("as")?;
                PartKind::Each {
                    list,
                    item: fields.string("as")?.unwrap_or_default().to_owned(),
                    children: self.parts_of(&fields, "children", depth + 1)?,
                    empty: self.parts_of(&fields, "empty", depth + 1)?,
                }
            }
            _ => {
                fields.need("size")?;
                PartKind::Space(fields.count("size")?.unwrap_or_default())
            }
        };
        let mut part = Part {
            name: fields.string("name")?.map(str::to_owned),
            kind,
        };
        for (key, wanted) in [("unless", false), ("if", true)] {
            if let Some(data) = fields.get(key) {
                part = PartKind::When {
                    value: reference(&fields.at(key), data)?,
                    wanted,
                    part: Box::new(part),
                }
                .into();
            }
        }
        Ok(part)
    }
}

fn too_deep<T>(path: &str) -> Result<T, ReadError> {
    wrong(
        path,
        format!("panels must not be nested more than {MAXIMUM_DEPTH} deep"),
    )
}

/// How wide a bar is that does not say, in letters.
const DEFAULT_BAR_WIDTH: u16 = 10;

/// What a dictionary holds.
type Entries = [(String, Data)];

/// A dictionary that says what it is.
fn typed<'data>(path: &str, data: &'data Data) -> Result<(&'data Entries, &'data str), ReadError> {
    let Data::Map(entries) = data else {
        return wrong(
            path,
            format!("must be a dictionary with a \"type\", not {}", data.kind()),
        );
    };
    match entries.iter().find(|(key, _)| key == "type") {
        Some((_, Data::Text(kind))) => Ok((entries, kind)),
        Some((_, other)) => wrong(
            &under(path, "type"),
            format!("must be a text, not {}", other.kind()),
        ),
        None => wrong(path, "must have a \"type\""),
    }
}

impl Screen {
    /// Reads a screen, and checks it ([`Screen::check`]).
    pub fn read(data: &Data) -> Result<Self, ReadError> {
        let (entries, kind) = typed("", data)?;
        if kind != "screen" {
            return wrong(
                "",
                format!("the whole must be of type \"screen\", not {kind:?}"),
            );
        }
        let fields = Fields::new("", "a screen", entries, &SCREEN_KEYS)?;
        let condition = |key: &str| {
            fields
                .get(key)
                .map(|data| reference(&fields.at(key), data))
                .transpose()
        };
        let screen = Screen {
            name: fields.string("name")?.map(str::to_owned),
            place: fields.one_of("place", &Place::ALL.map(|place| (place.name(), place)))?,
            takes_input: fields.truth("takes_input")?,
            shown_if: condition("if")?,
            shown_unless: condition("unless")?,
            root: Reading::default().section(&fields, 1)?,
        };
        screen.check().map_err(|error| ReadError {
            path: error.path,
            problem: error.fault.to_string(),
        })?;
        Ok(screen)
    }
}
