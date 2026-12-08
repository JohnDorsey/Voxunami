//! Reading what a session holds into its record, and putting a record back, both on the interpreter's thread
//! (see [`crate::KeptSession`]).

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use monty::{GlobalContent, MontyRepl, SessionGlobal};
use monty_types::{
    MontyObject,
    unstable::{self, MontyNode},
};

use super::{Drive, Fed};
use crate::kept::{
    Kept, KeptGlobal, KeptSession, KeptValue, MAXIMUM_KEPT_NAMES, NotRestored, Unkept, Unrestored,
};

/// What a session has to know about its globals, besides what they hold, to tell which of them are its player's.
#[derive(Clone, Debug, Default)]
pub(super) struct Surroundings {
    /// What every global the prelude bound held after it.
    pub(super) prelude: Arc<BTreeMap<String, GlobalContent>>,
    /// What the prelude offers the game to answer with, by name.
    pub(super) offered: Arc<BTreeMap<String, MontyObject>>,
    /// The names the game has answered for, which the interpreter then holds as globals.
    pub(super) answered: BTreeSet<String>,
    /// What came from the record and could not be put back. It stays in the record until its name is bound again.
    pub(super) waiting: Vec<KeptGlobal>,
}

pub(super) fn as_the_prelude_left_it(
    repl: &MontyRepl,
    room: usize,
) -> BTreeMap<String, GlobalContent> {
    repl.global_contents(room)
        .into_iter()
        .map(|global| (global.name, global.content))
        .collect()
}

/// Objects of the prelude's that a record keeps (see [`super::ScriptSession::keeping_objects`]).
#[derive(Debug)]
pub(super) struct KeptObjects {
    pub(super) kinds: Vec<String>,
    pub(super) written_by: String,
}

/// The record of what the session holds now, `globals`: those that are neither the prelude's nor the game's, and what is
/// still waiting to come back.
pub(super) fn keep(
    globals: Vec<SessionGlobal>,
    around: &mut Surroundings,
    room: usize,
    references: &BTreeSet<u128>,
) -> KeptSession {
    let mut entries = Vec::new();
    let mut left_out = 0u32;
    let mut statement_room = room;
    let mut bound = BTreeSet::new();
    for global in globals {
        // `_` is what the last line gave; a name of the prelude's that begins with `_` is the prelude's own whatever it
        // has come to hold, and any other is the player's once it holds something else
        let preludes = around
            .prelude
            .get(&global.name)
            .is_some_and(|left| global.name.starts_with('_') || *left == global.content);
        if global.name == "_" || preludes {
            continue;
        }
        // (a name the game answered for holds what the game answered, and is asked again: it is no part of the record)
        if around.answered.contains(&global.name)
            && match &global.content {
                GlobalContent::Other(_) => true,
                GlobalContent::Data(value) => is_an_object_of_the_game(value),
                _ => false,
            }
        {
            continue;
        }
        bound.insert(global.name.clone());
        if entries.len() >= MAXIMUM_KEPT_NAMES {
            left_out = left_out.saturating_add(1);
            continue;
        }
        let kept = match global.content {
            GlobalContent::Data(value) => KeptValue::from_monty(value.as_ref(), references)
                .map_or_else(
                    || Kept::NotKept(Unkept::Kind(value.type_name().to_owned())),
                    Kept::Value,
                ),
            GlobalContent::Source(statement) => match statement_room.checked_sub(statement.len()) {
                Some(left) => {
                    statement_room = left;
                    Kept::Statement(statement)
                }
                None => Kept::NotKept(Unkept::TooLarge),
            },
            GlobalContent::TooLarge => Kept::NotKept(Unkept::TooLarge),
            GlobalContent::Other(kind) => Kept::NotKept(Unkept::Kind(kind)),
        };
        entries.push(KeptGlobal {
            name: global.name,
            kept,
        });
    }
    around.waiting.retain(|entry| !bound.contains(&entry.name));
    entries.extend(around.waiting.iter().cloned());
    KeptSession::with_left_out(entries, left_out)
}

/// Whether a value is a handle the game made, as itself: not one inside a list.
fn is_an_object_of_the_game(value: &MontyObject) -> bool {
    matches!(
        unstable::node(value.as_ref()),
        MontyNode::ClassInstance { .. }
    )
}

/// The names `now` says are too large that `before` did not.
pub(super) fn newly_too_large(before: &KeptSession, now: &KeptSession) -> Vec<String> {
    let too_large = |record: &'_ KeptSession| -> BTreeSet<String> {
        record
            .entries()
            .iter()
            .filter(|entry| entry.kept == Kept::NotKept(Unkept::TooLarge))
            .map(|entry| entry.name.clone())
            .collect()
    };
    let said = too_large(before);
    now.entries()
        .iter()
        .filter(|entry| {
            entry.kept == Kept::NotKept(Unkept::TooLarge) && !said.contains(&entry.name)
        })
        .map(|entry| entry.name.clone())
        .collect()
}

/// A session with its record put back, and what could not be.
pub(super) struct Restored {
    pub(super) repl: Box<MontyRepl>,
    pub(super) not_restored: Vec<NotRestored>,
    pub(super) waiting: Vec<KeptGlobal>,
}

impl Drive {
    /// Puts a record back into a session: its values, then its imports and definitions, then its values again, so that a
    /// definition that changed one while being made leaves it as it was kept. The statements are tried until a pass
    /// brings back no more, since one may need another (a class its base, a definition its decorator), and share the
    /// steps of one run, so that no record can hold the server up. The caller sees to it that nothing is asked of the
    /// game. `None` when the calling thread went away.
    pub(super) fn restore(
        &mut self,
        mut repl: Box<MontyRepl>,
        record: &KeptSession,
        steps: u64,
    ) -> Option<Restored> {
        let mut failures: BTreeMap<&str, String> = BTreeMap::new();
        let mut values = Vec::new();
        let mut statements = Vec::new();
        for entry in record.entries() {
            match &entry.kept {
                Kept::Value(value) => values.push((entry.name.as_str(), value)),
                Kept::Statement(statement) => {
                    statements.push((entry.name.as_str(), statement.as_str()));
                }
                Kept::NotKept(_) => {}
            }
        }
        repl = self.hand_in(repl, &values, &mut failures)?;
        // imports first: what they bind is the likeliest to be needed
        statements.sort_by_key(|(_, statement)| {
            !(statement.starts_with("import ") || statement.starts_with("from "))
        });
        let ran_statements = !statements.is_empty();
        let started = repl.tracker().steps();
        loop {
            let tried = statements.len();
            let mut left = Vec::new();
            for (name, statement) in statements {
                if repl.tracker().steps().saturating_sub(started) >= steps {
                    failures
                        .entry(name)
                        .or_insert_with(|| "not tried: coming back used up its steps".to_owned());
                    left.push((name, statement));
                    continue;
                }
                repl = match self.feed(repl, statement) {
                    Fed::Value(repl, _) => {
                        failures.remove(name);
                        repl
                    }
                    Fed::Failed(repl, failure) => {
                        failures.insert(name, failure.message);
                        left.push((name, statement));
                        repl
                    }
                    Fed::Abandoned => return None,
                };
            }
            statements = left;
            if statements.is_empty() || statements.len() == tried {
                break;
            }
        }
        if ran_statements {
            repl = self.hand_in(repl, &values, &mut failures)?;
        }
        let mut not_restored: Vec<NotRestored> = record
            .entries()
            .iter()
            .filter_map(|entry| match &entry.kept {
                Kept::NotKept(why) => Some(NotRestored {
                    name: entry.name.clone(),
                    why: Unrestored::NotKept(why.clone()),
                }),
                _ => None,
            })
            .collect();
        let mut waiting = Vec::new();
        for entry in record.entries() {
            if let Some(message) = failures.get(entry.name.as_str()) {
                not_restored.push(NotRestored {
                    name: entry.name.clone(),
                    why: Unrestored::Failed(message.clone()),
                });
                waiting.push(entry.clone());
            }
        }
        Some(Restored {
            repl,
            not_restored,
            waiting,
        })
    }

    /// For each global that holds an object of the prelude's that is kept, asks the prelude for the statement that
    /// makes it again, which then stands as what the global holds. `None` when the calling thread went away.
    pub(super) fn write_objects(
        &mut self,
        mut repl: Box<MontyRepl>,
        globals: &mut [SessionGlobal],
        objects: &KeptObjects,
        steps: u64,
    ) -> Option<Box<MontyRepl>> {
        let started = repl.tracker().steps();
        let printed = self.printed.len();
        // (a script can bind the function anew, so it is given no way to the game and no steps without end)
        let asked_before = std::mem::replace(&mut self.questions.ledger().may_ask, false);
        repl.set_last_value_binding(false);
        for global in globals {
            let kept = matches!(&global.content, GlobalContent::Other(kind) if objects.kinds.contains(kind));
            if !kept || global.name.starts_with('_') || !is_a_name(&global.name) {
                continue;
            }
            if repl.tracker().steps().saturating_sub(started) >= steps {
                break;
            }
            let question = format!("{}({}, '{}')", objects.written_by, global.name, global.name);
            repl = match self.feed(repl, &question) {
                Fed::Value(repl, statement) => {
                    if let Some(statement) = statement.as_ref().as_str() {
                        global.content = GlobalContent::Source(statement.to_owned());
                    }
                    repl
                }
                Fed::Failed(repl, _) => repl,
                Fed::Abandoned => return None,
            };
        }
        repl.set_last_value_binding(true);
        self.printed.truncate(printed);
        self.questions.ledger().may_ask = asked_before;
        Some(repl)
    }

    /// Hands values to the session, all at once; should that fail, one at a time, to bring back all that can be.
    pub(super) fn hand_in<'record>(
        &mut self,
        mut repl: Box<MontyRepl>,
        values: &[(&'record str, &KeptValue)],
        failures: &mut BTreeMap<&'record str, String>,
    ) -> Option<Box<MontyRepl>> {
        if values.is_empty() {
            return Some(repl);
        }
        let inputs = values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.to_monty()))
            .collect();
        repl = match self.feed_with(repl, "None", inputs) {
            Fed::Value(repl, _) => return Some(repl),
            Fed::Failed(repl, _) => repl,
            Fed::Abandoned => return None,
        };
        for (name, value) in values {
            let input = vec![((*name).to_owned(), value.to_monty())];
            repl = match self.feed_with(repl, "None", input) {
                Fed::Value(repl, _) => repl,
                Fed::Failed(repl, failure) => {
                    failures.insert(name, failure.message);
                    repl
                }
                Fed::Abandoned => return None,
            };
        }
        Some(repl)
    }
}

/// Whether a global's name can be written into a line of code as it is.
fn is_a_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_alphabetic() || first == '_')
        && name
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
}
