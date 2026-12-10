//! Looks by name. The engine has five; files of a game or a pack change them and add their own
//! (`docs/specs/pack-screens-spec.md`, section 3). Only the drawing needs colours: a screen names its looks.

use std::collections::BTreeMap;

use namespaced_id::NamespacedId;

use crate::model::Color;
use crate::reader::{Data, ReadError};
use crate::screen::Style;

/// The colours a part of one look is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// A panel's own colour.
    pub panel: Color,
    /// Letters, and what fills a bar.
    pub text: Color,
    /// A panel's title.
    pub title: Color,
    /// The line around a panel.
    pub border: Color,
}

/// What a file says of one look: what it leaves out stays as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StyleChange {
    pub panel: Option<Color>,
    /// Letters, bars and titles.
    pub text: Option<Color>,
    pub border: Option<Color>,
}

/// What files say of looks, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Styles(BTreeMap<String, StyleChange>);

const DEFAULT: Look = Look {
    panel: Color([20, 20, 30]),
    text: Color::WHITE,
    title: Color::WHITE,
    border: Color::BORDER,
};

fn changed(look: &mut Look, change: Option<&StyleChange>) {
    let Some(change) = change else {
        return;
    };
    if let Some(panel) = change.panel {
        look.panel = panel;
    }
    if let Some(text) = change.text {
        look.text = text;
        look.title = text;
    }
    if let Some(border) = change.border {
        look.border = border;
    }
}

impl Styles {
    /// The colours of a look: the default's, then the engine's own for its five names, then what the files say. A name
    /// that nothing says anything of is drawn as the default.
    pub fn look(&self, style: &Style) -> Look {
        let mut look = DEFAULT;
        changed(&mut look, self.0.get(Style::Default.name()));
        let own = match style {
            Style::Default | Style::Named(_) => None,
            Style::Muted => Some(([45, 45, 45], [170, 170, 170])),
            Style::Good => Some(([20, 60, 30], [120, 220, 120])),
            Style::Warning => Some(([75, 58, 10], [240, 200, 80])),
            Style::Bad => Some(([75, 22, 20], [240, 110, 100])),
        };
        if let Some((panel, text)) = own {
            look.panel = Color(panel);
            look.text = Color(text);
        }
        if *style != Style::Default {
            changed(&mut look, self.0.get(style.name()));
        }
        look
    }

    /// Adds what a later file says: key by key, over what was said before.
    pub fn extend(&mut self, later: &Styles) {
        for (name, change) in &later.0 {
            let kept = self.0.entry(name.clone()).or_default();
            kept.panel = change.panel.or(kept.panel);
            kept.text = change.text.or(kept.text);
            kept.border = change.border.or(kept.border);
        }
    }

    /// The names that have something said of them, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// What is said of each, in order of name.
    pub fn changes(&self) -> impl Iterator<Item = (&str, &StyleChange)> {
        self.0.iter().map(|(name, change)| (name.as_str(), change))
    }

    /// Says something of one look, over what was said of it before.
    pub fn say(&mut self, name: &str, change: StyleChange) {
        self.extend(&Styles(BTreeMap::from([(name.to_owned(), change)])));
    }

    /// Reads a file of looks: `{"pack:slot": {"panel": [15, 15, 20], "text": [255, 255, 255]}}`.
    pub fn read(data: &Data) -> Result<Self, ReadError> {
        let wrong = |path: String, problem: String| Err(ReadError { path, problem });
        let Data::Map(entries) = data else {
            return wrong(
                String::new(),
                format!("must be a dictionary of looks by name, not {}", data.kind()),
            );
        };
        let mut styles = Styles::default();
        for (name, look) in entries {
            let engines = Style::ALL.iter().any(|style| style.name() == name);
            if !engines && name.parse::<NamespacedId>().is_err() {
                return wrong(
                    name.clone(),
                    "a look must be one of default, muted, good, warning, bad, or have a name like pack:name".to_owned(),
                );
            }
            let Data::Map(keys) = look else {
                return wrong(
                    name.clone(),
                    format!("must be a dictionary, not {}", look.kind()),
                );
            };
            let mut change = StyleChange::default();
            for (key, value) in keys {
                let slot = match key.as_str() {
                    "panel" => &mut change.panel,
                    "text" => &mut change.text,
                    "border" => &mut change.border,
                    _ => {
                        return wrong(
                            name.clone(),
                            format!(
                                "a look must have only these keys: panel, text, border (not {key:?})"
                            ),
                        );
                    }
                };
                let Some(color) = color(value) else {
                    return wrong(
                        format!("{name}.{key}"),
                        "a colour must be three whole numbers from 0 to 255, as [255, 200, 0]"
                            .to_owned(),
                    );
                };
                *slot = Some(color);
            }
            styles.say(name, change);
        }
        Ok(styles)
    }
}

fn color(data: &Data) -> Option<Color> {
    let Data::List(parts) = data else {
        return None;
    };
    let bytes: Vec<u8> = parts
        .iter()
        .map(|part| match part {
            Data::Integer(number) => u8::try_from(*number).ok(),
            _ => None,
        })
        .collect::<Option<_>>()?;
    <[u8; 3]>::try_from(bytes).ok().map(Color)
}
