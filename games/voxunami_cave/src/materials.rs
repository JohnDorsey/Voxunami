//! The materials of Cave (`docs/specs/procedural-materials-spec.md`, section 10): what their ids look like, the block a server makes of one
//! and the pictures a client draws for them. A material is **a block with a string id**; its look comes from the id alone, so a server sends
//! no picture and no colour of it.
//!
//! What is here is the prototype: a material comes into being as one of a planet's (`game_shell::place_planet_materials`) or through the development command
//! `/dev_discover_material`, which makes one of any id of the right shape. It has a look and, if it is a planet's or has a record, what [`properties`] draws.

pub mod look;
pub mod properties;
pub mod traits;

use block_models::{BlockDefinition, FacePictures};
use game_shell::{MaterialTraits, PackageData};
use namespaced_id::NamespacedId;
use world_storage::{GeneratorVersion, MaterialGenerator};

use crate::items::PLACEABLE;

/// The namespace of the ids of materials: that of the pack whose generator makes them. Cave's own is the only one.
pub const GENERATOR: &str = "voxunami_cave";
/// The hexadecimal digits after the `m` of a material's id.
pub const DIGITS: usize = 32;
/// An id of a material, to show what one looks like.
pub const EXAMPLE: &str = "voxunami_cave:m0123456789abcdef0123456789abcdef";

/// The generator of materials a planet of Cave is given: the prototype, whose looks are drawn by [`look`]. Its name's namespace is that of the ids it makes.
pub fn generator() -> MaterialGenerator {
    MaterialGenerator {
        name: format!("{GENERATOR}:material_prototype")
            .parse()
            .expect("a constant identifier is valid"),
        version: GeneratorVersion {
            major: 0,
            minor: 1,
            patch: 0,
        },
    }
}

/// The colour a server gives a material's block: nobody sees it, since a client puts the average of the picture it draws in its place.
const NOT_YET_DRAWN: [f32; 3] = [0.5; 3];

fn is_hexadecimal(character: char) -> bool {
    matches!(character, '0'..='9' | 'a'..='f')
}

/// Whether this is the id of a material: `voxunami_cave:m` and 32 hexadecimal digits in small letters.
pub fn is_material(identifier: &NamespacedId) -> bool {
    identifier.namespace() == GENERATOR
        && identifier
            .name()
            .strip_prefix('m')
            .is_some_and(|digits| digits.len() == DIGITS && digits.chars().all(is_hexadecimal))
}

/// For whoever typed `typed` where an id was wanted and it is neither a block's nor a material's: what is wrong with it and what an id looks
/// like.
pub fn hint(typed: &str) -> String {
    format!(
        "{}. A material's id is {GENERATOR}:m and {DIGITS} hexadecimal digits (0-9, a-f), such as {EXAMPLE}; the id of a block you can \
         place works too, such as base_blocks:stone",
        what_is_wrong(typed)
    )
}

fn what_is_wrong(typed: &str) -> String {
    let all_digits = |text: &str| text.len() == DIGITS && text.chars().all(is_hexadecimal);
    if typed.is_empty() {
        return "no id was given".to_owned();
    }
    if typed.contains(char::is_whitespace) {
        return "an id is one word".to_owned();
    }
    if typed.contains(char::is_uppercase) {
        return "an id has small letters only".to_owned();
    }
    let Some((namespace, name)) = typed.split_once(':') else {
        if all_digits(typed) {
            return "the digits have no namespace and no m in front of them".to_owned();
        }
        if typed.strip_prefix('m').is_some_and(all_digits) {
            return format!("{typed} has no namespace in front: {GENERATOR}:{typed}");
        }
        return format!("{typed} has no namespace: an id is namespace:name");
    };
    let after_m = name.strip_prefix('m');
    if namespace != GENERATOR {
        return if after_m.is_some_and(all_digits) {
            format!("no material generator is called {namespace}; the one there is is {GENERATOR}")
        } else {
            format!("there is no block {typed}")
        };
    }
    if all_digits(name) {
        return "the digits have no m in front of them".to_owned();
    }
    // An m and something that was meant as digits: mostly digits.
    if let Some(digits) = after_m {
        let wrong = digits.chars().find(|character| !is_hexadecimal(*character));
        let right = digits.chars().filter(|c| is_hexadecimal(*c)).count();
        match wrong {
            None if !digits.is_empty() => {
                return format!(
                    "{} hexadecimal digits follow the m, not {DIGITS}",
                    digits.len()
                );
            }
            Some(character) if right * 2 > digits.chars().count() => {
                return format!("{character} is not a hexadecimal digit");
            }
            _ => {}
        }
    }
    format!("there is no block {typed}")
}

/// The block of a material as the server has it: a whole cube that can be placed. It says nothing of how the material looks, which each
/// client draws, and nothing of what it is like (its [`properties`] are kept beside the definition, on the server, and it gives no light: no
/// generated material does until the owner says otherwise).
pub fn block_definition() -> BlockDefinition {
    let placeable: NamespacedId = PLACEABLE
        .id()
        .parse()
        .expect("a property key is an identifier");
    let mut block = BlockDefinition::cube(NOT_YET_DRAWN);
    block.set_property_value(placeable, None, 1);
    block
}

/// Draws the picture of every material of a package that has none (a pack may give one its own), puts it on every face, and makes the
/// average of it the material's flat colour, which is what is seen from far off and in the hotbar. A material past the pictures a renderer
/// holds has the colour alone. One whose visible traits are in `traits` is drawn with them, and another from its id alone.
pub fn draw_pictures(package: &mut PackageData, traits: &MaterialTraits) {
    for index in 0..package.blocks.len() {
        let (identifier, definition) = &package.blocks[index];
        let wanted = is_material(identifier)
            && definition
                .as_ref()
                .is_some_and(|block| block.pictures().is_none());
        if !wanted {
            continue;
        }
        let identifier = identifier.clone();
        let look = look::Look::of(&identifier);
        let told = traits
            .get(&identifier)
            .and_then(|told| traits::VisibleTraits::from_message(told));
        let tile = match told {
            Some(told) => look.picture_with(&told),
            None => look.picture(),
        };
        let color =
            data_packs::average_color(&[(&tile, 1)]).expect("a material's picture is opaque");
        let place = package.add_picture(tile);
        let block = package.blocks[index]
            .1
            .as_mut()
            .expect("found to be defined");
        block.set_color(color);
        if let Some(place) = place {
            // Its pictures go by its own id, which is the name a texture pack would give a file of its own for it.
            block.set_texture(Some(identifier));
            block.set_pictures(Some(FacePictures {
                top: place,
                side: place,
                bottom: place,
            }));
        }
    }
}

#[cfg(test)]
mod tests;
