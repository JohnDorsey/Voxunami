//! A screen as it is written: by a script, by a pack file later, and as the server sends it (`docs/specs/screens-spec.md`).
//! It names its looks, its blocks and what its buttons ask for, where an [`Ui`] has colours and numbers: the client turns a
//! screen into an [`Ui`] to lay it out ([`Screen::drawn`]).
//!
//! A screen that was written may ask for *values* (`{"value": "visits"}`), which whoever holds it fills in
//! ([`Screen::filled`]); only a filled screen is sent.

use std::collections::{BTreeMap, BTreeSet};

use namespaced_id::NamespacedId;

use crate::model::{
    Anchor, Color, Direction, MAXIMUM_BAR_CELLS, MAXIMUM_DEPTH, MAXIMUM_NODES, MAXIMUM_SPACE,
    MAXIMUM_TEXT_CHARACTERS, Node, Panel, Ui,
};

/// How many letters the name of a part, an action or a value may have.
pub const MAXIMUM_NAME: usize = 32;
/// How many things a keyed text may be given to put into itself.
pub const MAXIMUM_PARAMETERS: usize = 8;

/// A look, by name. What each is drawn with is the client's (and later a pack's) to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Default,
    Muted,
    Good,
    Warning,
    Bad,
}

impl Style {
    pub const ALL: [Self; 5] = [
        Self::Default,
        Self::Muted,
        Self::Good,
        Self::Warning,
        Self::Bad,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Muted => "muted",
            Self::Good => "good",
            Self::Warning => "warning",
            Self::Bad => "bad",
        }
    }

    /// The colour of a panel of this look.
    const fn panel(self) -> Color {
        match self {
            Self::Default => Color([20, 20, 30]),
            Self::Muted => Color([45, 45, 45]),
            Self::Good => Color([20, 60, 30]),
            Self::Warning => Color([75, 58, 10]),
            Self::Bad => Color([75, 22, 20]),
        }
    }

    /// The colour of a label, or of what fills a bar, of this look.
    const fn mark(self) -> Color {
        match self {
            Self::Default => Color::WHITE,
            Self::Muted => Color([170, 170, 170]),
            Self::Good => Color([120, 220, 120]),
            Self::Warning => Color([240, 200, 80]),
            Self::Bad => Color([240, 110, 100]),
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
        block: NamespacedId,
        count: Option<u32>,
        selected: bool,
    },
    /// Empty room, this many pixels along the way the section flows.
    Space(u16),
}

/// A whole screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub name: Option<String>,
    pub place: Place,
    /// Whether it asks for the player's input though it has no button.
    pub takes_input: bool,
    pub root: Section,
}

/// What may be put where a screen asks for a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Integer(i64),
    Float(f64),
    Truth(bool),
}

impl Value {
    /// The value as a script would print it.
    fn shown(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Integer(number) => number.to_string(),
            // (the form of `{:?}` keeps the `.0` of a whole number with a fraction)
            Self::Float(number) => format!("{number:?}"),
            Self::Truth(true) => "True".to_owned(),
            Self::Truth(false) => "False".to_owned(),
        }
    }

    fn permille(&self) -> Option<u16> {
        let fraction = match self {
            Self::Integer(number) => *number as f64,
            Self::Float(number) => *number,
            Self::Text(_) | Self::Truth(_) => return None,
        };
        (0.0..=1.0)
            .contains(&fraction)
            .then(|| (fraction * 1000.0).round() as u16)
    }
}

/// Why a screen is refused. Each is said with where, by [`ScreenError`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    #[error("panels are nested too deeply: at most {MAXIMUM_DEPTH}")]
    TooDeep,
    #[error("there are too many parts: at most {MAXIMUM_NODES}")]
    TooManyParts,
    #[error("a piece of text is longer than {MAXIMUM_TEXT_CHARACTERS} letters")]
    TextTooLong,
    #[error("a name is 1 to {MAXIMUM_NAME} letters, digits and _: not {0:?}")]
    BadName(String),
    #[error("two parts are named {0:?}")]
    NameTwice(String),
    #[error("two buttons ask for {0:?}")]
    ActionTwice(String),
    #[error("a bar is more than full")]
    BarOverfull,
    #[error("a bar is at most {MAXIMUM_BAR_CELLS} letters wide")]
    BarTooWide,
    #[error("a space is at most {MAXIMUM_SPACE}")]
    SpaceTooBig,
    #[error("a text is given at most {MAXIMUM_PARAMETERS} things to put into it")]
    TooManyParameters,
    #[error("a thing put into a text is a text or a value, not another keyed text")]
    KeyedInKeyed,
    #[error("there is no value {0:?}")]
    NoValue(String),
    #[error("the value {0:?} is longer than {MAXIMUM_TEXT_CHARACTERS} letters")]
    ValueTooLong(String),
    #[error("the value {0:?} fills a bar, so it is a number from 0 to 1")]
    NotAFraction(String),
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

fn check_text(path: &str, text: &Text) -> Result<(), ScreenError> {
    let too_long = |text: &str| text.chars().count() > MAXIMUM_TEXT_CHARACTERS;
    match text {
        Text::Plain(text) if too_long(text) => Err(fault(path, Fault::TextTooLong)),
        Text::Plain(_) => Ok(()),
        Text::Value(name) => check_name(path, name),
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

    fn section(&mut self, path: &str, section: &Section, depth: usize) -> Result<(), ScreenError> {
        if depth > MAXIMUM_DEPTH {
            return Err(fault(path, Fault::TooDeep));
        }
        if let Some(title) = &section.title {
            check_text(&under(path, "title"), title)?;
        }
        for (index, part) in section.children.iter().enumerate() {
            let path = under(path, &format!("children[{index}]"));
            self.parts += 1;
            if self.parts > MAXIMUM_NODES {
                return Err(fault(&path, Fault::TooManyParts));
            }
            if let Some(name) = &part.name {
                self.name(&path, name)?;
            }
            match &part.kind {
                PartKind::Panel(inner) => self.section(&path, inner, depth + 1)?,
                PartKind::Label { text, .. } => check_text(&under(&path, "text"), text)?,
                PartKind::Button { text, action } => {
                    check_text(&under(&path, "text"), text)?;
                    check_name(&under(&path, "action"), action)?;
                    if !self.actions.insert(action.clone()) {
                        return Err(fault(&path, Fault::ActionTwice(action.clone())));
                    }
                }
                PartKind::Bar {
                    fraction, width, ..
                } => {
                    match fraction {
                        Fraction::Permille(permille) if *permille > 1000 => {
                            return Err(fault(&path, Fault::BarOverfull));
                        }
                        Fraction::Permille(_) => {}
                        Fraction::Value(name) => check_name(&path, name)?,
                    }
                    if *width > MAXIMUM_BAR_CELLS {
                        return Err(fault(&path, Fault::BarTooWide));
                    }
                }
                PartKind::Swatch { .. } => {}
                PartKind::Space(size) => {
                    if *size > MAXIMUM_SPACE {
                        return Err(fault(&path, Fault::SpaceTooBig));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Calls `visit` with every section from this one down, itself first.
fn each_section<'screen>(section: &'screen Section, visit: &mut impl FnMut(&'screen Section)) {
    visit(section);
    for part in &section.children {
        if let PartKind::Panel(inner) = &part.kind {
            each_section(inner, visit);
        }
    }
}

fn fill_text(
    path: &str,
    text: &Text,
    values: &BTreeMap<String, Value>,
) -> Result<Text, ScreenError> {
    Ok(match text {
        Text::Plain(_) => text.clone(),
        Text::Value(name) => {
            let value = values
                .get(name)
                .ok_or_else(|| fault(path, Fault::NoValue(name.clone())))?;
            let shown = value.shown();
            if shown.chars().count() > MAXIMUM_TEXT_CHARACTERS {
                return Err(fault(path, Fault::ValueTooLong(name.clone())));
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
                .map(|(name, inner)| Ok((name.clone(), fill_text(path, inner, values)?)))
                .collect::<Result<_, ScreenError>>()?,
        },
    })
}

fn fill_section(
    path: &str,
    section: &Section,
    values: &BTreeMap<String, Value>,
) -> Result<Section, ScreenError> {
    let title = section
        .title
        .as_ref()
        .map(|title| fill_text(&under(path, "title"), title, values))
        .transpose()?;
    let children = section
        .children
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let path = under(path, &format!("children[{index}]"));
            let kind = match &part.kind {
                PartKind::Panel(inner) => PartKind::Panel(fill_section(&path, inner, values)?),
                PartKind::Label { text, style } => PartKind::Label {
                    text: fill_text(&under(&path, "text"), text, values)?,
                    style: *style,
                },
                PartKind::Button { text, action } => PartKind::Button {
                    text: fill_text(&under(&path, "text"), text, values)?,
                    action: action.clone(),
                },
                PartKind::Bar {
                    fraction: Fraction::Value(name),
                    width,
                    style,
                } => {
                    let value = values
                        .get(name)
                        .ok_or_else(|| fault(&path, Fault::NoValue(name.clone())))?;
                    let permille = value
                        .permille()
                        .ok_or_else(|| fault(&path, Fault::NotAFraction(name.clone())))?;
                    PartKind::Bar {
                        fraction: Fraction::Permille(permille),
                        width: *width,
                        style: *style,
                    }
                }
                other => other.clone(),
            };
            Ok(Part {
                name: part.name.clone(),
                kind,
            })
        })
        .collect::<Result<Vec<_>, ScreenError>>()?;
    Ok(Section {
        title,
        direction: section.direction,
        style: section.style,
        children,
    })
}

impl Screen {
    /// Whether the screen is within the limits and its names are names.
    pub fn check(&self) -> Result<(), ScreenError> {
        let mut checking = Checking::default();
        if let Some(name) = &self.name {
            checking.name("", name)?;
        }
        checking.section("", &self.root, 1)
    }

    /// The names of the values the screen asks for.
    pub fn wanted_values(&self) -> BTreeSet<String> {
        fn of_text(text: &Text, wanted: &mut BTreeSet<String>) {
            match text {
                Text::Plain(_) => {}
                Text::Value(name) => {
                    wanted.insert(name.clone());
                }
                Text::Keyed { with, .. } => {
                    for inner in with.values() {
                        of_text(inner, wanted);
                    }
                }
            }
        }
        let mut wanted = BTreeSet::new();
        each_section(&self.root, &mut |section| {
            if let Some(title) = &section.title {
                of_text(title, &mut wanted);
            }
            for part in &section.children {
                match &part.kind {
                    PartKind::Label { text, .. } | PartKind::Button { text, .. } => {
                        of_text(text, &mut wanted);
                    }
                    PartKind::Bar {
                        fraction: Fraction::Value(name),
                        ..
                    } => {
                        wanted.insert(name.clone());
                    }
                    _ => {}
                }
            }
        });
        wanted
    }

    /// The screen with every value it asks for put in. The screen must have passed [`Screen::check`].
    pub fn filled(&self, values: &BTreeMap<String, Value>) -> Result<Screen, ScreenError> {
        Ok(Screen {
            name: self.name.clone(),
            place: self.place,
            takes_input: self.takes_input,
            root: fill_section("", &self.root, values)?,
        })
    }

    /// What its buttons ask for, in the order they are met going down the tree: the order the keyboard walks them and the
    /// numbers pick them.
    pub fn actions(&self) -> Vec<&str> {
        fn collect<'screen>(section: &'screen Section, found: &mut Vec<&'screen str>) {
            for part in &section.children {
                match &part.kind {
                    PartKind::Panel(inner) => collect(inner, found),
                    PartKind::Button { action, .. } => found.push(action),
                    _ => {}
                }
            }
        }
        let mut found = Vec::new();
        collect(&self.root, &mut found);
        found
    }

    /// The text shown on the button that asks for `action`.
    pub fn button_text(&self, action: &str) -> Option<String> {
        let mut found = None;
        each_section(&self.root, &mut |section| {
            for part in &section.children {
                if let PartKind::Button { text, action: its } = &part.kind
                    && its == action
                {
                    found = Some(text.shown());
                }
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
        block_color: &dyn Fn(&NamespacedId) -> Color,
        button: &mut dyn FnMut(&str) -> u32,
    ) -> Ui {
        fn panel(
            section: &Section,
            button: &mut dyn FnMut(&str) -> u32,
            block_color: &dyn Fn(&NamespacedId) -> Color,
        ) -> Panel {
            let children = section
                .children
                .iter()
                .map(|part| match &part.kind {
                    PartKind::Panel(inner) => Node::Panel(panel(inner, button, block_color)),
                    PartKind::Label { text, style } => Node::Label {
                        text: text.shown(),
                        color: style.mark(),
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
                        color: style.mark(),
                    },
                    PartKind::Swatch {
                        block,
                        count,
                        selected,
                    } => Node::Swatch {
                        color: block_color(block),
                        count: *count,
                        selected: *selected,
                    },
                    PartKind::Space(size) => Node::Space(*size),
                })
                .collect();
            Panel {
                title: section.title.as_ref().map(Text::shown),
                color: section.style.panel(),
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
            root: panel(&self.root, button, block_color),
        }
    }
}
