//! The live values a game's client offers to screen files (`voxunami_cave:carried`): what each is called, what it holds,
//! and a sample of it. Screen files are checked against the samples as they load, so a misspelt value or field is an
//! error of the pack's and not an empty place on a player's screen; the samples also draw a screen with no world.

use std::collections::BTreeMap;

use ui::{Data, ScreenFile};

use crate::walk::nearest;

/// One live value.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveValue {
    /// As a screen file asks for it.
    pub name: &'static str,
    pub summary: &'static str,
    /// A value of the shape the client gives: lists hold at least one item, so that its fields are known.
    pub sample: Data,
}

/// What every game's client offers.
pub fn engine_live_values() -> Vec<LiveValue> {
    vec![
        LiveValue {
            name: "engine:position",
            summary: "where the player is, as the status line says it",
            sample: Data::Text("x 0x10 y 0x6e z 0x10".to_owned()),
        },
        LiveValue {
            name: "engine:players",
            summary: "how many players are here",
            sample: Data::Integer(2),
        },
    ]
}

/// The samples of the engine's values and a game's, by name.
pub fn samples(game: &[LiveValue]) -> BTreeMap<String, Data> {
    engine_live_values()
        .into_iter()
        .chain(game.iter().cloned())
        .map(|value| (value.name.to_owned(), value.sample))
        .collect()
}

/// The same value with every truth the other way and every list empty: what shows the parts that the sample hides.
fn otherwise(data: &Data) -> Data {
    match data {
        Data::Truth(truth) => Data::Truth(!truth),
        Data::List(_) => Data::List(Vec::new()),
        Data::Map(entries) => Data::Map(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), otherwise(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether the values a file asks for are ones it can have. The error is the place in the file and what is wrong.
pub(crate) fn check(file: &ScreenFile, game: &[LiveValue]) -> Result<(), (String, String)> {
    let wanted = file.screen.wanted_values();
    let (live, given): (Vec<&String>, Vec<&String>) =
        wanted.iter().partition(|name| name.contains(':'));
    let Some(first_live) = live.first() else {
        return Ok(());
    };
    if let Some(first_given) = given.first() {
        return Err((
            String::new(),
            format!(
                "a file must use live values or given ones, not both: this one has {first_live} and {first_given}"
            ),
        ));
    }
    let samples = samples(game);
    for name in live {
        if !samples.contains_key(name) {
            let there: Vec<&str> = samples.keys().map(String::as_str).collect();
            let hint = nearest(name, &there)
                .map(|near| format!(" (did you mean \"{near}\"?)"))
                .unwrap_or_default();
            return Err((
                String::new(),
                format!("there is no live value {name}{hint}"),
            ));
        }
    }
    let other: BTreeMap<String, Data> = samples
        .iter()
        .map(|(name, sample)| (name.clone(), otherwise(sample)))
        .collect();
    for values in [&samples, &other] {
        file.screen
            .filled(values)
            .map_err(|error| (error.path, error.fault.to_string()))?;
    }
    Ok(())
}
