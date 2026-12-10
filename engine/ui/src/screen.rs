//! A screen as it is written: by a script, by a pack file later, and as the server sends it (`docs/specs/screens-spec.md`).
//! It names its looks, its blocks and what its buttons ask for, where an [`Ui`] has colours and numbers: the client turns a
//! screen into an [`Ui`] to lay it out ([`Screen::drawn`]).
//!
//! A screen that was written may ask for *values* (`{"value": "visits"}`, or `{"value": "ship.name"}` for a field of
//! one), repeat parts for each item of a list ([`PartKind::Each`]) and show a part only if a value says so
//! ([`PartKind::When`]). Whoever holds it fills all of that in ([`Screen::filled`]); only a filled screen is sent.

use std::collections::{BTreeMap, BTreeSet};

use namespaced_id::NamespacedId;

use crate::model::{
    Anchor, Color, Direction, MAXIMUM_BAR_CELLS, MAXIMUM_DEPTH, MAXIMUM_NODES, MAXIMUM_SPACE,
    MAXIMUM_TEXT_CHARACTERS, Node, Panel, Ui,
};
use crate::reader::{Data, keyed_text};
use crate::styles::Styles;

/// How many letters the name of a part, an action or a value may have.
pub const MAXIMUM_NAME: usize = 32;
/// How many things a keyed text may be given to put into itself.
pub const MAXIMUM_PARAMETERS: usize = 8;
/// How much work filling a screen in may be: the written parts looked at and the rows of its repeats. A repeat that
/// makes nothing costs as much to go through as one that does.
const MAXIMUM_FILLING_STEPS: usize = 10_000;
/// How many names a value may have with its dots: the value and the fields reached through it.
pub const MAXIMUM_FIELDS: usize = 4;

/// Something a written screen gives outright, or asks a value for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot<T> {
    Given(T),
    Value(String),
}

/// A look, by name: one of the engine's five, or one that files give a name of their own. What each is drawn with is
/// the client's to say ([`Styles`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Default,
    Muted,
    Good,
    Warning,
    Bad,
    Named(NamespacedId),
}

impl Style {
    /// The engine's own.
    pub const ALL: [Self; 5] = [
        Self::Default,
        Self::Muted,
        Self::Good,
        Self::Warning,
        Self::Bad,
    ];

    pub fn name(&self) -> &str {
        match self {
            Self::Default => "default",
            Self::Muted => "muted",
            Self::Good => "good",
            Self::Warning => "warning",
            Self::Bad => "bad",
            Self::Named(name) => name.as_str(),
        }
    }
}

/// Where on the screen a screen sits. "Start" is the left in a language read from left to right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Center,
    Top,
    Bottom,
    Start,
    End,
    TopStart,
    TopEnd,
    BottomStart,
    BottomEnd,
}

impl Place {
    pub const ALL: [Self; 9] = [
        Self::Center,
        Self::Top,
        Self::Bottom,
        Self::Start,
        Self::End,
        Self::TopStart,
        Self::TopEnd,
        Self::BottomStart,
        Self::BottomEnd,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Start => "start",
            Self::End => "end",
            Self::TopStart => "top_start",
            Self::TopEnd => "top_end",
            Self::BottomStart => "bottom_start",
            Self::BottomEnd => "bottom_end",
        }
    }

    const fn anchor(self) -> Anchor {
        match self {
            Self::Center => Anchor::Center,
            Self::Top => Anchor::Top,
            Self::Bottom => Anchor::Bottom,
            Self::Start => Anchor::Left,
            Self::End => Anchor::Right,
            Self::TopStart => Anchor::TopLeft,
            Self::TopEnd => Anchor::TopRight,
            Self::BottomStart => Anchor::BottomLeft,
            Self::BottomEnd => Anchor::BottomRight,
        }
    }
}

/// A piece of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    /// Shown as it is.
    Plain(String),
    /// The value of this name, filled in before the screen is sent.
    Value(String),
    /// Translated by the client by its key; until there are translations it shows the fallback, with `{name}` replaced by
    /// what `with` gives for the name.
    Keyed {
        key: NamespacedId,
        fallback: String,
        with: BTreeMap<String, Text>,
    },
}

impl Text {
    pub fn plain(text: impl Into<String>) -> Self {
        Self::Plain(text.into())
    }

    /// The letters shown: the text, or a keyed text's fallback with its parameters put in, cut to what a text may hold.
    /// A value that was never filled in shows nothing.
    pub fn shown(&self) -> String {
        match self {
            Self::Plain(text) => text.clone(),
            Self::Value(_) => String::new(),
            Self::Keyed { fallback, with, .. } => {
                let mut shown = String::new();
                let mut rest = fallback.as_str();
                while let Some(open) = rest.find('{') {
                    shown.push_str(&rest[..open]);
                    rest = &rest[open..];
                    let named = rest
                        .find('}')
                        .and_then(|close| Some((close, with.get(&rest[1..close])?)));
                    match named {
                        Some((close, value)) => {
                            shown.push_str(&value.shown());
                            rest = &rest[close + 1..];
                        }
                        None => {
                            shown.push('{');
                            rest = &rest[1..];
                        }
                    }
                }
                shown.push_str(rest);
                shown.chars().take(MAXIMUM_TEXT_CHARACTERS).collect()
            }
        }
    }
}

/// How full a bar is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fraction {
    /// In thousandths.
    Permille(u16),
    Value(String),
}

/// A box with an optional title and parts that flow in a row or a column.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    pub title: Option<Text>,
    pub direction: Flow,
    pub style: Style,
    pub children: Vec<Part>,
}

/// Which way a [`Section`] lays its parts out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flow {
    #[default]
    Column,
    Row,
}

/// One part, with the name it was given, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: Option<String>,
    pub kind: PartKind,
}

impl From<PartKind> for Part {
    fn from(kind: PartKind) -> Self {
        Self { name: None, kind }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartKind {
    Panel(Section),
    Label {
        text: Text,
        style: Style,
    },
    /// Something to press. `action` says what it asks for, and is unique in a screen.
    Button {
        text: Text,
        action: String,
    },
    /// A bar `width` letters wide.
    Bar {
        fraction: Fraction,
        width: u16,
        style: Style,
    },
    /// A block as an item's icon, with how many there are if that is worth saying, and whether it is the one chosen.
    Swatch {
        block: Slot<NamespacedId>,
        count: Option<Slot<u32>>,
        selected: Slot<bool>,
    },
    /// Empty room, this many pixels along the way the section flows.
    Space(u16),
    /// `children` once for every item of the list the value `list` holds, each item called `item` while they are filled
    /// in; `empty` if there is none. The parts take their places in the section the repeat is in.
    Each {
        list: String,
        item: String,
        children: Vec<Part>,
        empty: Vec<Part>,
    },
    /// The part, if the value is `wanted` (`if` wants true, `unless` false).
    When {
        value: String,
        wanted: bool,
        part: Box<Part>,
    },
}

/// A whole screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub name: Option<String>,
    pub place: Place,
    /// Whether it asks for the player's input though it has no button.
    pub takes_input: bool,
    /// It shows only if this value is true.
    pub shown_if: Option<String>,
    /// It does not show if this value is true.
    pub shown_unless: Option<String>,
    pub root: Section,
}

/// Why a screen is refused. Each is said with where, by [`ScreenError`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    #[error("panels must not be nested more than {MAXIMUM_DEPTH} deep")]
    TooDeep,
    #[error("there must not be more than {MAXIMUM_NODES} parts")]
    TooManyParts,
    #[error("a piece of text must not be longer than {MAXIMUM_TEXT_CHARACTERS} letters")]
    TextTooLong,
    #[error("a name must be 1 to {MAXIMUM_NAME} letters, digits and _, not {0:?}")]
    BadName(String),
    #[error("two parts must not be named {0:?}")]
    NameTwice(String),
    #[error("two buttons must not ask for {0:?}")]
    ActionTwice(String),
    #[error("a bar must not be more than full")]
    BarOverfull,
    #[error("a bar must be at most {MAXIMUM_BAR_CELLS} letters wide")]
    BarTooWide,
    #[error("a space must be at most {MAXIMUM_SPACE}")]
    SpaceTooBig,
    #[error("a text must be given at most {MAXIMUM_PARAMETERS} things to put into it")]
    TooManyParameters,
    #[error("a thing put into a text must be a text or a value, not another keyed text")]
    KeyedInKeyed,
    #[error("there is no value {0:?}")]
    NoValue(String),
    #[error("the value {0:?} must not be longer than {MAXIMUM_TEXT_CHARACTERS} letters")]
    ValueTooLong(String),
    #[error("the value {0:?} fills a bar, so it must be a number from 0 to 1")]
    NotAFraction(String),
    #[error("a value must be a name, or a name and its fields with dots between, not {0:?}")]
    BadReference(String),
    #[error("a button cannot be repeated yet: a press could not say which")]
    ButtonRepeated,
    #[error("the value {0:?} has no such field")]
    NoField(String),
    #[error("the value {0:?} must be a list")]
    NotAList(String),
    #[error("the value {0:?} must be True or False")]
    NotATruth(String),
    #[error("the value {0:?} must be a block like pack:name")]
    NotABlock(String),
    #[error("the value {0:?} must be a count")]
    NotACount(String),
    #[error("the value {0:?} must be something that can be shown as a text")]
    NotShowable(String),
}

/// A fault and where it is: `children[1].text`, empty for the screen itself.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}{}{fault}", .path, if .path.is_empty() { "" } else { ": " })]
pub struct ScreenError {
    pub path: String,
    pub fault: Fault,
}

fn fault(path: &str, fault: Fault) -> ScreenError {
    ScreenError {
        path: path.to_owned(),
        fault,
    }
}

/// The path of a thing inside the thing at `path`.
pub(crate) fn under(path: &str, step: &str) -> String {
    if path.is_empty() {
        step.to_owned()
    } else {
        format!("{path}.{step}")
    }
}

/// Whether a text can name a part, an action or a value.
pub fn is_name(text: &str) -> bool {
    (1..=MAXIMUM_NAME).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn check_name(path: &str, name: &str) -> Result<(), ScreenError> {
    if is_name(name) {
        Ok(())
    } else {
        Err(fault(path, Fault::BadName(name.to_owned())))
    }
}

/// Whether a text says which value: a name, or an identifier like `pack:name` for a value the player's own window knows,
/// and after it any fields to reach into, with dots between.
pub fn is_reference(text: &str) -> bool {
    let mut names = text.split('.');
    let head = names.next().unwrap_or_default();
    (is_name(head) || head.parse::<NamespacedId>().is_ok())
        && names.clone().count() < MAXIMUM_FIELDS
        && names.all(is_name)
}

fn check_reference(path: &str, reference: &str) -> Result<(), ScreenError> {
    if is_reference(reference) {
        Ok(())
    } else if reference.contains(['.', ':']) {
        Err(fault(path, Fault::BadReference(reference.to_owned())))
    } else {
        Err(fault(path, Fault::BadName(reference.to_owned())))
    }
}

/// The value a reference begins with, before any fields.
fn head(reference: &str) -> &str {
    reference.split('.').next().unwrap_or_default()
}

fn check_text(path: &str, text: &Text) -> Result<(), ScreenError> {
    let too_long = |text: &str| text.chars().count() > MAXIMUM_TEXT_CHARACTERS;
    match text {
        Text::Plain(text) if too_long(text) => Err(fault(path, Fault::TextTooLong)),
        Text::Plain(_) => Ok(()),
        Text::Value(name) => check_reference(path, name),
        Text::Keyed { fallback, with, .. } => {
            if too_long(fallback) {
                return Err(fault(path, Fault::TextTooLong));
            }
            if with.len() > MAXIMUM_PARAMETERS {
                return Err(fault(path, Fault::TooManyParameters));
            }
            for (name, inner) in with {
                check_name(path, name)?;
                if matches!(inner, Text::Keyed { .. }) {
                    return Err(fault(path, Fault::KeyedInKeyed));
                }
                check_text(&under(path, name), inner)?;
            }
            Ok(())
        }
    }
}

#[derive(Default)]
struct Checking {
    parts: usize,
    names: BTreeSet<String>,
    actions: BTreeSet<String>,
}

impl Checking {
    fn name(&mut self, path: &str, name: &str) -> Result<(), ScreenError> {
        check_name(path, name)?;
        if self.names.insert(name.to_owned()) {
            Ok(())
        } else {
            Err(fault(path, Fault::NameTwice(name.to_owned())))
        }
    }

    fn section(
        &mut self,
        path: &str,
        section: &Section,
        depth: usize,
        repeated: bool,
    ) -> Result<(), ScreenError> {
        if depth > MAXIMUM_DEPTH {
            return Err(fault(path, Fault::TooDeep));
        }
        if let Some(title) = &section.title {
            check_text(&under(path, "title"), title)?;
        }
        self.parts_of(path, "children", &section.children, depth, repeated)
    }

    fn parts_of(
        &mut self,
        path: &str,
        list: &str,
        parts: &[Part],
        depth: usize,
        repeated: bool,
    ) -> Result<(), ScreenError> {
        for (index, part) in parts.iter().enumerate() {
            let path = under(path, &format!("{list}[{index}]"));
            self.part(&path, part, depth, repeated)?;
        }
        Ok(())
    }

    fn part(
        &mut self,
        path: &str,
        part: &Part,
        depth: usize,
        repeated: bool,
    ) -> Result<(), ScreenError> {
        // (a condition is a thing said about a part, not a part more; the conditions of one part are at most two)
        if let PartKind::When {
            value,
            wanted,
            part: inner,
        } = &part.kind
        {
            check_reference(&under(path, if *wanted { "if" } else { "unless" }), value)?;
            return self.part(path, inner, depth, repeated);
        }
        self.parts += 1;
        if self.parts > MAXIMUM_NODES {
            return Err(fault(path, Fault::TooManyParts));
        }
        if let Some(name) = &part.name {
            self.name(path, name)?;
        }
        match &part.kind {
            PartKind::Panel(inner) => self.section(path, inner, depth + 1, repeated)?,
            PartKind::Label { text, .. } => check_text(&under(path, "text"), text)?,
            PartKind::Button { text, action } => {
                if repeated {
                    return Err(fault(path, Fault::ButtonRepeated));
                }
                check_text(&under(path, "text"), text)?;
                check_name(&under(path, "action"), action)?;
                if !self.actions.insert(action.clone()) {
                    return Err(fault(path, Fault::ActionTwice(action.clone())));
                }
            }
            PartKind::Bar {
                fraction, width, ..
            } => {
                match fraction {
                    Fraction::Permille(permille) if *permille > 1000 => {
                        return Err(fault(path, Fault::BarOverfull));
                    }
                    Fraction::Permille(_) => {}
                    Fraction::Value(name) => check_reference(path, name)?,
                }
                if *width > MAXIMUM_BAR_CELLS {
                    return Err(fault(path, Fault::BarTooWide));
                }
            }
            PartKind::Swatch {
                block,
                count,
                selected,
            } => {
                if let Slot::Value(name) = block {
                    check_reference(&under(path, "block"), name)?;
                }
                if let Some(Slot::Value(name)) = count {
                    check_reference(&under(path, "count"), name)?;
                }
                if let Slot::Value(name) = selected {
                    check_reference(&under(path, "selected"), name)?;
                }
            }
            PartKind::Space(size) => {
                if *size > MAXIMUM_SPACE {
                    return Err(fault(path, Fault::SpaceTooBig));
                }
            }
            PartKind::Each {
                list,
                item,
                children,
                empty,
            } => {
                check_reference(&under(path, "list"), list)?;
                check_name(&under(path, "as"), item)?;
                if depth >= MAXIMUM_DEPTH {
                    return Err(fault(path, Fault::TooDeep));
                }
                self.parts_of(path, "children", children, depth + 1, true)?;
                self.parts_of(path, "empty", empty, depth + 1, repeated)?;
            }
            PartKind::When { .. } => unreachable!("looked at above"),
        }
        Ok(())
    }
}

/// Calls `visit` with every part from this section down, in the order they are written, conditions and repeats included.
fn each_part<'screen>(section: &'screen Section, visit: &mut impl FnMut(&'screen Part)) {
    fn walk<'screen>(part: &'screen Part, visit: &mut impl FnMut(&'screen Part)) {
        visit(part);
        match &part.kind {
            PartKind::Panel(inner) => each_part(inner, visit),
            PartKind::When { part, .. } => walk(part, visit),
            PartKind::Each {
                children, empty, ..
            } => {
                for part in children.iter().chain(empty) {
                    walk(part, visit);
                }
            }
            _ => {}
        }
    }
    for part in &section.children {
        walk(part, visit);
    }
}

/// The names of the values a written screen asks of whoever fills it in: not the items its repeats name themselves.
#[derive(Default)]
struct Wanted<'screen> {
    items: Vec<&'screen str>,
    values: BTreeSet<String>,
}

impl<'screen> Wanted<'screen> {
    fn reference(&mut self, reference: &str) {
        let head = head(reference);
        if !self.items.contains(&head) {
            self.values.insert(head.to_owned());
        }
    }

    fn text(&mut self, text: &Text) {
        match text {
            Text::Plain(_) => {}
            Text::Value(name) => self.reference(name),
            Text::Keyed { with, .. } => {
                for inner in with.values() {
                    self.text(inner);
                }
            }
        }
    }

    fn section(&mut self, section: &'screen Section) {
        if let Some(title) = &section.title {
            self.text(title);
        }
        for part in &section.children {
            self.part(part);
        }
    }

    fn part(&mut self, part: &'screen Part) {
        match &part.kind {
            PartKind::Panel(inner) => self.section(inner),
            PartKind::Label { text, .. } | PartKind::Button { text, .. } => self.text(text),
            PartKind::Bar { fraction, .. } => {
                if let Fraction::Value(name) = fraction {
                    self.reference(name);
                }
            }
            PartKind::Swatch {
                block,
                count,
                selected,
            } => {
                if let Slot::Value(name) = block {
                    self.reference(name);
                }
                if let Some(Slot::Value(name)) = count {
                    self.reference(name);
                }
                if let Slot::Value(name) = selected {
                    self.reference(name);
                }
            }
            PartKind::Space(_) => {}
            PartKind::Each {
                list,
                item,
                children,
                empty,
            } => {
                self.reference(list);
                self.items.push(item);
                for part in children {
                    self.part(part);
                }
                self.items.pop();
                for part in empty {
                    self.part(part);
                }
            }
            PartKind::When { value, part, .. } => {
                self.reference(value);
                self.part(part);
            }
        }
    }
}

/// Where a drawn part was written: its place in the file, as `children[1].children[0]` (`empty[0]` for what a repeat
/// of nothing shows), and which item of each repeat around it it was made for, the outermost first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    pub path: String,
    pub rows: Vec<usize>,
}

/// The origin of every part of a filled screen, in the shape of its tree: what [`Screen::filled_traced`] says of the
/// parts that [`Screen::drawn`] turns into nodes, one for one, so that something drawn can be traced back to the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    pub origin: Origin,
    pub children: Vec<Trace>,
}

impl Trace {
    /// The part at a place in the drawn tree: the index of the child in each panel going down from the root, as
    /// [`crate::PartArea::path`] says. `None` if there is no such part.
    pub fn at(&self, path: &[usize]) -> Option<&Trace> {
        path.iter()
            .try_fold(self, |trace, index| trace.children.get(*index))
    }
}

/// Fills a written screen in.
struct Filling<'a> {
    values: &'a BTreeMap<String, Data>,
    /// The items of the repeats being filled in, the innermost last.
    items: Vec<(&'a str, &'a Data)>,
    /// The parts made so far.
    parts: usize,
    /// The written parts looked at and rows begun so far.
    steps: usize,
    /// The parts the screen was written with: room that rows of a repeat leave for what comes after them.
    reserved: usize,
    /// Where each part made came from, if that is being kept: the traces of the parts of each panel being filled in, the
    /// innermost last.
    frames: Option<Vec<Vec<Trace>>>,
    /// Which item of each repeat being filled in, the innermost last.
    rows: Vec<usize>,
}

const NOTHING: Data = Data::Nothing;

impl<'a> Filling<'a> {
    /// A part written at `path` has been made, with nothing inside it.
    fn note(&mut self, path: &str) {
        let rows = &self.rows;
        if let Some(frame) = self.frames.as_mut().and_then(|frames| frames.last_mut()) {
            frame.push(Trace {
                origin: Origin {
                    path: path.to_owned(),
                    rows: rows.clone(),
                },
                children: Vec::new(),
            });
        }
    }

    /// A panel begins: what is made until [`Self::close_panel`] is in it.
    fn open_panel(&mut self) {
        if let Some(frames) = &mut self.frames {
            frames.push(Vec::new());
        }
    }

    /// The panel written at `path` is made, with the parts made since it began.
    fn close_panel(&mut self, path: &str) {
        let Some(frames) = &mut self.frames else {
            return;
        };
        let children = frames.pop().unwrap_or_default();
        let rows = self.rows.clone();
        if let Some(frame) = frames.last_mut() {
            frame.push(Trace {
                origin: Origin {
                    path: path.to_owned(),
                    rows,
                },
                children,
            });
        }
    }

    /// How many traces the panel being filled has so far.
    fn traced(&self) -> usize {
        self.frames
            .as_ref()
            .and_then(|frames| frames.last())
            .map_or(0, Vec::len)
    }

    /// Forgets the traces of the panel being filled after the first `count`.
    fn forget_traces_after(&mut self, count: usize) {
        if let Some(frame) = self.frames.as_mut().and_then(|frames| frames.last_mut()) {
            frame.truncate(count);
        }
    }

    fn value(&self, path: &str, reference: &str) -> Result<&'a Data, ScreenError> {
        let mut names = reference.split('.');
        let head = names.next().unwrap_or_default();
        let mut found = self
            .items
            .iter()
            .rev()
            .find(|(name, _)| *name == head)
            .map(|(_, item)| *item)
            .or_else(|| self.values.get(head))
            .ok_or_else(|| fault(path, Fault::NoValue(head.to_owned())))?;
        for field in names {
            found = match found {
                // what is none has no fields to miss
                Data::Nothing => return Ok(&NOTHING),
                Data::Map(entries) => entries.iter().find(|(key, _)| key == field).map(|(_, v)| v),
                _ => None,
            }
            .ok_or_else(|| fault(path, Fault::NoField(reference.to_owned())))?;
        }
        Ok(found)
    }

    fn truth(&self, path: &str, reference: &str) -> Result<bool, ScreenError> {
        match self.value(path, reference)? {
            Data::Truth(truth) => Ok(*truth),
            Data::Nothing => Ok(false),
            _ => Err(fault(path, Fault::NotATruth(reference.to_owned()))),
        }
    }

    fn text(&self, path: &str, text: &Text) -> Result<Text, ScreenError> {
        Ok(match text {
            Text::Plain(_) => text.clone(),
            Text::Value(reference) => {
                let shown = match self.value(path, reference)? {
                    Data::Nothing => String::new(),
                    Data::Text(text) => text.clone(),
                    Data::Integer(number) => number.to_string(),
                    // (the form of `{:?}` keeps the `.0` of a whole number with a fraction)
                    Data::Float(number) => format!("{number:?}"),
                    Data::Truth(true) => "True".to_owned(),
                    Data::Truth(false) => "False".to_owned(),
                    data => {
                        return keyed_text(data)
                            .filter(|text| check_text(path, text).is_ok())
                            .ok_or_else(|| fault(path, Fault::NotShowable(reference.clone())));
                    }
                };
                if shown.chars().count() > MAXIMUM_TEXT_CHARACTERS {
                    return Err(fault(path, Fault::ValueTooLong(reference.clone())));
                }
                Text::Plain(shown)
            }
            Text::Keyed {
                key,
                fallback,
                with,
            } => Text::Keyed {
                key: key.clone(),
                fallback: fallback.clone(),
                with: with
                    .iter()
                    .map(|(name, inner)| {
                        let filled = self.text(path, inner)?;
                        if matches!(filled, Text::Keyed { .. }) {
                            return Err(fault(path, Fault::KeyedInKeyed));
                        }
                        Ok((name.clone(), filled))
                    })
                    .collect::<Result<_, ScreenError>>()?,
            },
        })
    }

    fn section(
        &mut self,
        path: &str,
        section: &'a Section,
        repeated: bool,
    ) -> Result<Section, ScreenError> {
        let title = section
            .title
            .as_ref()
            .map(|title| self.text(&under(path, "title"), title))
            .transpose()?;
        let mut children = Vec::new();
        self.parts_of(path, "children", &section.children, repeated, &mut children)?;
        Ok(Section {
            title,
            direction: section.direction,
            style: section.style.clone(),
            children,
        })
    }

    fn parts_of(
        &mut self,
        path: &str,
        list: &str,
        parts: &'a [Part],
        repeated: bool,
        made: &mut Vec<Part>,
    ) -> Result<(), ScreenError> {
        for (index, part) in parts.iter().enumerate() {
            let path = under(path, &format!("{list}[{index}]"));
            self.part(&path, part, repeated, made)?;
        }
        Ok(())
    }

    /// Adds what one written part comes to: nothing, itself filled in, or the rows of a repeat.
    fn part(
        &mut self,
        path: &str,
        part: &'a Part,
        repeated: bool,
        made: &mut Vec<Part>,
    ) -> Result<(), ScreenError> {
        self.steps += 1;
        let kind = match &part.kind {
            PartKind::When {
                value,
                wanted,
                part: inner,
            } => {
                let key = if *wanted { "if" } else { "unless" };
                if self.truth(&under(path, key), value)? == *wanted {
                    self.part(path, inner, repeated, made)?;
                }
                return Ok(());
            }
            PartKind::Each {
                list,
                item,
                children,
                empty,
            } => {
                let items: &'a [Data] = match self.value(&under(path, "list"), list)? {
                    Data::List(items) => items,
                    Data::Nothing => &[],
                    _ => return Err(fault(&under(path, "list"), Fault::NotAList(list.clone()))),
                };
                if items.is_empty() {
                    return self.parts_of(path, "empty", empty, repeated, made);
                }
                for (index, data) in items.iter().enumerate() {
                    if self.steps >= MAXIMUM_FILLING_STEPS {
                        self.parts += 1;
                        made.push(rows_left_out(items.len() - index));
                        self.note(path);
                        break;
                    }
                    self.steps += 1;
                    let before = self.parts;
                    let traced_before = self.traced();
                    let mut row = Vec::new();
                    self.items.push((item, data));
                    self.rows.push(index);
                    let filled = self.parts_of(path, "children", children, true, &mut row);
                    self.rows.pop();
                    self.items.pop();
                    filled?;
                    if self.parts + self.reserved >= MAXIMUM_NODES {
                        self.parts = before + 1;
                        self.forget_traces_after(traced_before);
                        made.push(rows_left_out(items.len() - index));
                        self.note(path);
                        break;
                    }
                    made.append(&mut row);
                }
                return Ok(());
            }
            PartKind::Panel(inner) => {
                self.parts += 1;
                self.open_panel();
                let section = self.section(path, inner, repeated)?;
                self.close_panel(path);
                made.push(Part {
                    name: part.name.clone().filter(|_| !repeated),
                    kind: PartKind::Panel(section),
                });
                return Ok(());
            }
            PartKind::Label { text, style } => PartKind::Label {
                text: self.text(&under(path, "text"), text)?,
                style: style.clone(),
            },
            PartKind::Button { text, action } => PartKind::Button {
                text: self.text(&under(path, "text"), text)?,
                action: action.clone(),
            },
            PartKind::Bar {
                fraction: Fraction::Value(reference),
                width,
                style,
            } => {
                let number = match self.value(path, reference)? {
                    Data::Integer(number) => Some(*number as f64),
                    Data::Float(number) => Some(*number),
                    _ => None,
                };
                let permille = number
                    .filter(|number| (0.0..=1.0).contains(number))
                    .map(|number| (number * 1000.0).round() as u16)
                    .ok_or_else(|| fault(path, Fault::NotAFraction(reference.clone())))?;
                PartKind::Bar {
                    fraction: Fraction::Permille(permille),
                    width: *width,
                    style: style.clone(),
                }
            }
            PartKind::Swatch {
                block,
                count,
                selected,
            } => PartKind::Swatch {
                block: Slot::Given(match block {
                    Slot::Given(block) => block.clone(),
                    Slot::Value(reference) => {
                        let path = under(path, "block");
                        let found = match self.value(&path, reference)? {
                            Data::Text(text) => text.parse().ok(),
                            _ => None,
                        };
                        found.ok_or_else(|| fault(&path, Fault::NotABlock(reference.clone())))?
                    }
                }),
                count: match count {
                    None => None,
                    Some(Slot::Given(count)) => Some(Slot::Given(*count)),
                    Some(Slot::Value(reference)) => {
                        let path = under(path, "count");
                        match self.value(&path, reference)? {
                            Data::Nothing => None,
                            Data::Integer(count) if *count >= 0 => {
                                Some(Slot::Given(u32::try_from(*count).unwrap_or(u32::MAX)))
                            }
                            _ => return Err(fault(&path, Fault::NotACount(reference.clone()))),
                        }
                    }
                },
                selected: Slot::Given(match selected {
                    Slot::Given(selected) => *selected,
                    Slot::Value(reference) => self.truth(&under(path, "selected"), reference)?,
                }),
            },
            kind @ (PartKind::Bar { .. } | PartKind::Space(_)) => kind.clone(),
        };
        self.parts += 1;
        made.push(Part {
            name: part.name.clone().filter(|_| !repeated),
            kind,
        });
        self.note(path);
        Ok(())
    }
}

/// The line that stands for the rows of a repeat that do not fit.
fn rows_left_out(count: usize) -> Part {
    PartKind::Label {
        text: Text::Keyed {
            key: "engine:rows_left_out"
                .parse()
                .expect("constant identifier is valid"),
            fallback: "and {count} more".to_owned(),
            with: BTreeMap::from([("count".to_owned(), Text::Plain(count.to_string()))]),
        },
        style: Style::Muted,
    }
    .into()
}

impl Screen {
    /// Whether the screen is within the limits and its names are names.
    pub fn check(&self) -> Result<(), ScreenError> {
        let mut checking = Checking::default();
        if let Some(name) = &self.name {
            checking.name("", name)?;
        }
        if let Some(value) = &self.shown_if {
            check_reference("if", value)?;
        }
        if let Some(value) = &self.shown_unless {
            check_reference("unless", value)?;
        }
        checking.section("", &self.root, 1, false)
    }

    /// The names of the values the screen asks for (of `ship.name`, `ship`).
    pub fn wanted_values(&self) -> BTreeSet<String> {
        let mut wanted = Wanted::default();
        for value in self.shown_if.iter().chain(&self.shown_unless) {
            wanted.reference(value);
        }
        wanted.section(&self.root);
        wanted.values
    }

    /// The screen with everything it asks for put in: values, the rows of its repeats and the parts whose conditions
    /// hold. One whose own condition does not hold is filled with nothing. The screen must have passed
    /// [`Screen::check`].
    pub fn filled(&self, values: &BTreeMap<String, Data>) -> Result<Screen, ScreenError> {
        self.fill(values, false).map(|(screen, _)| screen)
    }

    /// [`Screen::filled`], and where each part of what it made was written: the screen the same, and a [`Trace`] of the
    /// same shape. For a tool that says what a drawn thing is made of; a window that only draws has no need of it.
    pub fn filled_traced(
        &self,
        values: &BTreeMap<String, Data>,
    ) -> Result<(Screen, Trace), ScreenError> {
        self.fill(values, true)
    }

    fn fill(
        &self,
        values: &BTreeMap<String, Data>,
        tracing: bool,
    ) -> Result<(Screen, Trace), ScreenError> {
        let mut reserved = 0;
        each_part(&self.root, &mut |part| {
            if !matches!(part.kind, PartKind::When { .. }) {
                reserved += 1;
            }
        });
        let mut filling = Filling {
            values,
            items: Vec::new(),
            parts: 0,
            steps: 0,
            reserved,
            frames: tracing.then(|| vec![Vec::new()]),
            rows: Vec::new(),
        };
        let shown = match &self.shown_if {
            Some(value) => filling.truth("if", value)?,
            None => true,
        } && match &self.shown_unless {
            Some(value) => !filling.truth("unless", value)?,
            None => true,
        };
        let root = if shown {
            filling.section("", &self.root, false)?
        } else {
            Section {
                direction: self.root.direction,
                style: self.root.style.clone(),
                ..Section::default()
            }
        };
        let trace = Trace {
            origin: Origin::default(),
            children: filling
                .frames
                .and_then(|mut frames| frames.pop())
                .unwrap_or_default(),
        };
        let screen = Screen {
            name: self.name.clone(),
            place: self.place,
            takes_input: self.takes_input && shown,
            shown_if: None,
            shown_unless: None,
            root,
        };
        Ok((screen, trace))
    }

    /// The screen with the fallback of every keyed text that `translations` has a word for replaced by it. What a
    /// translation does not cover stays as it was written.
    pub fn translated(&self, translations: &BTreeMap<NamespacedId, String>) -> Screen {
        fn text(it: &mut Text, translations: &BTreeMap<NamespacedId, String>) {
            if let Text::Keyed { key, fallback, .. } = it
                && let Some(word) = translations.get(key)
            {
                fallback.clone_from(word);
            }
        }
        fn section(it: &mut Section, translations: &BTreeMap<NamespacedId, String>) {
            if let Some(title) = &mut it.title {
                text(title, translations);
            }
            for part in &mut it.children {
                match &mut part.kind {
                    PartKind::Panel(inner) => section(inner, translations),
                    PartKind::Label { text: words, .. } | PartKind::Button { text: words, .. } => {
                        text(words, translations);
                    }
                    _ => {}
                }
            }
        }
        let mut screen = self.clone();
        section(&mut screen.root, translations);
        screen
    }

    /// Whether there is nothing of it to show: no title and no part.
    pub fn is_empty(&self) -> bool {
        self.root.title.is_none() && self.root.children.is_empty()
    }

    /// What its buttons ask for, in the order they are met going down the tree: the order the keyboard walks them and the
    /// numbers pick them.
    pub fn actions(&self) -> Vec<&str> {
        let mut found = Vec::new();
        each_part(&self.root, &mut |part| {
            if let PartKind::Button { action, .. } = &part.kind {
                found.push(action.as_str());
            }
        });
        found
    }

    /// The text shown on the button that asks for `action`.
    pub fn button_text(&self, action: &str) -> Option<String> {
        let mut found = None;
        each_part(&self.root, &mut |part| {
            if let PartKind::Button { text, action: its } = &part.kind
                && its == action
            {
                found = Some(text.shown());
            }
        });
        found
    }

    /// Whether it takes the player's input: it has a button, or says it does.
    pub fn wants_input(&self) -> bool {
        self.takes_input || !self.actions().is_empty()
    }

    /// The screen as a client lays it out. `block_color` says what colour a block is drawn in, and `button` what identifier
    /// the button that asks for something has: a client that keeps one identifier for one action keeps the keyboard's place
    /// when a screen changes.
    pub fn drawn(
        &self,
        styles: &Styles,
        block_color: &dyn Fn(&NamespacedId) -> Color,
        button: &mut dyn FnMut(&str) -> u32,
    ) -> Ui {
        fn panel(
            section: &Section,
            styles: &Styles,
            button: &mut dyn FnMut(&str) -> u32,
            block_color: &dyn Fn(&NamespacedId) -> Color,
        ) -> Panel {
            let children = section
                .children
                .iter()
                // (a repeat or a condition that was not filled in has nothing to show)
                .filter(|part| !matches!(part.kind, PartKind::Each { .. } | PartKind::When { .. }))
                .map(|part| match &part.kind {
                    PartKind::Panel(inner) => {
                        Node::Panel(panel(inner, styles, button, block_color))
                    }
                    PartKind::Label { text, style } => Node::Label {
                        text: text.shown(),
                        color: styles.look(style).text,
                    },
                    PartKind::Button { text, action } => Node::Button {
                        id: button(action),
                        text: text.shown(),
                    },
                    PartKind::Bar {
                        fraction,
                        width,
                        style,
                    } => Node::Bar {
                        permille: match fraction {
                            Fraction::Permille(permille) => *permille,
                            Fraction::Value(_) => 0,
                        },
                        cells: *width,
                        color: styles.look(style).text,
                    },
                    PartKind::Swatch {
                        block,
                        count,
                        selected,
                    } => Node::Swatch {
                        color: match block {
                            Slot::Given(block) => block_color(block),
                            Slot::Value(_) => Color::BLACK,
                        },
                        count: match count {
                            Some(Slot::Given(count)) => Some(*count),
                            _ => None,
                        },
                        selected: matches!(selected, Slot::Given(true)),
                    },
                    PartKind::Space(size) => Node::Space(*size),
                    PartKind::Each { .. } | PartKind::When { .. } => unreachable!("left out above"),
                })
                .collect();
            let look = styles.look(&section.style);
            Panel {
                title: section.title.as_ref().map(Text::shown),
                color: look.panel,
                title_color: look.title,
                border: look.border,
                direction: match section.direction {
                    Flow::Row => Direction::Row,
                    Flow::Column => Direction::Column,
                },
                children,
            }
        }
        Ui {
            modal: self.wants_input(),
            anchor: self.place.anchor(),
            root: panel(&self.root, styles, button, block_color),
        }
    }
}
