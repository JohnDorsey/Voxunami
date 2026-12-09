//! What the window does with a line: runs the `{.}` holes in it, which only the window can run, and, where one of those holds
//! a command of the server (`{.ambient {/light}}`), has the server run that first and waits for what it gives
//! (scripting-spec.md 4.2, 4.3, 4.5 and S11).
//!
//! A line for the server is sent with every outermost `{.}` hole replaced by its result: in command text as text, with the
//! escapes the server reads back as the same text (a result is never read as a hole), and in code as a Python literal (a result
//! is never read as code). The rest of the line is sent as it was typed, byte for byte. A `{/}` hole that is not inside a `{.}`
//! hole is the server's: it goes with the line and runs there, after everything the window ran.
//!
//! Waiting does not block anything: a [`WindowLine`] remembers what each hole gave, [`WindowLine::go_on`] stops at the first
//! command of the server it needs and says so, and once [`WindowLine::answer`] has been told what that gave, going on again
//! walks the line from its start without running anything twice.

use std::collections::BTreeMap;
use std::ops::Range;

use protocol::MAXIMUM_SCRIPT_LENGTH;

use crate::evaluate::{Evaluation, Failure, MAXIMUM_LINE_LENGTH, Question, Runner, Stop, Window};
use crate::scan::{Layer, Line, ScanError, Segment, Sigil, escape, scan};
use crate::value::CommandValue;

#[derive(Clone, Copy)]
pub(crate) enum Language {
    Command,
    Code,
}

/// How far a line got.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A line of the server (`/` or `>`) is ready to be sent, sigil and all.
    Send(String),
    /// A line of the window (`.`) has run, and this is what its command gave.
    Show(CommandValue),
    /// The server has to run a command before the line can go on: send it the question's line, and tell [`WindowLine::answer`]
    /// what came of it.
    Ask(Question),
}

/// A line the player typed, and how far the window has got with it. The runner given to [`WindowLine::go_on`] runs the
/// window's commands and refuses code.
#[derive(Debug)]
pub struct WindowLine {
    text: String,
    line: Line,
    /// What each hole that has run gave, by its number.
    done: BTreeMap<usize, CommandValue>,
    /// What the server was asked, until it is answered.
    waiting: Option<Question>,
}

impl WindowLine {
    /// Scans `text`, the text of a line in the language of `sigil` without that sigil.
    pub fn new(sigil: Sigil, text: &str) -> Result<Self, ScanError> {
        Ok(Self {
            text: text.to_owned(),
            line: scan(sigil, text)?,
            done: BTreeMap::new(),
            waiting: None,
        })
    }

    /// Runs the line as far as it can without the server. Going on while a question is unanswered runs nothing more and asks
    /// it again. A line that has been sent, shown or has failed is over.
    pub fn go_on(&mut self, runner: &mut dyn Runner) -> Result<Step, Failure> {
        let window = Window {
            text: &self.text,
            done: &mut self.done,
        };
        let mut evaluation = Evaluation::in_the_window(runner, window);
        let layer = &self.line.layer;
        let stopped = match self.line.sigil {
            Sigil::Client => evaluation.run_layer(Sigil::Client, layer).map(Step::Show),
            sigil @ (Sigil::Server | Sigil::Code) => {
                let language = match sigil {
                    Sigil::Code => Language::Code,
                    Sigil::Server | Sigil::Client => Language::Command,
                };
                evaluation
                    .resolved(layer, language, 0..self.text.len())
                    .and_then(|resolved| {
                        let line = format!("{}{resolved}", sigil.character());
                        let longest = match language {
                            Language::Code => MAXIMUM_SCRIPT_LENGTH,
                            Language::Command => MAXIMUM_LINE_LENGTH,
                        };
                        if line.len() > longest {
                            return Err(Stop::Failed(evaluation.failure(
                                None,
                                format!(
                                    "the line would be longer than {longest} bytes once the holes are filled in ({} bytes)",
                                    line.len()
                                ),
                            )));
                        }
                        Ok(Step::Send(line))
                    })
            }
        };
        match stopped {
            Ok(step) => Ok(step),
            Err(Stop::Ask(question)) => {
                self.waiting = Some(question.clone());
                Ok(Step::Ask(question))
            }
            Err(stop) => Err(evaluation.settle(stop)),
        }
    }

    /// Takes what came of the question [`WindowLine::go_on`] asked: what the server's command gave, or why it failed. A
    /// failure ends the line, and names the hole.
    ///
    /// Panics if nothing was asked.
    pub fn answer(&mut self, outcome: Result<CommandValue, String>) -> Result<(), Failure> {
        let question = self
            .waiting
            .take()
            .expect("an answer is given to a line that asked");
        let failure = |message, holes_already_run| Failure {
            hole: Some(question.hole),
            message,
            holes_already_run,
        };
        match outcome {
            Err(message) => Err(failure(message, self.done.len())),
            Ok(value) => {
                if let Err(message) = value.check_it_fits_a_hole() {
                    return Err(failure(
                        format!("{message} (the hole has run, and what it did is not undone)"),
                        self.done.len() + 1,
                    ));
                }
                self.done.insert(question.hole.number, value);
                Ok(())
            }
        }
    }
}

impl Evaluation<'_> {
    /// The text of `layer`, which is `range` of the line's text, with the window's holes in it run and replaced by what they
    /// gave. Only the window evaluates this.
    pub(crate) fn resolved(
        &mut self,
        layer: &Layer,
        language: Language,
        range: Range<usize>,
    ) -> Result<String, Stop> {
        let mut replacements: Vec<(Range<usize>, String)> = Vec::new();
        self.collect(layer, language, &mut replacements)?;
        let text = self
            .window
            .as_ref()
            .expect("only the window makes a line for the server")
            .text;
        let mut resolved = String::with_capacity(range.len());
        let mut copied = range.start;
        for (replaced, replacement) in replacements {
            resolved.push_str(&text[copied..replaced.start]);
            resolved.push_str(&replacement);
            copied = replaced.end;
        }
        resolved.push_str(&text[copied..range.end]);
        Ok(resolved)
    }

    /// Runs the outermost window holes of a layer, in order, and writes down what replaces each. A server hole or a code hole
    /// is not run, but may hold window holes, which are.
    fn collect(
        &mut self,
        layer: &Layer,
        language: Language,
        replacements: &mut Vec<(Range<usize>, String)>,
    ) -> Result<(), Stop> {
        for segment in &layer.segments {
            let Segment::Hole(hole) = segment else {
                continue;
            };
            match hole.sigil {
                Sigil::Client => {
                    let value = self.hole(hole)?;
                    let replacement = match language {
                        Language::Command => {
                            let text: String = value
                                .to_text()
                                .chars()
                                .filter(|character| !character.is_control())
                                .collect();
                            escape(&text)
                        }
                        Language::Code => value.to_python(),
                    };
                    replacements.push((hole.start..hole.end, replacement));
                }
                Sigil::Server => self.collect(&hole.body, Language::Command, replacements)?,
                Sigil::Code => self.collect(&hole.body, Language::Code, replacements)?,
            }
        }
        Ok(())
    }
}
