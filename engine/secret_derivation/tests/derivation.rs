//! What `docs/specs/procedural-materials-spec.md` (section 2) asks of the ids and draws that come from a world's secret.

use std::collections::HashSet;

use namespaced_id::NamespacedId;
use secret_derivation::{MaterialKeys, SECRET_LENGTH, WorldSecret};

fn named(text: &str) -> NamespacedId {
    text.parse().expect("a valid identifier")
}

/// A secret that is the same in every run: the tests need the same materials twice.
fn secret_bytes(first: u8) -> [u8; SECRET_LENGTH] {
    std::array::from_fn(|index| first.wrapping_add(index as u8))
}

fn keys_of(first: u8) -> MaterialKeys {
    WorldSecret::from_bytes(secret_bytes(first)).material_keys()
}

fn generator() -> NamespacedId {
    named("rocks:granites")
}

fn planet() -> NamespacedId {
    named("voxunami_cave:planet")
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn a_material_id_is_the_generators_pack_and_m_and_32_hexadecimal_digits() {
    let material = keys_of(1).material_id(&generator(), &planet(), 3);

    assert_eq!(material.namespace(), "rocks");
    let digits = material.name().strip_prefix('m').expect("it starts with m");
    assert_eq!(digits.len(), 32);
    assert!(
        digits
            .chars()
            .all(|digit| matches!(digit, '0'..='9' | 'a'..='f')),
        "{digits}"
    );
}

#[test]
fn the_same_secret_planet_and_slot_give_the_same_material() {
    assert_eq!(
        keys_of(1).material_id(&generator(), &planet(), 3),
        keys_of(1).material_id(&generator(), &planet(), 3),
    );
}

#[test]
fn a_chosen_seed_stands_for_the_same_secret_in_every_version_of_the_program() {
    let secret = WorldSecret::from_chosen_seed("quartz");
    // Pinned: if this moves, every seed anybody wrote down stands for other materials.
    assert_eq!(
        hexadecimal(&secret.fingerprint()),
        "85f9596b33f0a52c9080cd39128efd991f48a03d132c97e879ff221effec1878"
    );
    assert_ne!(
        WorldSecret::from_chosen_seed("Quartz").fingerprint(),
        secret.fingerprint()
    );
}

#[test]
fn every_input_changes_the_material() {
    let digits = |keys: u8, generator: &str, planet: &str, slot: u32| {
        keys_of(keys)
            .material_id(&named(generator), &named(planet), slot)
            .name()
            .to_owned()
    };
    // The digits alone are compared: a different pack is a different id by its namespace, which would hide digits that did not move.
    let all = [
        digits(1, "rocks:granites", "cave:planet", 3),
        digits(2, "rocks:granites", "cave:planet", 3),
        digits(1, "stones:granites", "cave:planet", 3),
        digits(1, "rocks:basalts", "cave:planet", 3),
        digits(1, "rocks:granites", "game:planet", 3),
        digits(1, "rocks:granites", "cave:moon", 3),
        digits(1, "rocks:granites", "cave:planet", 4),
        digits(1, "rocks:granites", "cave:planet", 3 + (1 << 24)),
    ];

    assert_eq!(
        all.iter().collect::<HashSet<_>>().len(),
        all.len(),
        "{all:?}"
    );
}

#[test]
fn inputs_that_read_alike_when_joined_end_to_end_are_different_materials() {
    // "a:bc" then "d:e" and "a:b" then "cd:e" are the same letters in the same order.
    assert_ne!(
        keys_of(1).material_id(&named("a:bc"), &named("d:e"), 0),
        keys_of(1).material_id(&named("a:b"), &named("cd:e"), 0),
    );
}

#[test]
fn ten_thousand_slots_of_ten_planets_give_ten_thousand_materials() {
    let keys = keys_of(1);
    let materials: HashSet<NamespacedId> = (0..10)
        .flat_map(|number| {
            let planet = named(&format!("cave:planet_{number}"));
            let keys = &keys;
            (0..1_000).map(move |slot| keys.material_id(&generator(), &planet, slot))
        })
        .collect();

    assert_eq!(materials.len(), 10_000);
}

#[test]
fn each_property_and_visible_trait_of_each_material_is_drawn_apart() {
    let keys = keys_of(1);
    let mut draws = Vec::new();
    for slot in 0..3 {
        let material = keys.material_draws(&keys.material_id(&generator(), &planet(), slot));
        for name in ["engine:density", "engine:friction", "engine:glow"] {
            // The same name as a property and as a visible trait is two draws.
            draws.push(material.property(&named(name)));
            draws.push(material.visible_trait(&named(name)));
        }
    }

    assert_eq!(draws.iter().collect::<HashSet<_>>().len(), 18);
}

#[test]
fn a_draw_comes_out_the_same_every_time_and_differs_between_secrets() {
    let material = named("rocks:m00000000000000000000000000000000");
    let density = named("engine:density");
    let draw = |keys: u8| keys_of(keys).material_draws(&material).property(&density);

    assert_eq!(draw(1), draw(1));
    assert_ne!(draw(1), draw(2));
}

/// The derivation spelled out a second time with the primitive alone. It is a file format: a change to it changes every material of every world.
#[test]
fn the_derivation_is_the_one_written_down() {
    fn text(into: &mut Vec<u8>, text: &str) {
        into.extend_from_slice(&(text.len() as u32).to_le_bytes());
        into.extend_from_slice(text.as_bytes());
    }
    let secret = secret_bytes(7);
    let id_key = blake3::derive_key("voxunami 2026-11-29 materials: id key", &secret);
    let property_key = blake3::derive_key("voxunami 2026-11-29 materials: property key", &secret);

    let mut origin = Vec::new();
    text(&mut origin, "rocks:granites");
    text(&mut origin, "voxunami_cave:planet");
    origin.extend_from_slice(&0x0102_0304_u32.to_le_bytes());
    let digits = hexadecimal(&blake3::keyed_hash(&id_key, &origin).as_bytes()[..16]);
    let keys = WorldSecret::from_bytes(secret).material_keys();
    let material = keys.material_id(&generator(), &planet(), 0x0102_0304);
    assert_eq!(material.as_str(), format!("rocks:m{digits}"));

    let mut id = Vec::new();
    text(&mut id, material.as_str());
    let value = *blake3::keyed_hash(&property_key, &id).as_bytes();
    let draw = |kind: u8| {
        let mut named_kind = vec![kind];
        text(&mut named_kind, "engine:density");
        *blake3::keyed_hash(&value, &named_kind).as_bytes()
    };
    let draws = keys.material_draws(&material);
    assert_eq!(draws.property(&named("engine:density")), draw(1));
    assert_eq!(draws.visible_trait(&named("engine:density")), draw(2));
}

/// Values written here when the derivation was made, so that a change in anything under it (the primitive, the spelling of an identifier) is seen.
#[test]
fn the_values_of_the_derivation_do_not_move() {
    let keys = keys_of(1);
    let material = keys.material_id(&generator(), &planet(), 3);
    let draws = keys.material_draws(&material);

    assert_eq!(material.as_str(), "rocks:mf2ce78d97c6425390e10941ed853373d");
    assert_eq!(
        hexadecimal(&draws.property(&named("engine:density"))),
        "25f2fef48a9efc3fb9ca9eb4d1f3300a0675038f5403ee89ecdd2ece5e24fbf2"
    );
    assert_eq!(
        hexadecimal(&draws.visible_trait(&named("engine:glow"))),
        "a772ae69d6fcd70b06dcbcdc75ba8ce04f0d7e9335f231cc055ae3c4833971de"
    );
}

#[test]
fn nothing_that_holds_a_secret_shows_it() {
    let secret = WorldSecret::from_bytes(secret_bytes(200));
    let keys = secret.material_keys();
    let draws = keys.material_draws(&named("rocks:m00000000000000000000000000000000"));

    assert_eq!(
        format!("{secret:?} {secret:#?}"),
        "WorldSecret(hidden) WorldSecret(hidden)"
    );
    assert_eq!(format!("{keys:?}"), "MaterialKeys(hidden)");
    assert_eq!(format!("{draws:?}"), "MaterialDraws(hidden)");
}

#[test]
fn a_secret_kept_in_a_file_and_read_back_makes_the_same_materials() {
    let secret = WorldSecret::generate();
    let read_back = WorldSecret::from_bytes(secret.bytes_for_the_private_file());

    assert_eq!(
        secret
            .material_keys()
            .material_id(&generator(), &planet(), 0),
        read_back
            .material_keys()
            .material_id(&generator(), &planet(), 0),
    );
}

#[test]
fn a_generated_secret_is_new_each_time() {
    let secrets: HashSet<[u8; SECRET_LENGTH]> = (0..8)
        .map(|_| WorldSecret::generate().bytes_for_the_private_file())
        .collect();

    assert_eq!(secrets.len(), 8);
    assert!(!secrets.contains(&[0; SECRET_LENGTH]));
}

#[test]
fn a_secrets_fingerprint_tells_it_apart_and_is_not_made_of_its_bytes() {
    let fingerprint = |first: u8| WorldSecret::from_bytes(secret_bytes(first)).fingerprint();

    assert_eq!(fingerprint(1), fingerprint(1));
    assert_ne!(fingerprint(1), fingerprint(2));
    assert_eq!(
        fingerprint(1),
        blake3::derive_key(
            "voxunami 2026-11-29 materials: fingerprint",
            &secret_bytes(1)
        ),
    );
}
