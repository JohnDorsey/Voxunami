//! The screens and looks of a game and its packs (`docs/specs/pack-screens-spec.md`): read from their JSON files,
//! checked, and kept as text, which is what the content package carries to clients. The client reads the same text with
//! the same reader.

use std::collections::{BTreeMap, BTreeSet};

use namespaced_id::NamespacedId;
use serde_json::Value;
use ui::{Data, Interface, ScreenFile, Style, Styles};

use crate::error::PackError;
use crate::load::{RawFile, RawPack};

/// The most screens one world may have.
pub const MAXIMUM_SCREENS: usize = 256;

/// The files of the interface as they were understood, written compactly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterfaceFiles {
    pub screens: BTreeMap<NamespacedId, String>,
    /// The files of looks, in the order they apply: a later one changes what an earlier one said.
    pub styles: Vec<String>,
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
fn screen(text: &str) -> Result<(ScreenFile, String), (String, String)> {
    let value = json(text)?;
    let file = ScreenFile::read(&data_of(&value)).map_err(|error| (error.path, error.problem))?;
    Ok((file, value.to_string()))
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
        let (file, _) = screen(text).map_err(|error| said(id.as_str(), error))?;
        interface.screens.insert(id.clone(), file);
    }
    for text in &files.styles {
        let (more, _) = styles(text).map_err(|error| said("a file of looks", error))?;
        interface.styles.extend(&more);
    }
    Ok(interface)
}

/// The screen a file's name says: `hotbar` is the pack's own, `voxunami_cave/hotbar` another's.
fn screen_id(pack: &str, name: &str) -> Option<NamespacedId> {
    let (namespace, name) = name.split_once('/').unwrap_or((pack, name));
    NamespacedId::new(namespace, name).ok()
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
    allowed: &BTreeSet<String>,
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
    let not_allowed = |namespace: &str| {
        format!(
            "\"{namespace}\" is a namespace this pack does not depend on (add it to \"depends_on\" in pack.json)"
        )
    };
    for (label, file) in files_of(&raw.screens, &raw.folder, "screens") {
        let Some(id) = screen_id(pack_id, &file.name) else {
            problem(&label, String::new(), "the name of this file is not the name of a screen: lowercase letters, digits and _".to_owned());
            continue;
        };
        if !allowed.contains(id.namespace()) {
            problem(&label, String::new(), not_allowed(id.namespace()));
            continue;
        }
        match screen(&file.text) {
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
            format!("there are more screens than a world may have: at most {MAXIMUM_SCREENS}"),
        );
    }
    for (label, file) in files_of(&raw.styles, &raw.folder, "styles") {
        match styles(&file.text) {
            Ok((said, compact)) => {
                let foreign = said
                    .names()
                    .filter(|name| !Style::ALL.iter().any(|style| style.name() == *name))
                    .filter_map(|name| name.split_once(':'))
                    .find(|(namespace, _)| !allowed.contains(*namespace));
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
}

/// The screens and looks of the pack a game carries in itself. A fault in them is the program's own and stops it.
///
/// # Panics
/// On any fault.
pub fn builtin_interface(raw: &RawPack) -> InterfaceFiles {
    let mut interface = InterfaceFiles::default();
    let (mut warnings, mut errors) = (Vec::new(), Vec::new());
    let own = BTreeSet::from([raw.folder.clone()]);
    add_pack(
        &mut interface,
        &raw.folder,
        raw,
        &own,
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
