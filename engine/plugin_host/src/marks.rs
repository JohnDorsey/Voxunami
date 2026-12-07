//! Marks (`docs/specs/scripting-functions-review.md` F5, F7, F12 and F13): an owner's word that a shared function of theirs
//! runs with **their** power instead of its caller's, cut to the commands the mark lists (its ceiling).
//!
//! A mark is power, so it is the server's and no part of the world: it is kept beside the rules
//! ([`crate::RuleKeeper::keep_marks`]), and tied to the owner and the very source it was given for. A world file brought from
//! elsewhere carries functions and no marks.
//!
//! The text of the marks is one mark a line, its parts apart by tabs: the name, the owner (`console` or a key), what it
//! covers (apart by spaces, as `/perm` writes it) and the source (with `\\`, `\n`, `\r` and `\t` for those characters).
//! Blank lines and lines that start with `#` are not read.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use protocol::PlayerKey;

use crate::command::Asked;
use crate::rules::{Effect, Target};
use crate::scripts::Owner;

/// How many calls of marked functions are remembered, of all of them together.
const CALLS_KEPT: usize = 256;

/// What the owner of one function said of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub owner: Owner,
    /// The source it was given for: a function whose source is another is not marked.
    pub source: String,
    /// What the function may use of its owner's power.
    pub ceiling: BTreeSet<Target>,
}

impl Mark {
    /// Whether the mark lets the function ask for this.
    pub(crate) fn covers(&self, asked: &Asked) -> bool {
        self.ceiling
            .iter()
            .any(|target| target.covers(&asked.id, asked.class, Effect::Allow))
    }

    /// What it covers, as it is said to a player: `test:level, test:ship.*`.
    pub(crate) fn ceiling_written(&self) -> String {
        let mut written: Vec<String> = self.ceiling.iter().map(Target::to_string).collect();
        written.sort();
        written.join(", ")
    }
}

/// One call of a marked function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MarkedCall {
    pub function: String,
    /// The time of the world.
    pub when: u64,
    /// Who it was on behalf of, as an actor is written.
    pub caller: String,
}

/// The marks of a server, by the name of the function, and the calls of marked functions lately.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    by_name: BTreeMap<String, Mark>,
    calls: VecDeque<MarkedCall>,
}

impl Marks {
    /// The mark of the function of this name, if it has one that was given to this owner for this source.
    pub(crate) fn of(&self, name: &str, owner: Owner, source: &str) -> Option<&Mark> {
        self.by_name
            .get(name)
            .filter(|mark| mark.owner == owner && mark.source == source)
    }

    pub(crate) fn set(&mut self, name: &str, mark: Mark) {
        self.by_name.insert(name.to_owned(), mark);
    }

    /// Whether there was one to take away.
    pub(crate) fn remove(&mut self, name: &str) -> bool {
        self.by_name.remove(name).is_some()
    }

    /// Forgets the calls remembered under this name: another function has it now, or none does.
    pub(crate) fn forget_calls(&mut self, name: &str) {
        self.calls.retain(|call| call.function != name);
    }

    pub(crate) fn has_one(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    /// Drops every mark for which `stands` says no, and gives the names of those it dropped.
    pub(crate) fn keep_only(&mut self, stands: impl Fn(&str, &Mark) -> bool) -> Vec<String> {
        let gone: Vec<String> = self
            .by_name
            .iter()
            .filter(|(name, mark)| !stands(name, mark))
            .map(|(name, _)| name.clone())
            .collect();
        for name in &gone {
            self.by_name.remove(name);
        }
        gone
    }

    pub(crate) fn remember(&mut self, call: MarkedCall) {
        self.calls.push_back(call);
        if self.calls.len() > CALLS_KEPT {
            self.calls.pop_front();
        }
    }

    /// The calls of the function of this name that are remembered, the oldest first.
    pub(crate) fn calls_of<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a MarkedCall> {
        self.calls.iter().filter(move |call| call.function == name)
    }

    pub(crate) fn to_text(&self) -> String {
        self.by_name
            .iter()
            .map(|(name, mark)| {
                let owner = match mark.owner {
                    Owner::Console => CONSOLE.to_owned(),
                    Owner::Player(key) => key.to_string(),
                };
                let ceiling: Vec<String> = mark.ceiling.iter().map(Target::to_string).collect();
                format!(
                    "{name}\t{owner}\t{}\t{}\n",
                    ceiling.join(" "),
                    escaped(&mark.source)
                )
            })
            .collect()
    }

    /// The marks of the text [`Marks::to_text`] writes. A line that cannot be read is an error that names it: a file half
    /// read would say less than was meant.
    pub(crate) fn read(text: &str) -> Result<Self, String> {
        let mut marks = Self::default();
        for (number, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, mark) = read_line(line)
                .ok_or_else(|| format!("line {} is not a mark of a function", number + 1))?;
            marks.set(&name, mark);
        }
        Ok(marks)
    }
}

/// How the console is written as an owner.
const CONSOLE: &str = "console";

fn read_line(line: &str) -> Option<(String, Mark)> {
    let mut parts = line.split('\t');
    let name = parts.next()?;
    let owner = match parts.next()? {
        CONSOLE => Owner::Console,
        key => Owner::Player(key.parse::<PlayerKey>().ok()?),
    };
    let ceiling = parts
        .next()?
        .split_whitespace()
        .map(Target::read)
        .collect::<Option<BTreeSet<_>>>()?;
    let source = unescaped(parts.next()?)?;
    if parts.next().is_some() || name.is_empty() {
        return None;
    }
    Some((
        name.to_owned(),
        Mark {
            owner,
            source,
            ceiling,
        },
    ))
}

fn escaped(source: &str) -> String {
    let mut written = String::with_capacity(source.len());
    for character in source.chars() {
        match character {
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            other => written.push(other),
        }
    }
    written
}

fn unescaped(written: &str) -> Option<String> {
    let mut source = String::with_capacity(written.len());
    let mut characters = written.chars();
    while let Some(character) = characters.next() {
        source.push(match character {
            '\\' => match characters.next()? {
                '\\' => '\\',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                _ => return None,
            },
            other => other,
        });
    }
    Some(source)
}

#[cfg(test)]
mod tests;
