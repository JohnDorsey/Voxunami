//! What a shared function has been given by its owner (`docs/specs/scripting-functions-review.md` F5 to F7, F12 and F13):
//!
//! - a **mark**, which has it run with its owner's power instead of its caller's, cut to the commands the mark lists (its
//!   ceiling);
//! - **loans** of shared variables, which it may then read or write for whoever calls it.
//!
//! Both are power, so they are the server's and no part of the world: they are kept beside the rules
//! ([`crate::RuleKeeper::keep_function_powers`]), and tied to the owner and the very source they were given to. A world file
//! brought from elsewhere carries functions and none of this.
//!
//! The text of them is one function a line, its parts apart by tabs: the name, the owner (`console` or a key), what the mark
//! covers (apart by spaces, as `/perm` writes it; nothing if it is not marked), the loans (`read:score:3`, apart by spaces:
//! the verb, the variable and the variable's serial) and the source (with `\\`, `\n`, `\r` and `\t` for those characters).
//! Blank lines and lines that start with `#` are not read.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use protocol::PlayerKey;

use crate::command::{Asked, OTHERS};
use crate::rules::{Effect, Target};
use crate::scripts::Owner;
use crate::shared_store::Verb;

/// How many calls of marked functions are remembered, of all of them together.
const CALLS_KEPT: usize = 256;

/// A shared variable lent to a function: what it may do with it. The serial tells the variable from any other that has had
/// its name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Loan {
    pub variable: String,
    pub serial: u64,
    pub verb: Verb,
}

/// What the owner of one function gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Powers {
    pub owner: Owner,
    /// The source they were given to: a function whose source is another has none of them.
    pub source: String,
    /// What a marked function may use of its owner's power; `None` for one that is not marked.
    pub ceiling: Option<BTreeSet<Target>>,
    pub loans: BTreeSet<Loan>,
}

impl Powers {
    /// Nothing yet, of a function of this owner and source.
    fn none(owner: Owner, source: &str) -> Self {
        Self {
            owner,
            source: source.to_owned(),
            ceiling: None,
            loans: BTreeSet::new(),
        }
    }

    fn is_empty(&self) -> bool {
        self.ceiling.is_none() && self.loans.is_empty()
    }

    /// Whether the mark lets the function ask for this.
    pub(crate) fn covers(&self, asked: &Asked) -> bool {
        // doing a command to another player is only in a mark that says so by name, never in everything below something
        let to_another = asked.id.path().last().is_some_and(|last| last == OTHERS);
        self.ceiling.iter().flatten().any(|target| {
            if to_another {
                matches!(target, Target::Command(id) if *id == asked.id)
            } else {
                target.covers(&asked.id, asked.class, Effect::Allow)
            }
        })
    }

    /// What the mark covers, as it is said to a player: `test:level, test:ship.*`.
    pub(crate) fn ceiling_written(&self) -> String {
        let mut written: Vec<String> = self
            .ceiling
            .iter()
            .flatten()
            .map(Target::to_string)
            .collect();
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

/// What the functions of a server have been given, by the name of the function, and the calls of marked functions lately.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FunctionPowers {
    by_name: BTreeMap<String, Powers>,
    calls: VecDeque<MarkedCall>,
}

impl FunctionPowers {
    /// What the function of this name has, if it was given to this owner for this source.
    pub(crate) fn of(&self, name: &str, owner: Owner, source: &str) -> Option<&Powers> {
        self.by_name
            .get(name)
            .filter(|powers| powers.owner == owner && powers.source == source)
    }

    /// The record of a function to add to: what was given to another owner or source under its name is dropped, never
    /// carried over.
    fn record_for(&mut self, name: &str, owner: Owner, source: &str) -> &mut Powers {
        if self.of(name, owner, source).is_none() {
            self.by_name
                .insert(name.to_owned(), Powers::none(owner, source));
        }
        self.by_name
            .get_mut(name)
            .expect("it is there, or was just put there")
    }

    fn drop_if_empty(&mut self, name: &str) {
        if self.by_name.get(name).is_some_and(Powers::is_empty) {
            self.by_name.remove(name);
        }
    }

    pub(crate) fn mark(
        &mut self,
        name: &str,
        owner: Owner,
        source: &str,
        ceiling: BTreeSet<Target>,
    ) {
        self.record_for(name, owner, source).ceiling = Some(ceiling);
    }

    /// Takes the mark away; the loans stay.
    pub(crate) fn unmark(&mut self, name: &str) {
        if let Some(powers) = self.by_name.get_mut(name) {
            powers.ceiling = None;
        }
        self.drop_if_empty(name);
    }

    pub(crate) fn lend(&mut self, name: &str, owner: Owner, source: &str, loan: Loan) {
        let loans = &mut self.record_for(name, owner, source).loans;
        // (a loan of a variable that had the name before is of nothing any more)
        loans.retain(|had| had.variable != loan.variable || had.serial == loan.serial);
        loans.insert(loan);
    }

    /// Takes back the verbs of a variable that a function was lent, and gives those it had.
    pub(crate) fn take_back(&mut self, name: &str, variable: &str, verbs: &[Verb]) -> Vec<Verb> {
        let mut had = Vec::new();
        if let Some(powers) = self.by_name.get_mut(name) {
            powers.loans.retain(|loan| {
                let taken = loan.variable == variable && verbs.contains(&loan.verb);
                if taken {
                    had.push(loan.verb);
                }
                !taken
            });
        }
        self.drop_if_empty(name);
        had
    }

    /// Every loan of a variable of this name, from every function: it is deleted. Says whether there were any.
    pub(crate) fn forget_variable(&mut self, variable: &str) -> bool {
        let mut any = false;
        for powers in self.by_name.values_mut() {
            powers.loans.retain(|loan| {
                let of_it = loan.variable == variable;
                any |= of_it;
                !of_it
            });
        }
        self.by_name.retain(|_, powers| !powers.is_empty());
        any
    }

    /// The function's source is changed by its owner: what it has goes with it.
    pub(crate) fn tie_to(&mut self, name: &str, source: &str) {
        if let Some(powers) = self.by_name.get_mut(name) {
            powers.source = source.to_owned();
        }
    }

    /// Takes everything from a function.
    pub(crate) fn lose(&mut self, name: &str) {
        self.by_name.remove(name);
    }

    /// Whether anything is written under this name.
    pub(crate) fn has_any(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    /// Every function that has something, by name.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&str, &Powers)> {
        self.by_name
            .iter()
            .map(|(name, powers)| (name.as_str(), powers))
    }

    /// Forgets the calls remembered under this name: another function has it now, or none does.
    pub(crate) fn forget_calls(&mut self, name: &str) {
        self.calls.retain(|call| call.function != name);
    }

    /// Drops every record for which `stands` says no, and every loan of a variable that `variable_is_there` does not know,
    /// and says what it dropped: the functions that lost everything, then the loans, as function and variable.
    pub(crate) fn keep_only(
        &mut self,
        stands: impl Fn(&str, &Powers) -> bool,
        variable_is_there: impl Fn(&str, u64) -> bool,
    ) -> (Vec<String>, Vec<(String, String)>) {
        let gone: Vec<String> = self
            .by_name
            .iter()
            .filter(|(name, powers)| !stands(name, powers))
            .map(|(name, _)| name.clone())
            .collect();
        for name in &gone {
            self.by_name.remove(name);
        }
        let mut dangling = BTreeSet::new();
        for (name, powers) in &mut self.by_name {
            powers.loans.retain(|loan| {
                let there = variable_is_there(&loan.variable, loan.serial);
                if !there {
                    dangling.insert((name.clone(), loan.variable.clone()));
                }
                there
            });
        }
        self.by_name.retain(|_, powers| !powers.is_empty());
        (gone, dangling.into_iter().collect())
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
            .map(|(name, powers)| {
                let owner = match powers.owner {
                    Owner::Console => CONSOLE.to_owned(),
                    Owner::Player(key) => key.to_string(),
                };
                let ceiling: Vec<String> = powers
                    .ceiling
                    .iter()
                    .flatten()
                    .map(Target::to_string)
                    .collect();
                let loans: Vec<String> = powers
                    .loans
                    .iter()
                    .map(|loan| format!("{}:{}:{}", loan.verb.name(), loan.variable, loan.serial))
                    .collect();
                format!(
                    "{name}\t{owner}\t{}\t{}\t{}\n",
                    ceiling.join(" "),
                    loans.join(" "),
                    escaped(&powers.source)
                )
            })
            .collect()
    }

    /// What the text [`FunctionPowers::to_text`] writes says. A line that cannot be read is an error that names it: a file
    /// half read would say less than was meant.
    pub(crate) fn read(text: &str) -> Result<Self, String> {
        let mut read = Self::default();
        for (number, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, powers) = read_line(line)
                .ok_or_else(|| format!("line {} is not what a function was given", number + 1))?;
            read.by_name.insert(name, powers);
        }
        Ok(read)
    }
}

/// How the console is written as an owner.
const CONSOLE: &str = "console";

fn read_line(line: &str) -> Option<(String, Powers)> {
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
    let loans = parts
        .next()?
        .split_whitespace()
        .map(read_loan)
        .collect::<Option<BTreeSet<_>>>()?;
    let source = unescaped(parts.next()?)?;
    let powers = Powers {
        owner,
        source,
        ceiling: (!ceiling.is_empty()).then_some(ceiling),
        loans,
    };
    if parts.next().is_some() || name.is_empty() || powers.is_empty() {
        return None;
    }
    Some((name.to_owned(), powers))
}

fn read_loan(written: &str) -> Option<Loan> {
    let mut parts = written.split(':');
    let verb = Verb::from_name(parts.next()?).filter(|verb| Verb::LENT.contains(verb))?;
    let variable = parts.next()?.to_owned();
    let serial = parts.next()?.parse().ok()?;
    (parts.next().is_none() && !variable.is_empty()).then_some(Loan {
        variable,
        serial,
        verb,
    })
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
