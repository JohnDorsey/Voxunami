//! The ids of materials, the hints for one typed wrongly, their blocks and the pictures a client draws for them.

use game_shell::{GameContent, PackageData};
use namespaced_id::NamespacedId;
use secret_derivation::WorldSecret;

use super::*;
use crate::content::CaveContent;
use crate::items::PLACEABLE;

fn id(text: &str) -> NamespacedId {
    text.parse().expect("a valid identifier")
}

const DIGITS_32: &str = "0123456789abcdef0123456789abcdef";

fn material() -> NamespacedId {
    id(&format!("voxunami_cave:m{DIGITS_32}"))
}

#[test]
fn a_material_is_this_namespace_an_m_and_32_hexadecimal_digits() {
    assert!(is_material(&material()));
    for not_one in [
        format!("voxunami_cave:{DIGITS_32}"),
        format!("voxunami_cave:n{DIGITS_32}"),
        format!("voxunami_cave:m{}", &DIGITS_32[1..]),
        format!("voxunami_cave:m{DIGITS_32}0"),
        format!("voxunami_cave:m{}g", &DIGITS_32[1..]),
        format!("other_pack:m{DIGITS_32}"),
        "voxunami_cave:m".to_owned(),
        "base_blocks:stone".to_owned(),
    ] {
        // (One whose name starts with a digit is no identifier at all, which is why a material's id has its m.)
        assert!(
            !not_one
                .parse::<NamespacedId>()
                .is_ok_and(|identifier| is_material(&identifier)),
            "{not_one}"
        );
    }
}

#[test]
fn what_the_derivation_from_a_worlds_secret_makes_for_this_generator_is_a_material_here() {
    // The two are written apart and must agree on what an id looks like.
    let keys = WorldSecret::from_bytes([7; 32]).material_keys();
    for slot in 0..20 {
        let derived = keys.material_id(&id("voxunami_cave:materials"), &id("a:planet"), slot);
        assert!(is_material(&derived), "{derived}");
    }
}

#[test]
fn a_hint_says_what_is_wrong_and_what_an_id_looks_like() {
    let shape = "voxunami_cave:m and 32 hexadecimal digits";
    for (typed, wrong) in [
        ("", "no id was given"),
        ("stone", "stone has no namespace"),
        (
            DIGITS_32,
            "the digits have no namespace and no m in front of them",
        ),
        (
            &format!("m{DIGITS_32}"),
            "has no namespace in front: voxunami_cave:",
        ),
        (
            &format!("voxunami_cave:{DIGITS_32}"),
            "the digits have no m in front of them",
        ),
        ("voxunami_cave:m12AB", "an id has small letters only"),
        (
            "voxunami_cave:m123",
            "3 hexadecimal digits follow the m, not 32",
        ),
        (
            &format!("voxunami_cave:m{DIGITS_32}ff"),
            "34 hexadecimal digits follow the m, not 32",
        ),
        (
            &format!("voxunami_cave:m{}x", &DIGITS_32[1..]),
            "x is not a hexadecimal digit",
        ),
        (
            &format!("other_pack:m{DIGITS_32}"),
            "no material generator is called other_pack",
        ),
        ("base_blocks:stne", "there is no block base_blocks:stne"),
        (
            "voxunami_cave:chair",
            "there is no block voxunami_cave:chair",
        ),
        ("one two", "an id is one word"),
    ] {
        let said = hint(typed);
        assert!(said.contains(wrong), "{typed:?}: {said}");
        assert!(said.contains(shape), "{typed:?}: {said}");
        assert!(said.contains(EXAMPLE), "{typed:?}: {said}");
        assert!(said.contains("base_blocks:stone"), "{typed:?}: {said}");
    }
}

#[test]
fn the_example_of_a_hint_is_itself_a_material() {
    assert!(is_material(&id(EXAMPLE)));
}

#[test]
fn a_materials_block_is_a_whole_opaque_cube_that_can_be_placed_and_gives_no_light() {
    let block = block_definition();
    let placeable = id(PLACEABLE.id());
    assert_eq!(block.property_value(&placeable, None, 0), 1);
    assert_eq!(block.state_count(), 1);
    assert!(!block.sight_through && !block.light_through);
    // Nothing of its look is the server's.
    assert_eq!((block.texture(), block.pictures()), (None, None));
    // No properties but that it can be placed: no light, and nothing hidden is in what a client is sent.
    assert_eq!(block, {
        let mut plain = block_models::BlockDefinition::cube(block.color);
        plain.set_property_value(placeable, None, 1);
        plain
    });
}

/// Cave's package with these materials defined in it.
fn package_with(materials: &[NamespacedId]) -> PackageData {
    let mut content = CaveContent::new();
    assert_eq!(content.define_blocks(materials), materials.len());
    content.package_data()
}

#[test]
fn a_client_draws_every_material_on_all_faces_and_takes_the_average_for_its_flat_colour() {
    let materials = [material(), id(&format!("voxunami_cave:m{:032x}", 5))];
    let sent = package_with(&materials);
    let mut drawn = sent.clone();
    draw_pictures(&mut drawn, &MaterialTraits::new());
    for identifier in &materials {
        let number = drawn.raw_of(identifier).expect("it is listed") as usize;
        let block = drawn.blocks[number].1.as_ref().expect("it is defined");
        let pictures = block.pictures().expect("it is drawn");
        // Its pictures go by its own id, so that a texture pack can give this one material a look.
        assert_eq!(block.texture(), Some(identifier));
        assert_eq!(pictures.top, pictures.side);
        assert_eq!(pictures.top, pictures.bottom);
        let tile = &drawn.tile_classes[pictures.top.class()][pictures.top.layer()];
        assert_eq!(*tile, look::Look::of(identifier).picture());
        assert_eq!(Some(block.color), data_packs::average_color(&[(tile, 1)]));
    }
    // The other blocks are as they were sent, and so are their pictures.
    for (index, (identifier, definition)) in drawn.blocks.iter().enumerate() {
        if !is_material(identifier) {
            assert_eq!(definition, &sent.blocks[index].1, "{identifier}");
        }
    }
    for (drawn_class, sent_class) in drawn.tile_classes.iter().zip(&sent.tile_classes) {
        assert_eq!(&drawn_class[..sent_class.len()], &sent_class[..]);
    }
    // A table can be made of it, and drawing again changes nothing.
    drawn.block_table().expect("the blocks make a table");
    let mut again = drawn.clone();
    draw_pictures(&mut again, &MaterialTraits::new());
    assert_eq!(again, drawn);
}

#[test]
fn a_material_whose_traits_were_told_is_drawn_with_them_and_another_from_its_id() {
    let told = material();
    let untold = id(&format!("voxunami_cave:m{:032x}", 5));
    let sent = package_with(&[told.clone(), untold.clone()]);
    let given = traits::VisibleTraits {
        color_family: traits::ColorFamily::new(true, true, 9),
        metal: true,
        roughness: 30,
    };
    let mut drawn = sent.clone();
    draw_pictures(
        &mut drawn,
        &MaterialTraits::from([(told.clone(), given.to_message())]),
    );
    let drawn_of = |identifier: &NamespacedId| {
        let number = drawn.raw_of(identifier).expect("it is listed") as usize;
        let block = drawn.blocks[number].1.as_ref().expect("it is defined");
        let place = block.pictures().expect("it is drawn").top;
        (
            block.color,
            &drawn.tile_classes[place.class()][place.layer()],
        )
    };
    let (color, tile) = drawn_of(&told);
    assert_eq!(*tile, look::Look::of(&told).picture_with(&given));
    assert_eq!(Some(color), data_packs::average_color(&[(tile, 1)]));
    assert!(tile.specular().is_some());
    let (_, plain) = drawn_of(&untold);
    assert_eq!(*plain, look::Look::of(&untold).picture());
    // Told while the world is drawn, it is only drawn again: the meshes there are stay.
    let mut before = sent.clone();
    draw_pictures(&mut before, &MaterialTraits::new());
    let (before, after) = (
        before.block_table().expect("a table"),
        drawn.block_table().expect("a table"),
    );
    assert_ne!(before.palette(), after.palette());
    assert!(after.keeps_the_meshes_of(&before));
    // Traits that say nothing this generator can draw leave the id's own picture.
    let mut other = sent.clone();
    draw_pictures(
        &mut other,
        &MaterialTraits::from([(told.clone(), given.to_message()[..2].to_vec())]),
    );
    let mut plain = sent;
    draw_pictures(&mut plain, &MaterialTraits::new());
    assert_eq!(other, plain);
}

#[test]
fn materials_past_the_pictures_a_renderer_holds_keep_their_colour_and_have_no_picture() {
    let materials: Vec<NamespacedId> = (0..300)
        .map(|n| id(&format!("voxunami_cave:m{n:032x}")))
        .collect();
    let mut drawn = package_with(&materials);
    let before: usize = drawn.tile_classes.iter().map(Vec::len).sum();
    draw_pictures(&mut drawn, &MaterialTraits::new());
    let pictured = materials
        .iter()
        .filter(|identifier| {
            let number = drawn.raw_of(identifier).unwrap() as usize;
            drawn.blocks[number]
                .1
                .as_ref()
                .unwrap()
                .pictures()
                .is_some()
        })
        .count();
    assert_eq!(pictured, 256 - before);
    // The last has no picture but has the colour its picture would give.
    let last = materials.last().unwrap();
    let block = drawn.blocks[drawn.raw_of(last).unwrap() as usize]
        .1
        .as_ref()
        .unwrap();
    let tile = look::Look::of(last).picture();
    assert_eq!(Some(block.color), data_packs::average_color(&[(&tile, 1)]));
}
