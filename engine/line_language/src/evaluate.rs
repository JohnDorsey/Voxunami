//! Running the holes of a scanned line, innermost first and left to right, and building the call of the command they are in
//! (scripting-spec.md 4.4 and 4.5).
//!
//! This crate does not know what a command is. A [`Runner`] does: it is given a [`Call`] (a name and the words after it, each
//! word with the value of the hole if it is a hole) and runs it. The server's runner runs the server's commands, the window's
//! the window's.

use std::collections::BTreeMap;
use std::fmt;

use protocol::MAXIMUM_COMMAND_LENGTH;

use crate::scan::{Hole, Layer, Line, Segment, Sigil};
use crate::value::CommandValue;
use crate::window::Language;

/// The most bytes of text one hole may give.
pub const MAXIMUM_RESULT_LENGTH: usize = MAXIMUM_COMMAND_LENGTH;

/// The most bytes a line may be once its holes are filled in: no more than a command may be on the wire.
pub const MAXIMUM_LINE_LENGTH: usize = MAXIMUM_COMMAND_LENGTH;

/// Which hole: the number it has in the line and the character it opens at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoleName {
    pub number: usize,
    pub column: usize,
}

impl fmt::Display for HoleName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "hole {} (at character {})",
            self.number, self.column
        )
    }
}

/// One word after the name of a command, once its holes are filled in.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The word as text: typed text, and each hole's value written as Python's `str` writes it.
    pub text: String,
    /// Whether any part of the word is a hole.
    pub has_hole: bool,
    /// The value of the hole, when the word is that hole and nothing else. A command's argument of a kind takes this value as it
    /// is and refuses one of the wrong kind; nothing is converted by guessing.
    pub whole: Option<CommandValue>,
    /// The first hole in the word, for a message that has to say which hole gave a value that does not fit.
    pub first_hole: Option<HoleName>,
    /// How many bytes at the start of the text were typed, before anything a hole gave: all of it for a word with no hole.
    /// For a word that means something by how it begins (`player=`), so that nothing a hole gave can make it.
    pub typed_start: usize,
}

/// A command and its words, ready to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// Empty when the line holds no word at all.
    pub name: String,
    pub items: Vec<Item>,
}

/// Runs what the evaluation reaches. An error is the message to show; the evaluation names the hole it came from.
pub trait Runner {
    /// Runs a command of the language of `sigil` (`Server` or `Client`).
    fn command(&mut self, sigil: Sigil, call: &Call) -> Result<CommandValue, String>;

    /// Runs code, whose client holes are already filled in as Python literals.
    fn code(&mut self, code: &str) -> Result<CommandValue, String>;
}

/// Why a line did not run to its end.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// The hole that failed, or `None` when it was the line itself.
    pub hole: Option<HoleName>,
    pub message: String,
    /// How many holes had finished before this failure. What they did is not undone, and the message says so.
    pub holes_already_run: usize,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.hole {
            Some(hole) => write!(formatter, "{hole}: {}", self.message)?,
            None => formatter.write_str(&self.message)?,
        }
        match self.holes_already_run {
            0 => Ok(()),
            1 => formatter.write_str(" (1 hole before it already ran and is not undone)"),
            count => write!(
                formatter,
                " ({count} holes before it already ran and are not undone)"
            ),
        }
    }
}

impl std::error::Error for Failure {}

/// A command of the server that a line of the window has to have run before it can go on (see [`crate::WindowLine`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The hole whose command it is.
    pub hole: HoleName,
    /// The line to send the server, `/` and all.
    pub line: String,
}

/// What stops an evaluation on its way up: a failure already named, the message of a runner that the nearest hole above names,
/// or, in the window only, a command of the server that has to be run first.
pub(crate) enum Stop {
    Failed(Failure),
    Refused(String),
    Ask(Question),
}

/// Runs a scanned line. The value is that of the line's own command or code.
pub fn evaluate(line: &Line, runner: &mut dyn Runner) -> Result<CommandValue, Failure> {
    let mut evaluation = Evaluation {
        runner,
        holes_run: 0,
        window: None,
    };
    match evaluation.run_layer(line.sigil, &line.layer) {
        Ok(value) => Ok(value),
        Err(stop) => Err(evaluation.settle(stop)),
    }
}

pub(crate) struct Evaluation<'runner> {
    runner: &'runner mut dyn Runner,
    holes_run: usize,
    /// Present when it is the window that evaluates.
    pub(crate) window: Option<Window<'runner>>,
}

/// What the window's evaluation has besides: the text of the line, to cut the line of a question from, and what every hole
/// that has run gave, so that going on with a line that stopped runs nothing twice.
pub(crate) struct Window<'line> {
    pub(crate) text: &'line str,
    pub(crate) done: &'line mut BTreeMap<usize, CommandValue>,
}

/// The word being made.
#[derive(Default)]
struct ItemBuilder {
    text: String,
    typed_text: bool,
    typed_start: usize,
    holes: usize,
    first_value: Option<CommandValue>,
    first_hole: Option<HoleName>,
}

impl ItemBuilder {
    fn finish(self) -> Item {
        Item {
            has_hole: self.holes > 0,
            whole: if self.holes == 1 && !self.typed_text {
                self.first_value
            } else {
                None
            },
            first_hole: self.first_hole,
            typed_start: self.typed_start,
            text: self.text,
        }
    }
}

impl<'runner> Evaluation<'runner> {
    pub(crate) fn in_the_window(runner: &'runner mut dyn Runner, window: Window<'runner>) -> Self {
        Self {
            runner,
            holes_run: window.done.len(),
            window: Some(window),
        }
    }

    pub(crate) fn failure(&self, hole: Option<HoleName>, message: String) -> Failure {
        Failure {
            hole,
            message,
            holes_already_run: self.holes_run,
        }
    }

    /// A failure that reaches the top of the line: a message nobody named belongs to the line itself.
    pub(crate) fn settle(&self, stop: Stop) -> Failure {
        match stop {
            Stop::Failed(failure) => failure,
            Stop::Refused(message) => self.failure(None, message),
            Stop::Ask(_) => unreachable!("only the window asks, and it takes its questions itself"),
        }
    }

    pub(crate) fn run_layer(&mut self, sigil: Sigil, layer: &Layer) -> Result<CommandValue, Stop> {
        match sigil {
            Sigil::Code => {
                let code = self.code_text(layer)?;
                self.runner.code(&code).map_err(Stop::Refused)
            }
            Sigil::Server | Sigil::Client => {
                let call = self.call(layer)?;
                self.runner.command(sigil, &call).map_err(Stop::Refused)
            }
        }
    }

    /// Runs a hole, and gives what it gives.
    pub(crate) fn hole(&mut self, hole: &Hole) -> Result<CommandValue, Stop> {
        let name = HoleName {
            number: hole.number,
            column: hole.column,
        };
        if let Some(window) = &self.window {
            if let Some(value) = window.done.get(&hole.number) {
                return Ok(value.clone());
            }
            if hole.sigil == Sigil::Server {
                return Err(self.question(hole, name));
            }
        }
        let value = match self.run_layer(hole.sigil, &hole.body) {
            Ok(value) => value,
            Err(Stop::Refused(message)) => {
                return Err(Stop::Failed(self.failure(Some(name), message)));
            }
            Err(stopped) => return Err(stopped),
        };
        self.holes_run += 1;
        if let Err(message) = value.check_it_fits_a_hole() {
            return Err(Stop::Failed(self.failure(
                Some(name),
                format!("{message} (the hole has run, and what it did is not undone)"),
            )));
        }
        if let Some(window) = &mut self.window {
            window.done.insert(hole.number, value.clone());
        }
        Ok(value)
    }

    /// What to ask the server for a server hole that a command of the window holds: its text with the holes of the window in
    /// it run, as for a line the player typed.
    fn question(&mut self, hole: &Hole, name: HoleName) -> Stop {
        // (the body of a command's hole is between its `{/` and its `}`)
        let body = hole.start + 2..hole.end - 1;
        let line = match self.resolved(&hole.body, Language::Command, body) {
            Ok(text) => format!("/{text}"),
            Err(stopped) => return stopped,
        };
        if line.len() > MAXIMUM_LINE_LENGTH {
            return Stop::Failed(self.failure(
                Some(name),
                format!(
                    "the line for the server would be longer than {MAXIMUM_LINE_LENGTH} bytes once its holes are filled in"
                ),
            ));
        }
        Stop::Ask(Question { hole: name, line })
    }

    /// The text of code with its client holes written in as Python.
    fn code_text(&mut self, layer: &Layer) -> Result<String, Stop> {
        let mut code = String::new();
        for segment in &layer.segments {
            match segment {
                Segment::Text(text) => code.push_str(text),
                Segment::Hole(hole) => code.push_str(&self.hole(hole)?.to_python()),
            }
        }
        Ok(code)
    }

    /// Splits the text of a layer into words and fills in the holes: a word is what lies between blanks, and a hole is a word of
    /// its own when blanks (or the ends) lie on both sides of it.
    fn call(&mut self, layer: &Layer) -> Result<Call, Stop> {
        let mut items: Vec<Item> = Vec::new();
        let mut open: Option<ItemBuilder> = None;
        let mut length = 0usize;
        for segment in &layer.segments {
            match segment {
                Segment::Text(text) => {
                    for character in text.chars() {
                        if character.is_whitespace() {
                            if let Some(builder) = open.take() {
                                items.push(builder.finish());
                            }
                        } else {
                            let builder = open.get_or_insert_with(ItemBuilder::default);
                            builder.text.push(character);
                            builder.typed_text = true;
                            if builder.holes == 0 {
                                builder.typed_start += character.len_utf8();
                            }
                            length += character.len_utf8();
                        }
                    }
                }
                Segment::Hole(hole) => {
                    let value = self.hole(hole)?;
                    let text = value.to_text();
                    let name = HoleName {
                        number: hole.number,
                        column: hole.column,
                    };
                    length += text.len();
                    let builder = open.get_or_insert_with(ItemBuilder::default);
                    builder.text.push_str(&text);
                    builder.holes += 1;
                    if builder.holes == 1 {
                        builder.first_value = Some(value);
                        builder.first_hole = Some(name);
                    }
                    let words = items.len() + 1;
                    if length + words > MAXIMUM_LINE_LENGTH {
                        return Err(Stop::Failed(self.failure(
                            Some(name),
                            format!(
                                "the line would be longer than {MAXIMUM_LINE_LENGTH} bytes once this hole is filled in"
                            ),
                        )));
                    }
                }
            }
        }
        items.extend(open.map(ItemBuilder::finish));
        let mut items = items.into_iter();
        let Some(first) = items.next() else {
            return Ok(Call {
                name: String::new(),
                items: Vec::new(),
            });
        };
        if first.has_hole {
            return Err(Stop::Refused(
                "a hole cannot be the name of a command: holes are for the words after it"
                    .to_owned(),
            ));
        }
        Ok(Call {
            name: first.text,
            items: items.collect(),
        })
    }
}
