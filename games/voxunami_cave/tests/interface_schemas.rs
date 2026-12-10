//! The screens and looks Cave ships are good by the schemas `pack-schema` writes for Cave: what an author is shown as an
//! example is checked by the same editor tooling they use.

use data_packs::{InterfaceSchemas, interface_schemas};
use serde_json::Value;
use voxunami_cave::content::live_values;

fn files_of(folder: &str) -> Vec<(String, Value)> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let mut found: Vec<(String, Value)> = std::fs::read_dir(directory.join(folder))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                serde_json::from_str(&text).unwrap(),
            )
        })
        .collect();
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found
}

#[test]
fn the_screens_and_looks_cave_ships_are_good_by_the_schemas_written_for_cave() {
    let InterfaceSchemas { screen, style, .. } = interface_schemas(&live_values());
    let screen = jsonschema::validator_for(&screen).unwrap();
    let style = jsonschema::validator_for(&style).unwrap();
    let screens = files_of("screens");
    assert!(screens.len() >= 2, "{screens:?}");
    for (name, file) in &screens {
        let problems: Vec<String> = screen
            .iter_errors(file)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(problems.is_empty(), "screens/{name}: {problems:?}");
    }
    for (name, file) in files_of("styles") {
        let problems: Vec<String> = style
            .iter_errors(&file)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(problems.is_empty(), "styles/{name}: {problems:?}");
    }
}

#[test]
fn a_screen_with_a_mistake_in_it_is_refused_by_the_same_schema() {
    let InterfaceSchemas { screen, .. } = interface_schemas(&live_values());
    let screen = jsonschema::validator_for(&screen).unwrap();
    // (the shipped inventory with a letter dropped from a part's type)
    let (_, mut inventory) = files_of("screens")
        .into_iter()
        .find(|(name, _)| name == "inventory.json")
        .unwrap();
    let text = inventory.to_string().replacen("\"label\"", "\"lable\"", 1);
    inventory = serde_json::from_str(&text).unwrap();
    assert!(!screen.is_valid(&inventory));
}
