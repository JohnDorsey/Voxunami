//! A screen as a file of a game or a pack writes it: the screen, and what a file says beyond it
//! (`docs/specs/pack-screens-spec.md`, sections 3 and 5). A script's tree says none of this.
//!
//! A file is for one of two. A **player's window** shows it: always (`"shown": "always"`), or when the player opens it (a
//! `key`, `.screen`, a button of another screen), and its buttons say what the window does (`command`, `open`, `close`).
//! Or a **script** shows it, and its buttons name actions the script wires up (`action`). What a window does is kept here
//! and never in the [`Screen`], so that nothing a server or a script sends can carry a command.

use std::collections::BTreeMap;

use namespaced_id::NamespacedId;

use crate::reader::{Data, ReadError};
use crate::screen::Screen;
use crate::styles::Styles;

/// The longest command a button may send, in letters.
pub const MAXIMUM_BUTTON_COMMAND: usize = 200;

/// The keys the engine itself takes: no screen may be opened by them.
pub const ENGINE_KEYS: [&str; 6] = ["KeyW", "KeyA", "KeyS", "KeyD", "KeyT", "KeyO"];

/// What a button of a player's screen has the window do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// Run this line as the player's typing, after showing it to them and being told to.
    Command(String),
    /// Show this screen instead.
    Open(NamespacedId),
    /// Put this one away.
    Close,
}

/// A screen file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenFile {
    pub screen: Screen,
    /// Part of the head-up display: drawn whenever there is something of it to show, and never taking the player's
    /// input.
    pub shown_always: bool,
    /// The key the player opens and closes it with, as `KeyJ`.
    pub key: Option<String>,
    /// What the window does for each of its buttons, by the action the [`Screen`] calls the button.
    pub does: BTreeMap<String, Does>,
}

/// What the files of a game and its packs make of the interface: the screens by name and what the looks are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interface {
    pub screens: BTreeMap<NamespacedId, ScreenFile>,
    pub styles: Styles,
    /// By language, the translation of each key.
    pub languages: BTreeMap<String, BTreeMap<NamespacedId, String>>,
}

fn wrong<T>(path: &str, problem: impl Into<String>) -> Result<T, ReadError> {
    Err(ReadError {
        path: path.to_owned(),
        problem: problem.into(),
    })
}

/// Whether a text names a key a screen may be opened with: a letter, a digit or a function key.
fn is_key(name: &str) -> bool {
    let letter = name.strip_prefix("Key").is_some_and(|letter| {
        letter.len() == 1 && letter.bytes().all(|byte| byte.is_ascii_uppercase())
    });
    let digit = name
        .strip_prefix("Digit")
        .is_some_and(|digit| digit.len() == 1 && digit.bytes().all(|byte| byte.is_ascii_digit()));
    let function = name
        .strip_prefix('F')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=12).contains(&number) && name == format!("F{number}"));
    letter || digit || function
}

/// A line a button may send: a command of the server's as typed, with nothing in it that runs anything else.
fn command(path: &str, line: &str) -> Result<Does, ReadError> {
    if !line.starts_with('/') {
        return wrong(path, "a button's command must be a line that starts with /");
    }
    if line.contains(['{', '}']) || line.chars().any(char::is_control) {
        return wrong(
            path,
            "a button's command must have no holes ({...}) and no line breaks, so that the player is shown exactly what is run",
        );
    }
    if !line.chars().all(|letter| (' '..='~').contains(&letter)) {
        return wrong(
            path,
            "a button's command must be plain ASCII, so that the player is shown exactly what is run",
        );
    }
    if line.chars().count() > MAXIMUM_BUTTON_COMMAND {
        return wrong(
            path,
            format!("a button's command must be at most {MAXIMUM_BUTTON_COMMAND} letters"),
        );
    }
    Ok(Does::Command(line.to_owned()))
}

/// Takes what the window does out of every button, leaving each an action of its own in its place.
fn take_what_buttons_do(
    path: &str,
    part: &mut Data,
    depth: usize,
    does: &mut BTreeMap<String, Does>,
) -> Result<(), ReadError> {
    // (deeper than any screen goes: the reader says so)
    if depth > 2 * crate::model::MAXIMUM_DEPTH {
        return Ok(());
    }
    let Data::Map(entries) = part else {
        return Ok(());
    };
    let is_button = entries
        .iter()
        .any(|(key, value)| key == "type" && *value == Data::Text("button".to_owned()));
    if is_button {
        let said: Vec<(String, Data)> = entries
            .iter()
            .filter(|(key, _)| ["command", "open", "close"].contains(&key.as_str()))
            .cloned()
            .collect();
        let Some((key, value)) = said.first() else {
            return Ok(());
        };
        if said.len() > 1 || entries.iter().any(|(key, _)| key == "action") {
            return wrong(
                path,
                "a button must have only one of these: action, command, open, close",
            );
        }
        let at = format!("{path}.{key}");
        let what = match (key.as_str(), value) {
            ("command", Data::Text(line)) => command(&at, line)?,
            ("command", _) => return wrong(&at, "must be a line that starts with /"),
            ("open", Data::Text(name)) => match name.parse() {
                Ok(name) => Does::Open(name),
                Err(_) => return wrong(&at, "must be the screen to open, as pack:name"),
            },
            ("open", _) => return wrong(&at, "must be the screen to open, as pack:name"),
            (_, Data::Truth(true)) => Does::Close,
            _ => return wrong(&at, "must say true"),
        };
        let action = format!("window_{}", does.len() + 1);
        entries.retain(|(other, _)| other != key);
        entries.push(("action".to_owned(), Data::Text(action.clone())));
        does.insert(action, what);
        return Ok(());
    }
    for (key, value) in entries {
        if (key == "children" || key == "empty")
            && let Data::List(parts) = value
        {
            for (index, part) in parts.iter_mut().enumerate() {
                let path = if path.is_empty() {
                    format!("{key}[{index}]")
                } else {
                    format!("{path}.{key}[{index}]")
                };
                take_what_buttons_do(&path, part, depth + 1, does)?;
            }
        }
    }
    Ok(())
}

impl ScreenFile {
    /// Reads a screen file, and checks it.
    pub fn read(data: &Data) -> Result<Self, ReadError> {
        let mut data = data.clone();
        let (mut shown_always, mut key) = (false, None);
        if let Data::Map(entries) = &mut data {
            for (name, value) in entries.iter() {
                match (name.as_str(), value) {
                    ("shown", Data::Text(when)) if when == "always" => shown_always = true,
                    ("shown", _) => return wrong("shown", "must say \"always\""),
                    ("key", Data::Text(name)) if is_key(name) => {
                        if ENGINE_KEYS.contains(&name.as_str()) {
                            return wrong(
                                "key",
                                format!("must not be {name}, which the engine uses"),
                            );
                        }
                        key = Some(name.clone());
                    }
                    ("key", _) => {
                        return wrong(
                            "key",
                            "must be a letter, digit or function key, as KeyJ, Digit5 or F6",
                        );
                    }
                    _ => {}
                }
            }
            entries.retain(|(name, _)| name != "shown" && name != "key");
        }
        let mut does = BTreeMap::new();
        take_what_buttons_do("", &mut data, 0, &mut does)?;
        let screen = Screen::read(&data)?;
        let for_a_script = screen
            .actions()
            .iter()
            .any(|action| !does.contains_key(*action));
        let for_a_window = shown_always || key.is_some() || !does.is_empty();
        if shown_always && (screen.wants_input() || key.is_some()) {
            return wrong(
                "",
                "a screen that is always shown takes no input, so it must have no button, no key and no takes_input",
            );
        }
        if for_a_script && for_a_window {
            return wrong(
                "",
                "a button's action is for a script to wire up, so such a screen must have no key and no command, open or close",
            );
        }
        if for_a_window
            && let Some(given) = screen
                .wanted_values()
                .iter()
                .find(|name| !name.contains(':'))
        {
            return wrong(
                "",
                format!(
                    "a screen that a player's window shows must use only live values, whose names have a namespace, not {given:?}"
                ),
            );
        }
        Ok(Self {
            screen,
            shown_always,
            key,
            does,
        })
    }

    /// Whether a player's window may show it: it asks for nothing that only a script can give.
    pub fn is_for_a_window(&self) -> bool {
        self.screen
            .actions()
            .iter()
            .all(|action| self.does.contains_key(*action))
            && self
                .screen
                .wanted_values()
                .iter()
                .all(|name| name.contains(':'))
    }
}
