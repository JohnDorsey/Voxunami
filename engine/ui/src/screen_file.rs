//! A screen as a file of a game or a pack writes it: the screen, and what a file says beyond it
//! (`docs/specs/pack-screens-spec.md`, sections 3 and 5). A script's tree says none of this.

use std::collections::BTreeMap;

use namespaced_id::NamespacedId;

use crate::reader::{Data, ReadError};
use crate::screen::Screen;
use crate::styles::Styles;

/// A screen file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenFile {
    pub screen: Screen,
    /// Part of the head-up display (`"shown": "always"`): drawn whenever there is something of it to show, and never
    /// taking the player's input.
    pub shown_always: bool,
}

/// What the files of a game and its packs make of the interface: the screens by name and what the looks are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interface {
    pub screens: BTreeMap<NamespacedId, ScreenFile>,
    pub styles: Styles,
    /// By language, the translation of each key.
    pub languages: BTreeMap<String, BTreeMap<NamespacedId, String>>,
}

impl ScreenFile {
    /// Reads a screen file, and checks it.
    pub fn read(data: &Data) -> Result<Self, ReadError> {
        let wrong = |path: &str, problem: &str| {
            Err(ReadError {
                path: path.to_owned(),
                problem: problem.to_owned(),
            })
        };
        let mut data = data.clone();
        let mut shown_always = false;
        if let Data::Map(entries) = &mut data {
            for (_, value) in entries.iter().filter(|(key, _)| key == "shown") {
                match value {
                    Data::Text(when) if when == "always" => shown_always = true,
                    _ => return wrong("shown", "it can only say \"always\""),
                }
            }
            entries.retain(|(key, _)| key != "shown");
        }
        let screen = Screen::read(&data)?;
        if shown_always {
            if screen.wants_input() {
                return wrong(
                    "",
                    "a screen that is always shown takes no input, so it has no button and no takes_input",
                );
            }
            // (nothing is there to give it values)
            if let Some(given) = screen
                .wanted_values()
                .iter()
                .find(|name| !name.contains(':'))
            {
                return wrong(
                    "",
                    &format!(
                        "a screen that is always shown can only use live values, whose names have a namespace: not {given:?}"
                    ),
                );
            }
        }
        Ok(Self {
            screen,
            shown_always,
        })
    }
}
