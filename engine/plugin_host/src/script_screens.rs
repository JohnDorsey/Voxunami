//! The server's side of the screens scripts show (`screens.py`, `docs/specs/screens-spec.md`): what each is made of, its
//! values and what its buttons may do. Which screens are open for whom is [`crate::forms`]'s.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};

use namespaced_id::NamespacedId;
use protocol::{ClientId, PlayerKey};
use script_host::{ErrorKind, KeptValue, ScriptError};
use ui::{Data, Screen};

use crate::forms::{FormId, Forms};
use crate::scripts::Owner;

/// The screen files of the world's game and packs, which a script may show by name. Whoever runs the server fills it,
/// and fills it again when the packs are read again.
pub type ScreenFiles = Arc<RwLock<BTreeMap<NamespacedId, ui::ScreenFile>>>;

/// The global of the prelude that `server.screens` is.
pub(crate) const OFFERED: &str = "_screens";

pub(crate) const SHOW: &str = "_screen_show";
pub(crate) const SET: &str = "_screen_set";
pub(crate) const REPLACE: &str = "_screen_replace";
pub(crate) const CLOSE: &str = "_screen_close";
pub(crate) const IS_OPEN: &str = "_screen_is_open";
pub(crate) const ALL: &str = "_screen_all";
/// The screen whose button a function was pressed from, in that run only.
pub(crate) const PRESSED: &str = "_screen_pressed";

/// Every function the server answers for screens.
pub(crate) const FUNCTIONS: [&str; 7] = [SHOW, SET, REPLACE, CLOSE, IS_OPEN, ALL, PRESSED];

/// The most values one screen may hold, and the most actions it may be wired for.
pub(crate) const MAXIMUM_VALUES: usize = 64;
pub(crate) const MAXIMUM_ACTIONS: usize = 64;
/// The most things all the values of one screen may be made of (a list and each of its items count), and how deep one
/// value may be: what the server holds for a screen is bounded by these and by the length of a text.
const MAXIMUM_VALUE_THINGS: usize = 1000;
const MAXIMUM_VALUE_DEPTH: usize = 8;
/// How deep, and of how many things, the data of a screen may be: more than any screen within its limits needs.
const MAXIMUM_DATA_DEPTH: usize = 24;
const MAXIMUM_DATA_THINGS: usize = 5000;

fn wrong(kind: ErrorKind, message: impl Into<String>) -> ScriptError {
    ScriptError::new(kind, message)
}

/// A screen that is not up any more, or was never the asker's: the two are told alike.
pub(crate) fn closed() -> ScriptError {
    wrong(ErrorKind::Missing, "that screen is closed")
}

/// What a button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Bound {
    /// A function of the owner's own session, which only the owner's own press may run.
    Own,
    /// A shared function of the owner's, as it was when the screen was shown.
    Shared {
        name: String,
        serial: u64,
        source: String,
    },
}

fn too_many_values() -> ScriptError {
    wrong(
        ErrorKind::Value,
        format!("a screen holds at most {MAXIMUM_VALUES} values"),
    )
}

/// Refuses values that are made of more than a screen may hold.
fn check_size(values: &BTreeMap<String, Data>) -> Result<(), ScriptError> {
    fn things(data: &Data) -> usize {
        1 + match data {
            Data::List(items) => items.iter().map(things).sum(),
            Data::Map(entries) => entries.iter().map(|(_, value)| things(value)).sum(),
            _ => 0,
        }
    }
    if values.values().map(things).sum::<usize>() > MAXIMUM_VALUE_THINGS {
        return Err(wrong(
            ErrorKind::Value,
            format!(
                "the values of a screen are made of at most {MAXIMUM_VALUE_THINGS} things, a list and each thing in it among them"
            ),
        ));
    }
    Ok(())
}

/// One value a script gave, as plain data.
fn value_data(
    name: &str,
    value: &KeptValue,
    depth: usize,
    left: &mut usize,
) -> Result<Data, ScriptError> {
    // (stops the walk early: a value may hold the same list many times over, and be far larger than it looks)
    if depth > MAXIMUM_VALUE_DEPTH || *left == 0 {
        return Err(wrong(
            ErrorKind::Value,
            format!("the value {name:?} must not be nested too deeply or have too much in it"),
        ));
    }
    *left -= 1;
    let text = |text: &str| {
        if text.chars().count() > ui::MAXIMUM_TEXT_CHARACTERS {
            return Err(wrong(
                ErrorKind::Value,
                format!(
                    "the value {name:?} must not be longer than {} letters",
                    ui::MAXIMUM_TEXT_CHARACTERS
                ),
            ));
        }
        Ok(text.to_owned())
    };
    let odd = || {
        wrong(
            ErrorKind::Type,
            format!(
                "the value {name:?} is a text, a number, True, False or None, or a list or dictionary of these"
            ),
        )
    };
    Ok(match value {
        KeptValue::None => Data::Nothing,
        KeptValue::Boolean(truth) => Data::Truth(*truth),
        KeptValue::Integer(number) => Data::Integer(*number),
        KeptValue::Float(bits) => Data::Float(f64::from_bits(*bits)),
        KeptValue::Text(given) => Data::Text(text(given)?),
        KeptValue::List(items) | KeptValue::Tuple(items) => Data::List(
            items
                .iter()
                .map(|item| value_data(name, item, depth + 1, left))
                .collect::<Result<_, _>>()?,
        ),
        KeptValue::Dictionary(entries) => Data::Map(
            entries
                .iter()
                .map(|(key, value)| {
                    let KeptValue::Text(key) = key else {
                        return Err(odd());
                    };
                    Ok((text(key)?, value_data(name, value, depth + 1, left)?))
                })
                .collect::<Result<_, _>>()?,
        ),
        _ => return Err(odd()),
    })
}

/// A screen a script has up.
#[derive(Clone, Debug)]
pub(crate) struct ScriptScreen {
    pub(crate) owner: Owner,
    pub(crate) client: ClientId,
    pub(crate) viewer: PlayerKey,
    /// The screen as it was written, with its values not yet put in.
    pub(crate) template: Screen,
    pub(crate) values: BTreeMap<String, Data>,
    /// The names that may be set: those the screen asked for and those it was given.
    named: BTreeSet<String>,
    /// What each action does. Fixed when the screen is shown.
    pub(crate) actions: BTreeMap<String, Bound>,
}

impl ScriptScreen {
    pub(crate) fn new(
        (owner, client, viewer): (Owner, ClientId, PlayerKey),
        template: Screen,
        values: BTreeMap<String, Data>,
        actions: BTreeMap<String, Bound>,
    ) -> Result<Self, ScriptError> {
        check_size(&values)?;
        let named: BTreeSet<String> = template
            .wanted_values()
            .into_iter()
            .chain(values.keys().cloned())
            .collect();
        if named.len() > MAXIMUM_VALUES {
            return Err(too_many_values());
        }
        let screen = Self {
            owner,
            client,
            viewer,
            template,
            values,
            named,
            actions,
        };
        screen.check_actions(&screen.template)?;
        Ok(screen)
    }

    /// Every button of `template` asks for something the screen was wired for.
    pub(crate) fn check_actions(&self, template: &Screen) -> Result<(), ScriptError> {
        match template
            .actions()
            .into_iter()
            .find(|action| !self.actions.contains_key(*action))
        {
            None => Ok(()),
            Some(action) => Err(wrong(
                ErrorKind::Value,
                format!(
                    "a button asks for {action:?}, and show was given no function for it in actions"
                ),
            )),
        }
    }

    /// The screen with its values put in.
    pub(crate) fn filled(&self) -> Result<Screen, ScriptError> {
        self.template
            .filled(&self.values)
            .map_err(|error| wrong(ErrorKind::Value, error.to_string()))
    }

    /// The values after these are set, if each is a name the screen knows.
    pub(crate) fn with_set(
        &self,
        values: BTreeMap<String, Data>,
    ) -> Result<BTreeMap<String, Data>, ScriptError> {
        if let Some(unknown) = values.keys().find(|name| !self.named.contains(*name)) {
            return Err(wrong(
                ErrorKind::Value,
                format!("the screen has no value {unknown:?}"),
            ));
        }
        let mut now = self.values.clone();
        now.extend(values);
        check_size(&now)?;
        Ok(now)
    }

    /// Takes a new tree, which may ask for values of its own.
    pub(crate) fn replace(&mut self, template: Screen) -> Result<(), ScriptError> {
        self.named.extend(template.wanted_values());
        if self.named.len() > MAXIMUM_VALUES {
            return Err(too_many_values());
        }
        self.template = template;
        Ok(())
    }
}

/// The screens scripts have up, by their number.
#[derive(Debug, Default)]
pub(crate) struct ScriptScreens(pub(crate) BTreeMap<FormId, ScriptScreen>);

impl ScriptScreens {
    /// Lets go of what is held for screens that are not open any more.
    pub(crate) fn prune(&mut self, forms: &Forms) {
        self.0
            .retain(|id, screen| forms.get(screen.client, *id).is_some());
    }

    /// The screen of a number, if it is `owner`'s and open.
    pub(crate) fn open(
        &self,
        forms: &Forms,
        owner: Owner,
        id: FormId,
    ) -> Result<&ScriptScreen, ScriptError> {
        self.0
            .get(&id)
            .filter(|screen| screen.owner == owner && forms.get(screen.client, id).is_some())
            .ok_or_else(closed)
    }
}

/// A script's value as the plain data a screen is read from.
pub(crate) fn data(value: &KeptValue) -> Result<Data, ScriptError> {
    fn walk(value: &KeptValue, depth: usize, left: &mut usize) -> Result<Data, ScriptError> {
        if depth > MAXIMUM_DATA_DEPTH || *left == 0 {
            return Err(wrong(
                ErrorKind::Value,
                "the screen must not be nested too deeply or have too much in it",
            ));
        }
        *left -= 1;
        let mut inner = |value| walk(value, depth + 1, left);
        let odd = |what: &str| {
            Err(wrong(
                ErrorKind::Type,
                format!(
                    "a screen is made of dictionaries, lists, texts, numbers and True or False, not {what}"
                ),
            ))
        };
        Ok(match value {
            KeptValue::None => Data::Nothing,
            KeptValue::Boolean(truth) => Data::Truth(*truth),
            KeptValue::Integer(number) => Data::Integer(*number),
            KeptValue::Float(bits) => Data::Float(f64::from_bits(*bits)),
            KeptValue::Text(text) => Data::Text(text.clone()),
            KeptValue::List(items) | KeptValue::Tuple(items) => Data::List(
                items
                    .iter()
                    .map(&mut inner)
                    .collect::<Result<_, ScriptError>>()?,
            ),
            KeptValue::Dictionary(entries) => Data::Map(
                entries
                    .iter()
                    .map(|(key, value)| match key {
                        KeptValue::Text(key) => Ok((key.clone(), inner(value)?)),
                        _ => Err(wrong(
                            ErrorKind::Type,
                            "the keys of a screen's dictionaries are texts",
                        )),
                    })
                    .collect::<Result<_, ScriptError>>()?,
            ),
            KeptValue::WideInteger(_) => return odd("a number that large"),
            KeptValue::Bytes(_) => return odd("bytes"),
            KeptValue::Set(_) | KeptValue::FrozenSet(_) => return odd("a set"),
            KeptValue::Reference(reference) => {
                return odd(&format!("a {}", reference.class_name));
            }
        })
    }
    walk(value, 0, &mut { MAXIMUM_DATA_THINGS })
}

/// The tree a script gave, read, or the screen of a file it named.
pub(crate) fn screen(value: &KeptValue, files: &ScreenFiles) -> Result<Screen, ScriptError> {
    let KeptValue::Text(name) = value else {
        return Screen::read(&data(value)?)
            .map_err(|error| wrong(ErrorKind::Value, error.to_string()));
    };
    let files = files
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let file = name
        .parse::<NamespacedId>()
        .ok()
        .and_then(|name| files.get(&name))
        .ok_or_else(|| wrong(ErrorKind::Missing, format!("there is no screen {name:?}")))?;
    if file.shown_always || file.key.is_some() || !file.does.is_empty() {
        return Err(wrong(
            ErrorKind::Value,
            format!("{name} is shown by a player's own window, not by a script"),
        ));
    }
    if let Some(live) = file
        .screen
        .wanted_values()
        .iter()
        .find(|value| value.contains(':'))
    {
        return Err(wrong(
            ErrorKind::Value,
            format!("{name} asks for {live}, which only a player's own window knows"),
        ));
    }
    Ok(file.screen.clone())
}

/// The values a script gave by name.
pub(crate) fn values(value: &KeptValue) -> Result<BTreeMap<String, Data>, ScriptError> {
    let KeptValue::Dictionary(entries) = value else {
        return Err(wrong(
            ErrorKind::Type,
            "values is a dictionary of names and values",
        ));
    };
    if entries.len() > MAXIMUM_VALUES {
        return Err(too_many_values());
    }
    let mut left = MAXIMUM_VALUE_THINGS;
    entries
        .iter()
        .map(|(name, value)| {
            let KeptValue::Text(name) = name else {
                return Err(wrong(ErrorKind::Type, "the name of a value is a text"));
            };
            if !ui::is_name(name) {
                return Err(wrong(
                    ErrorKind::Value,
                    format!("a name is letters, digits and _: not {name:?}"),
                ));
            }
            Ok((name.clone(), value_data(name, value, 1, &mut left)?))
        })
        .collect()
}
