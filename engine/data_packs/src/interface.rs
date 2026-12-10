//! The screens and looks of a game and its packs (`docs/specs/pack-screens-spec.md`): read from their JSON files,
//! checked, and kept as text, which is what the content package carries to clients. The client reads the same text with
//! the same reader.

use std::collections::BTreeMap;
use std::path::Path;

use namespaced_id::NamespacedId;
use serde_json::Value;
use ui::{Data, Interface, ScreenFile, Style, Styles};

use crate::error::PackError;
use crate::live_values::{self, LiveValue};
use crate::load::{RawFile, RawPack};

/// The most screens one world may have, the most languages, and the most translations in all of them together.
pub const MAXIMUM_SCREENS: usize = 256;
pub const MAXIMUM_LANGUAGES: usize = 64;
pub const MAXIMUM_TRANSLATIONS: usize = 20_000;

/// What a game itself has of an interface: its own files, and the live values its client offers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameInterface {
    pub files: InterfaceFiles,
    pub live_values: Vec<LiveValue>,
}

/// The files of the interface as they were understood, written compactly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterfaceFiles {
    pub screens: BTreeMap<NamespacedId, String>,
    /// The files of looks, in the order they apply: a later one changes what an earlier one said.
    pub styles: Vec<String>,
    /// By language, the translation of each key.
    pub languages: BTreeMap<String, BTreeMap<NamespacedId, String>>,
}

/// The JSON of a file as the plain data a screen is read from.
fn data_of(value: &Value) -> Data {
    match value {
        Value::Null => Data::Nothing,
        Value::Bool(truth) => Data::Truth(*truth),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => Data::Integer(whole),
            None => Data::Float(number.as_f64().unwrap_or(f64::NAN)),
        },
        Value::String(text) => Data::Text(text.clone()),
        Value::Array(items) => Data::List(items.iter().map(data_of).collect()),
        Value::Object(entries) => Data::Map(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), data_of(value)))
                .collect(),
        ),
    }
}

/// The text of a file as JSON, with `$schema` (which editors use) left out.
fn json(text: &str) -> Result<Value, (String, String)> {
    let mut value: Value = serde_json::from_str(text)
        .map_err(|error| (String::new(), format!("this is not JSON: {error}")))?;
    if let Value::Object(entries) = &mut value {
        entries.remove("$schema");
    }
    Ok(value)
}

/// A screen file's text understood, and written compactly.
fn screen(text: &str, live: &[LiveValue]) -> Result<(ScreenFile, String), (String, String)> {
    screen_of_value(json(text)?, live)
}

fn screen_of_value(
    value: Value,
    live: &[LiveValue],
) -> Result<(ScreenFile, String), (String, String)> {
    let file = ScreenFile::read(&data_of(&value)).map_err(|error| (error.path, error.problem))?;
    live_values::check(&file, live)?;
    Ok((file, value.to_string()))
}

/// A JSON object of values by name, as `draw-screen --values` is given.
pub fn values_from_json(text: &str) -> Result<BTreeMap<String, Data>, String> {
    match json(text).map_err(|(_, problem)| problem)? {
        Value::Object(entries) => Ok(entries
            .iter()
            .map(|(name, value)| (name.clone(), data_of(value)))
            .collect()),
        _ => Err("a dictionary of values by name".to_owned()),
    }
}

fn styles(text: &str) -> Result<(Styles, String), (String, String)> {
    let value = json(text)?;
    let styles = Styles::read(&data_of(&value)).map_err(|error| (error.path, error.problem))?;
    Ok((styles, value.to_string()))
}

/// What the files say, for whoever draws them. The error is why a file cannot be read, which for files a server has
/// loaded means a damaged package or a program of another kind.
pub fn read_interface(files: &InterfaceFiles) -> Result<Interface, String> {
    let said = |what: &str, (path, problem): (String, String)| format!("{what}: {path} {problem}");
    let mut interface = Interface::default();
    for (id, text) in &files.screens {
        // (a client takes the server's word for which values there are)
        let file = json(text)
            .and_then(|value| {
                ScreenFile::read(&data_of(&value)).map_err(|error| (error.path, error.problem))
            })
            .map_err(|error| said(id.as_str(), error))?;
        interface.screens.insert(id.clone(), file);
    }
    for text in &files.styles {
        let (more, _) = styles(text).map_err(|error| said("a file of looks", error))?;
        interface.styles.extend(&more);
    }
    interface.languages = files.languages.clone();
    Ok(interface)
}

/// The screen a file's name says: `hotbar` is the pack's own, `voxunami_cave/hotbar` another's.
fn screen_id(pack: &str, name: &str) -> Option<NamespacedId> {
    let (namespace, name) = name.split_once('/').unwrap_or((pack, name));
    NamespacedId::new(namespace, name).ok()
}

/// Whether a text can name a language, as `de` or `pt_br` does.
pub fn is_language(name: &str) -> bool {
    (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// The part named `name` that is a panel, anywhere in the screen.
fn panel_named<'a>(part: &'a mut Value, name: &str) -> Option<&'a mut Value> {
    let is_it = part.get("type").and_then(Value::as_str) == Some("panel")
        && part.get("name").and_then(Value::as_str) == Some(name);
    if is_it {
        return Some(part);
    }
    let Value::Object(entries) = part else {
        return None;
    };
    entries
        .iter_mut()
        .filter(|(key, _)| *key == "children" || *key == "empty")
        .filter_map(|(_, parts)| parts.as_array_mut())
        .flatten()
        .find_map(|part| panel_named(part, name))
}

/// What one addition file did: `Ok` with a line to warn of, or the place and what is wrong.
fn apply_addition(
    interface: &mut InterfaceFiles,
    text: &str,
    allowed: &dyn Fn(&str) -> bool,
    live: &[LiveValue],
) -> Result<Option<String>, (String, String)> {
    let wrong = |path: &str, problem: String| Err((path.to_owned(), problem));
    let Value::Object(entries) = json(text)? else {
        return wrong("", "an addition must be a dictionary".to_owned());
    };
    const KEYS: [&str; 4] = ["to", "into", "children", "optional"];
    if let Some(unknown) = entries.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return wrong(
            "",
            format!(
                "an addition must have only these keys: {} (not {unknown:?})",
                KEYS.join(", ")
            ),
        );
    }
    let optional = match entries.get("optional") {
        None => false,
        Some(Value::Bool(optional)) => *optional,
        Some(_) => return wrong("optional", "must be true or false".to_owned()),
    };
    let Some(Ok(to)) = entries
        .get("to")
        .and_then(Value::as_str)
        .map(str::parse::<NamespacedId>)
    else {
        return wrong(
            "to",
            "must be the screen to add to, as pack:name".to_owned(),
        );
    };
    if !allowed(to.namespace()) {
        return wrong("to", not_allowed(to.namespace()));
    }
    let Some(Value::Array(children)) = entries.get("children") else {
        return wrong("children", "must be the parts to add, as a list".to_owned());
    };
    let missing = |path: &str, problem: String| {
        if optional {
            Ok(Some(format!("skipped: {problem}")))
        } else {
            wrong(path, problem)
        }
    };
    let Some(written) = interface.screens.get(&to) else {
        return missing("to", format!("there is no screen {to}"));
    };
    let mut screen = json(written)?;
    let target = match entries.get("into") {
        None => &mut screen,
        Some(Value::String(name)) => match panel_named(&mut screen, name) {
            Some(panel) => panel,
            None => {
                return missing(
                    "into",
                    format!("the screen {to} has no panel named {name:?}"),
                );
            }
        },
        Some(_) => return wrong("into", "must be the name of a panel".to_owned()),
    };
    let Value::Object(target) = target else {
        return wrong("into", "there is no place to add to".to_owned());
    };
    match target
        .entry("children")
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        Value::Array(there) => there.extend(children.iter().cloned()),
        _ => return wrong("into", "there is no list to add to".to_owned()),
    }
    let (_, compact) = screen_of_value(screen, live)?;
    interface.screens.insert(to, compact);
    Ok(None)
}

/// Every screen a button opens is there and is one a window can show. Looked at once all the packs are in, so that a
/// pack may open a screen of a later one's.
pub(crate) fn check_openings(interface: &InterfaceFiles, errors: &mut Vec<PackError>) {
    let Ok(read) = read_interface(interface) else {
        return; // (what cannot be read has been told, file by file)
    };
    for (id, file) in &read.screens {
        for does in file.does.values() {
            let ui::Does::Open(target) = does else {
                continue;
            };
            let problem = match read.screens.get(target) {
                None => format!(
                    "a button must open a screen that there is, and there is no screen {target}"
                ),
                Some(other) if other.shown_always || !other.is_for_a_window() => {
                    format!(
                        "a button must open a screen that a player opens, and {target} is not one"
                    )
                }
                Some(_) => continue,
            };
            errors.push(PackError {
                file: id.to_string(),
                path: String::new(),
                message: problem,
            });
        }
    }
}

/// Applies a pack's additions, once every pack's screens are in.
pub(crate) fn add_additions(
    interface: &mut InterfaceFiles,
    raw: &RawPack,
    allowed: &dyn Fn(&str) -> bool,
    live: &[LiveValue],
    warnings: &mut Vec<String>,
    errors: &mut Vec<PackError>,
) {
    for (label, file) in files_of(&raw.screen_additions, &raw.folder, "screen_additions") {
        match apply_addition(interface, &file.text, allowed, live) {
            Ok(None) => {}
            Ok(Some(warning)) => warnings.push(format!("{label}: {warning}")),
            Err((path, message)) => errors.push(PackError {
                file: label,
                path,
                message,
            }),
        }
    }
}

fn not_allowed(namespace: &str) -> String {
    format!(
        "\"{namespace}\" is a namespace this pack does not depend on (add it to \"depends_on\" in pack.json)"
    )
}

fn files_of<'a>(raw: &'a [RawFile], pack: &str, folder: &str) -> Vec<(String, &'a RawFile)> {
    let mut files: Vec<(String, &RawFile)> = raw
        .iter()
        .map(|file| (format!("{pack}/{folder}/{}.json", file.name), file))
        .collect();
    files.sort_by(|first, second| first.1.name.cmp(&second.1.name));
    files
}

/// Adds a pack's screens and looks. `allowed` are the namespaces the pack may speak of: its own and those it depends
/// on.
pub(crate) fn add_pack(
    interface: &mut InterfaceFiles,
    pack_id: &str,
    raw: &RawPack,
    allowed: &dyn Fn(&str) -> bool,
    live: &[LiveValue],
    warnings: &mut Vec<String>,
    errors: &mut Vec<PackError>,
) {
    let mut problem = |file: &str, path: String, message: String| {
        errors.push(PackError {
            file: file.to_owned(),
            path,
            message,
        });
    };
    for (label, file) in files_of(&raw.screens, &raw.folder, "screens") {
        let Some(id) = screen_id(pack_id, &file.name) else {
            problem(&label, String::new(), "the name of this file must be the name of a screen: lowercase letters, digits and _".to_owned());
            continue;
        };
        if !allowed(id.namespace()) {
            problem(&label, String::new(), not_allowed(id.namespace()));
            continue;
        }
        match screen(&file.text, live) {
            Ok((_, compact)) => {
                if interface.screens.insert(id.clone(), compact).is_some() {
                    warnings.push(format!("{label}: replaces the screen {id}"));
                }
            }
            Err((path, message)) => problem(&label, path, message),
        }
    }
    if interface.screens.len() > MAXIMUM_SCREENS {
        problem(
            &raw.folder,
            String::new(),
            format!("a world must have at most {MAXIMUM_SCREENS} screens"),
        );
    }
    for (label, file) in files_of(&raw.styles, &raw.folder, "styles") {
        match styles(&file.text) {
            Ok((said, compact)) => {
                let foreign = said
                    .names()
                    .filter(|name| !Style::ALL.iter().any(|style| style.name() == *name))
                    .filter_map(|name| name.split_once(':'))
                    .find(|(namespace, _)| !allowed(namespace));
                match foreign {
                    Some((namespace, _)) => {
                        problem(&label, String::new(), not_allowed(namespace));
                    }
                    None => interface.styles.push(compact),
                }
            }
            Err((path, message)) => problem(&label, path, message),
        }
    }
    add_languages(interface, raw, allowed, errors);
}

/// Adds a pack's translations to what is there: a later pack's word for a key replaces an earlier one's.
fn add_languages(
    interface: &mut InterfaceFiles,
    raw: &RawPack,
    allowed: &dyn Fn(&str) -> bool,
    errors: &mut Vec<PackError>,
) {
    for (label, file) in files_of(&raw.languages, &raw.folder, "languages") {
        let mut problem = |path: &str, message: String| {
            errors.push(PackError {
                file: label.clone(),
                path: path.to_owned(),
                message,
            });
        };
        if !is_language(&file.name) {
            problem(
                "",
                "the name of this file must be a language, as de or pt_br is".to_owned(),
            );
            continue;
        }
        let entries = match json(&file.text) {
            Ok(Value::Object(entries)) => entries,
            Ok(_) => {
                problem("", "must be a dictionary of translations by key".to_owned());
                continue;
            }
            Err((path, message)) => {
                problem(&path, message);
                continue;
            }
        };
        for (key, translation) in &entries {
            let Ok(key_id) = key.parse::<NamespacedId>() else {
                problem(key, "a key must be an identifier like pack:name".to_owned());
                continue;
            };
            if !allowed(key_id.namespace()) {
                problem(key, not_allowed(key_id.namespace()));
                continue;
            }
            match translation.as_str() {
                Some(translation) if translation.chars().count() <= ui::MAXIMUM_TEXT_CHARACTERS => {
                    interface
                        .languages
                        .entry(file.name.clone())
                        .or_default()
                        .insert(key_id, translation.to_owned());
                }
                _ => problem(
                    key,
                    format!(
                        "a translation must be a text of at most {} letters",
                        ui::MAXIMUM_TEXT_CHARACTERS
                    ),
                ),
            }
        }
    }
    let translations: usize = interface.languages.values().map(BTreeMap::len).sum();
    if interface.languages.len() > MAXIMUM_LANGUAGES || translations > MAXIMUM_TRANSLATIONS {
        errors.push(PackError {
            file: raw.folder.clone(),
            path: String::new(),
            message: format!(
                "there are more translations than a world may have: at most {MAXIMUM_LANGUAGES} languages and {MAXIMUM_TRANSLATIONS} translations"
            ),
        });
    }
}

/// The screens and looks of the pack a game carries in itself. A fault in them is the program's own and stops it.
///
/// # Panics
/// On any fault.
pub fn builtin_interface(raw: &RawPack, live_values: &[LiveValue]) -> InterfaceFiles {
    let mut interface = InterfaceFiles::default();
    let (mut warnings, mut errors) = (Vec::new(), Vec::new());
    let own = |namespace: &str| namespace == raw.folder;
    add_pack(
        &mut interface,
        &raw.folder,
        raw,
        &own,
        live_values,
        &mut warnings,
        &mut errors,
    );
    add_additions(
        &mut interface,
        raw,
        &own,
        live_values,
        &mut warnings,
        &mut errors,
    );
    assert!(
        errors.is_empty() && warnings.is_empty(),
        "the screens of the built-in pack {} are wrong: {errors:?} {warnings:?}",
        raw.folder
    );
    interface
}

/// The folders a player's own interface folder may have.
const OWN_FOLDERS: [&str; 4] = ["screens", "screen_additions", "styles", "languages"];
/// The namespace of a player's own new screens: `screens/guide.json` is `my:guide`.
pub const OWN_NAMESPACE: &str = "my";

/// The files of a player's own interface folder over `base`, what the server sends. It is the player's own window, so
/// they may change anything the format draws, of any namespace; nothing they add can send a command without the window's
/// question. The error is every problem, each with its file; then nothing of the folder is used.
pub fn own_interface(
    folder: &Path,
    base: &InterfaceFiles,
    live: &[LiveValue],
) -> Result<(InterfaceFiles, Vec<String>), Vec<PackError>> {
    let raw = crate::directory::read_interface_folder(folder, &OWN_FOLDERS)?;
    let anyone = |_: &str| true;
    let (mut warnings, mut errors) = (Vec::new(), Vec::new());
    let mut interface = base.clone();
    add_pack(
        &mut interface,
        OWN_NAMESPACE,
        &raw,
        &anyone,
        live,
        &mut warnings,
        &mut errors,
    );
    add_additions(
        &mut interface,
        &raw,
        &anyone,
        live,
        &mut warnings,
        &mut errors,
    );
    if errors.is_empty() {
        check_openings(&interface, &mut errors);
    }
    if errors.is_empty() {
        Ok((interface, warnings))
    } else {
        Err(errors)
    }
}
