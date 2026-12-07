//! The clipboard, for what is cut, copied and pasted in the script box: the system's, or where it cannot be had (no
//! display to ask) one of the window's own, so that cut and paste still work within the game.

#[derive(Default)]
pub struct Clipboard {
    system: Option<arboard::Clipboard>,
    own: String,
}

impl Clipboard {
    pub fn new() -> Self {
        Self {
            system: arboard::Clipboard::new().ok(),
            own: String::new(),
        }
    }

    /// Puts `text` on it. The error is why other programs will not see it.
    pub fn set(&mut self, text: &str) -> Result<(), String> {
        text.clone_into(&mut self.own);
        match &mut self.system {
            Some(system) => system.set_text(text).map_err(|error| error.to_string()),
            None => Ok(()),
        }
    }

    /// The text on it, if there is any.
    pub fn get(&mut self) -> Option<String> {
        match &mut self.system {
            Some(system) => system.get_text().ok(),
            None => Some(self.own.clone()),
        }
    }
}
