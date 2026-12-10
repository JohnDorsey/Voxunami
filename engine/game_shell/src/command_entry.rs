//! What a player types into: a line, opened with `/` (a command for the server), `.` (one for the window, see
//! [`crate::client_commands`]) or `T` (chat), sent with Enter and dropped with Escape; or, as soon as what is typed starts
//! with `>`, the script box, where code of many lines is written as in a text editor ([`ui::TextEditor`]). It holds the
//! text and says what a key does to it; the window decides when keys go to it, and does what [`CommandEntry::press`]
//! asks of it (running, the clipboard). What a line is, once it is sent, is decided by its first character alone
//! ([`classify`]).

use line_language::{Segment, Sigil};
use protocol::{MAXIMUM_COMMAND_LENGTH, MAXIMUM_SCRIPT_LENGTH};
use ui::{Anchor, Color, EditorDrawing, EditorLook, Motion, TextEditor, Writing};
use winit::keyboard::{Key, KeyCode, NamedKey};

use crate::script_colors::script_colors;

/// What a line typed on the command line is, from its first character (after any blanks): `/` a command
/// for the server, `.` a command for the window, `>` code for the server's interpreter,
/// and anything else, even `{` or a lone `\`, chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'text> {
    Chat(&'text str),
    ServerCommand(&'text str),
    ClientCommand(&'text str),
    Script(&'text str),
}

/// Reads what a sent line is. (The text kept is the line without the blanks at its start.)
pub fn classify(line: &str) -> Line<'_> {
    let line = line.trim_start();
    match line.chars().next() {
        Some('/') => Line::ServerCommand(line),
        Some('.') => Line::ClientCommand(line),
        Some('>') => Line::Script(line),
        _ => Line::Chat(line),
    }
}

/// What a key press opens the command line with: `/`, `.` or `>` if the key types that (the last opens the script box),
/// nothing typed yet for `T` (which opens a line for chat), and no line for any other key, so a player who presses Enter
/// (as one does when a game starts, or to confirm) does not find every key typing into the title bar. Only a press the
/// player makes counts: not one the system repeats for a key held down, not one it makes up on gaining focus, and not one
/// of a key the window already knows is down.
pub fn opens_a_command(
    text: Option<&str>,
    repeated: bool,
    synthetic: bool,
    already_down: bool,
) -> Option<&'static str> {
    if repeated || synthetic || already_down {
        return None;
    }
    match text {
        Some("/") => Some("/"),
        Some(".") => Some("."),
        Some(">") => Some(">"),
        Some("t" | "T") => Some(""),
        _ => None,
    }
}

/// Where a key that is pressed goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyGoesTo {
    /// Into the line or the script being typed.
    Line,
    /// It opens a line, starting with this.
    Opens(&'static str),
    /// To the menu that has the player's input.
    Menu,
    /// To the game.
    Game,
}

/// While something is being typed every key is its own, so that no key of it presses a button. Else a key that opens the
/// chat or a command does so, with a menu open or not (`opens` is what [`opens_a_command`] says of it); any other key is
/// the menu's if `modal` (a menu has the player's input), and else the game's.
pub(crate) fn key_goes_to(typing: bool, modal: bool, opens: Option<&'static str>) -> KeyGoesTo {
    match opens {
        _ if typing => KeyGoesTo::Line,
        Some(first) => KeyGoesTo::Opens(first),
        None if modal => KeyGoesTo::Menu,
        None => KeyGoesTo::Game,
    }
}

/// Whether the mouse is the open script box's: all of it, unless a menu has the input too; then only where the box is, or
/// while a drag that began in it goes on.
pub(crate) fn script_box_has_the_pointer(modal: bool, over_the_box: bool, dragging: bool) -> bool {
    !modal || over_the_box || dragging
}

/// Which of the keys that change what others do are down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// What a key press asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Nothing: whatever the key did is done.
    Nothing,
    /// Run this line.
    Run(String),
    /// Put this on the clipboard.
    Copy(String),
    /// Give [`CommandEntry::paste`] what is on the clipboard.
    Paste,
    /// What was typed did not fit.
    DidNotFit,
}

/// The longest a script may be in the box: it is sent with its `>`.
const MAXIMUM_BOX_LENGTH: usize = MAXIMUM_SCRIPT_LENGTH - 1;
/// How many scripts that were run or put away can be had again.
const EARLIER_SCRIPTS: usize = 50;

#[derive(Debug, Default)]
enum Typing {
    #[default]
    Nothing,
    Line(String),
    Script(Box<TextEditor>),
}

/// Where the player is among the earlier scripts.
#[derive(Debug)]
struct Recall {
    index: usize,
    /// What was in the box when they started going back.
    unsent: String,
}

#[derive(Debug, Default)]
pub struct CommandEntry {
    typing: Typing,
    /// The scripts that were run or put away, the oldest first: nothing written is lost by closing the box.
    earlier: Vec<String>,
    recall: Option<Recall>,
}

/// Whether Enter on a script of one line should start a second line and not run it: the line is not whole (it opens a
/// block or a bracket), or there is nothing in it to run.
fn wants_more_lines(code: &str) -> bool {
    let start = code.trim_start();
    if start.is_empty() || start.starts_with('#') {
        return true;
    }
    // the window fills its holes in before the server reads the code: a number stands in for each here
    let Ok(line) = line_language::scan(Sigil::Code, code) else {
        return false;
    };
    let filled: String = line
        .layer
        .segments
        .iter()
        .map(|segment| match segment {
            Segment::Text(text) => text.as_str(),
            Segment::Hole(_) => "0",
        })
        .collect();
    script_host::needs_more_lines(&filled)
}

impl CommandEntry {
    pub fn is_active(&self) -> bool {
        !matches!(self.typing, Typing::Nothing)
    }

    /// The script box, if that is what is open.
    pub fn script(&self) -> Option<&TextEditor> {
        match &self.typing {
            Typing::Script(editor) => Some(editor),
            _ => None,
        }
    }

    pub fn script_mut(&mut self) -> Option<&mut TextEditor> {
        match &mut self.typing {
            Typing::Script(editor) => Some(editor),
            _ => None,
        }
    }

    /// Starts a line with `first` already typed (what opened it, or nothing).
    pub fn begin(&mut self, first: &str) {
        self.typing = Typing::Line(String::new());
        self.insert(first);
    }

    fn open_script(&mut self, code: &str) {
        let mut editor = TextEditor::new(Writing::Code, MAXIMUM_BOX_LENGTH);
        editor.set_text(code);
        self.typing = Typing::Script(Box::new(editor));
        self.recall = None;
    }

    /// Types text. In a line, control characters (the keys that edit rather than type) are ignored, and so is whatever
    /// would make it longer than a command may be; a line that comes to start with `>` becomes the script box. False if
    /// the script box had no room. Does nothing when nothing is being typed.
    pub fn insert(&mut self, text: &str) -> bool {
        match &mut self.typing {
            Typing::Nothing => true,
            Typing::Script(editor) => editor.insert(text),
            Typing::Line(line) => {
                for character in text.chars().filter(|character| !character.is_control()) {
                    if line.len() + character.len_utf8() > MAXIMUM_COMMAND_LENGTH {
                        break;
                    }
                    line.push(character);
                }
                if let Some(code) = line.trim_start().strip_prefix('>') {
                    let code = code.to_owned();
                    self.open_script(&code);
                }
                true
            }
        }
    }

    /// Puts what was on the clipboard in the script box. False if it does not fit, and then nothing of it goes in.
    pub fn paste(&mut self, text: &str) -> bool {
        self.script_mut().is_none_or(|editor| editor.paste(text))
    }

    /// Removes the last character of a line, or what Backspace removes in the script box; in an empty script box it takes
    /// the `>` back, which leaves an empty line.
    pub fn backspace(&mut self) {
        match &mut self.typing {
            Typing::Nothing => {}
            Typing::Line(line) => {
                line.pop();
            }
            Typing::Script(editor) if editor.is_empty() => {
                self.typing = Typing::Line(String::new());
            }
            Typing::Script(editor) => editor.backspace(),
        }
    }

    fn keep(&mut self, script: String) {
        if script.trim().is_empty() || self.earlier.last() == Some(&script) {
            return;
        }
        self.earlier.push(script);
        if self.earlier.len() > EARLIER_SCRIPTS {
            self.earlier.remove(0);
        }
    }

    /// Ends the typing and returns the line to run (a script with its `>`), unless nothing but blanks was typed.
    pub fn submit(&mut self) -> Option<String> {
        self.recall = None;
        match std::mem::take(&mut self.typing) {
            Typing::Nothing => None,
            Typing::Line(line) => (!line.trim().is_empty()).then_some(line),
            Typing::Script(editor) => {
                let code = editor.text().to_owned();
                if code.trim().is_empty() {
                    return None;
                }
                self.keep(code.clone());
                Some(format!(">{code}"))
            }
        }
    }

    /// Throws the line away. A script is put with the earlier ones, where Ctrl and Up find it.
    pub fn cancel(&mut self) {
        self.recall = None;
        if let Typing::Script(editor) = std::mem::take(&mut self.typing) {
            self.keep(editor.text().to_owned());
        }
    }

    /// Puts the script run or put away before (or after) the one shown in the box.
    fn recall(&mut self, older: bool) {
        let Typing::Script(editor) = &mut self.typing else {
            return;
        };
        let (index, unsent) = match self.recall.take() {
            Some(Recall { index, unsent }) if older => (Some(index.saturating_sub(1)), unsent),
            Some(Recall { index, unsent }) => (
                (index + 1 < self.earlier.len()).then_some(index + 1),
                unsent,
            ),
            None if older && !self.earlier.is_empty() => {
                (Some(self.earlier.len() - 1), editor.text().to_owned())
            }
            None => return,
        };
        match index {
            Some(index) => {
                editor.set_text(&self.earlier[index]);
                self.recall = Some(Recall { index, unsent });
            }
            None => editor.set_text(&unsent),
        }
    }

    /// A key pressed while typing. `key` is what the key means with the player's keyboard, `code` where it is on it, and
    /// `text` what it types.
    pub fn press(
        &mut self,
        key: &Key,
        code: KeyCode,
        text: Option<&str>,
        modifiers: Modifiers,
    ) -> Typed {
        if self.script().is_some() {
            return self.press_in_script(key, code, text, modifiers);
        }
        match key {
            Key::Named(NamedKey::Escape) => self.cancel(),
            Key::Named(NamedKey::Enter) => {
                return self.submit().map_or(Typed::Nothing, Typed::Run);
            }
            Key::Named(NamedKey::Backspace) => self.backspace(),
            _ => {
                if let Some(text) = text {
                    self.insert(text);
                }
            }
        }
        Typed::Nothing
    }

    fn press_in_script(
        &mut self,
        key: &Key,
        code: KeyCode,
        text: Option<&str>,
        modifiers: Modifiers,
    ) -> Typed {
        // (Ctrl with Alt is how some keyboards type brackets and braces: that is typing, not a shortcut)
        let command = modifiers.control && !modifiers.alt;
        let shift = modifiers.shift;
        if let Key::Named(named) = key {
            match named {
                NamedKey::Escape => self.cancel(),
                NamedKey::Enter if command => {
                    return self.submit().map_or(Typed::Nothing, Typed::Run);
                }
                NamedKey::Enter => {
                    let editor = self.script().expect("the box is open");
                    let one_line = !editor.text().contains('\n');
                    if !modifiers.alt && one_line && !wants_more_lines(editor.text()) {
                        return self.submit().map_or(Typed::Nothing, Typed::Run);
                    }
                    return self.edit(TextEditor::new_line);
                }
                NamedKey::Backspace if command => {
                    if self.script().is_some_and(TextEditor::is_empty) {
                        self.backspace();
                    } else {
                        return self.change(TextEditor::backspace_word);
                    }
                }
                NamedKey::Backspace => self.backspace(),
                NamedKey::Delete if command => return self.change(TextEditor::delete_word),
                NamedKey::Delete => return self.change(TextEditor::delete),
                NamedKey::Tab if shift => return self.edit(TextEditor::back_tab),
                NamedKey::Tab => return self.edit(TextEditor::tab),
                NamedKey::ArrowUp if command => self.recall(true),
                NamedKey::ArrowDown if command => self.recall(false),
                _ => {
                    let motion = match named {
                        NamedKey::ArrowLeft if command => Motion::WordLeft,
                        NamedKey::ArrowLeft => Motion::Left,
                        NamedKey::ArrowRight if command => Motion::WordRight,
                        NamedKey::ArrowRight => Motion::Right,
                        NamedKey::ArrowUp => Motion::Up,
                        NamedKey::ArrowDown => Motion::Down,
                        NamedKey::Home if command => Motion::TextStart,
                        NamedKey::Home => Motion::RowStart,
                        NamedKey::End if command => Motion::TextEnd,
                        NamedKey::End => Motion::RowEnd,
                        NamedKey::PageUp => Motion::PageUp,
                        NamedKey::PageDown => Motion::PageDown,
                        // (the space bar and the like type)
                        _ => return self.type_in_script(command, text),
                    };
                    return self.change(|editor| editor.move_cursor(motion, shift));
                }
            }
            return Typed::Nothing;
        }
        if command {
            // (the letter the key means; where it means none of the Latin ones, the letter printed there on those keyboards)
            let letter = match key {
                Key::Character(letter) if letter.is_ascii() => letter.to_ascii_lowercase(),
                _ => match code {
                    KeyCode::KeyA => "a",
                    KeyCode::KeyC => "c",
                    KeyCode::KeyV => "v",
                    KeyCode::KeyX => "x",
                    KeyCode::KeyY => "y",
                    KeyCode::KeyZ => "z",
                    _ => "",
                }
                .to_owned(),
            };
            let editor = self.script_mut().expect("the box is open");
            match letter.as_str() {
                "a" => editor.select_all(),
                "c" => {
                    if let Some(selected) = editor.selected_text() {
                        return Typed::Copy(selected.to_owned());
                    }
                }
                "x" => {
                    if let Some(cut) = editor.cut() {
                        return Typed::Copy(cut);
                    }
                }
                "v" => return Typed::Paste,
                "z" if shift => {
                    editor.redo();
                }
                "z" => {
                    editor.undo();
                }
                "y" => {
                    editor.redo();
                }
                _ => {}
            }
            return Typed::Nothing;
        }
        self.type_in_script(command, text)
    }

    fn type_in_script(&mut self, command: bool, text: Option<&str>) -> Typed {
        match text {
            Some(text) if !command && !self.insert(text) => Typed::DidNotFit,
            _ => Typed::Nothing,
        }
    }

    /// A change of the script box that cannot fail for want of room.
    fn change(&mut self, change: impl FnOnce(&mut TextEditor)) -> Typed {
        if let Some(editor) = self.script_mut() {
            change(editor);
        }
        Typed::Nothing
    }

    /// A change that can.
    fn edit(&mut self, change: impl FnOnce(&mut TextEditor) -> bool) -> Typed {
        if self.script_mut().is_none_or(change) {
            Typed::Nothing
        } else {
            Typed::DidNotFit
        }
    }

    /// What to show while typing a line: the line, and a mark for where the next character goes. The script box is drawn
    /// by [`draw_script_box`].
    pub fn display(&self) -> Option<String> {
        match &self.typing {
            Typing::Line(line) => Some(format!("> {line}_")),
            _ => None,
        }
    }
}

/// The script box on a picture of `size` pixels: at the bottom left, where a line of chat is typed.
pub fn draw_script_box(editor: &mut TextEditor, size: (u32, u32)) -> EditorDrawing {
    let (line, column) = editor.position();
    let enter = if editor.text().contains('\n') {
        "Ctrl+Enter: run"
    } else {
        "Alt+Enter: more lines"
    };
    let footer = format!(
        "line {line}, column {column}  {}/{} bytes  {enter}",
        editor.text().len(),
        editor.maximum_bytes()
    );
    let colors = script_colors(editor.text());
    let look = EditorLook {
        title: Some("script   Esc: close   Ctrl+Up: earlier scripts"),
        footer: Some(&footer),
        line_numbers: true,
        background: Color([12, 12, 18]),
        columns: 72,
        colors: &colors,
        fewest_rows: 3,
        most_rows: 18,
    };
    ui::draw_editor(
        editor,
        &look,
        Anchor::BottomLeft,
        (size.0 as i32, size.1 as i32),
        ui::scale_for_height(size.1),
    )
}

#[cfg(test)]
mod tests;
