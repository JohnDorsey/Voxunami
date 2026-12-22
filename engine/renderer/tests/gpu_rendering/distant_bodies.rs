//! Bodies too far off for their ground to be drawn, painted on the sky: how big, where, lit from where, and what hides them.

use renderer::DistantBody;

use super::*;

/// Ahead of a camera that looks along -z, to its right and to its left.
const AHEAD: Vec3 = Vec3::NEG_Z;

/// A red body ahead, `radius` radians across the half of it, lit from straight behind the eye.
fn red_body(radius: f32) -> DistantBody {
    DistantBody {
        direction: AHEAD.to_array(),
        angular_radius: radius,
        color: [1.0, 0.0, 0.0],
        shines: false,
        toward_light: (-AHEAD).to_array(),
    }
}

/// A black sky with these bodies in it, seen from the eye of the sky tests looking along `direction`.
fn picture_of(
    renderer: &mut VoxelRenderer,
    bodies: &[DistantBody],
    direction: Vec3,
) -> (Vec<u8>, Camera) {
    renderer.set_atmosphere(heavens_atmosphere(renderer::Heavens::default()));
    renderer.set_distant_bodies(bodies);
    sky_picture(renderer, direction)
}

fn lit_pixels(image: &[u8]) -> usize {
    pixels_where(image, |texel| {
        texel[0] > 60 || texel[1] > 60 || texel[2] > 60
    })
}

fn pixels_per_radian(camera: &Camera) -> f64 {
    f64::from(SIZE) / f64::from(camera.vertical_field_of_view)
}

#[test]
fn a_distant_body_is_a_disc_of_its_size_and_colour_where_its_direction_is() {
    let radius = 0.02;
    for context in contexts() {
        let name = adapter_name(&context);
        let mut renderer = new_renderer(&context);
        let (picture, camera) = picture_of(&mut renderer, &[red_body(radius)], AHEAD);
        let middle = pixel(&picture, SIZE / 2, SIZE / 2);
        assert!(
            middle[0] > 245 && middle[1] < 10 && middle[2] < 10,
            "{name}: the middle is {middle:?}"
        );
        let across = f64::from(radius) * pixels_per_radian(&camera);
        let expected = std::f64::consts::PI * across * across;
        let drawn = pixels_where(&picture, |texel| texel[0] > 180);
        assert!(
            (drawn as f64 / expected - 1.0).abs() < 0.2,
            "{name}: {drawn} pixels of the disc, {expected} expected"
        );
        // Black sky beside it, and behind the eye.
        let (beside, _) = picture_of(&mut renderer, &[red_body(radius)], turned_from(AHEAD, 0.2));
        assert_eq!(lit_pixels(&beside), 0, "{name}: beside");
        let (behind, _) = picture_of(&mut renderer, &[red_body(radius)], -AHEAD);
        assert_eq!(lit_pixels(&behind), 0, "{name}: behind");
        // Taken away again, the sky is as it was.
        let (empty, _) = picture_of(&mut renderer, &[], AHEAD);
        assert!(
            empty.chunks(4).all(|texel| texel[..3] == [0, 0, 0]),
            "{name}: a body that was taken away is still there"
        );
    }
}

#[test]
fn a_body_far_too_small_to_be_seen_as_a_disc_is_drawn_as_a_point_of_a_few_pixels() {
    for context in contexts() {
        let name = adapter_name(&context);
        let mut renderer = new_renderer(&context);
        // (A ten thousandth of a radian: a hundredth of a pixel of these pictures.)
        let (picture, _) = picture_of(&mut renderer, &[red_body(1.0e-6)], AHEAD);
        let drawn = lit_pixels(&picture);
        assert!((1..=12).contains(&drawn), "{name}: {drawn} pixels");
        // A point is evenly lit, wherever its light comes from: it does not go out as it turns its night side.
        let mut from_behind = red_body(1.0e-6);
        from_behind.toward_light = AHEAD.to_array();
        let (dark_side, _) = picture_of(&mut renderer, &[from_behind], AHEAD);
        assert_eq!(dark_side, picture, "{name}: a point has no phase");
    }
}

#[test]
fn a_body_that_does_not_shine_is_lit_from_where_its_light_is_and_one_that_shines_is_bright_all_over()
 {
    let radius = 0.05;
    for context in contexts() {
        let name = adapter_name(&context);
        let mut renderer = new_renderer(&context);
        let mut lit_from_the_right = red_body(radius);
        lit_from_the_right.toward_light = [1.0, 0.0, 0.0];
        let (picture, camera) = picture_of(&mut renderer, &[lit_from_the_right], AHEAD);
        let along = (f64::from(radius) * pixels_per_radian(&camera) * 0.7) as u32;
        let right = pixel(&picture, SIZE / 2 + along, SIZE / 2);
        let left = pixel(&picture, SIZE / 2 - along, SIZE / 2);
        assert!(right[0] > 120, "{name}: the lit side is {right:?}");
        assert!(left[0] < 60, "{name}: the dark side is {left:?}");
        let mut shining = lit_from_the_right;
        shining.shines = true;
        let (picture, _) = picture_of(&mut renderer, &[shining], AHEAD);
        for x in [SIZE / 2 - along, SIZE / 2 + along] {
            let texel = pixel(&picture, x, SIZE / 2);
            assert!(texel[0] > 245, "{name}: a shining body at {x} is {texel:?}");
        }
    }
}

#[test]
fn a_small_disc_is_drawn_four_times_its_size_and_no_bigger_than_the_disc_of_the_sun_and_a_shining_one_the_same()
 {
    for context in contexts() {
        let name = adapter_name(&context);
        let mut renderer = new_renderer(&context);
        for (radius, drawn_as) in [
            // (The moon and the sun from the earth are about this.)
            (0.004_f32, 0.016_f32),
            (0.012, renderer::SUN_DISC_RADIUS),
            (0.04, 0.04),
        ] {
            let mut extents = Vec::new();
            for shines in [true, false] {
                let mut body = red_body(radius);
                body.shines = shines;
                let (picture, camera) = picture_of(&mut renderer, &[body], AHEAD);
                if shines {
                    // (Half covered is the edge of the disc, and a shining body is as bright up to it.)
                    let across = f64::from(drawn_as) * pixels_per_radian(&camera);
                    let expected = std::f64::consts::PI * across * across;
                    let drawn = pixels_where(&picture, |texel| texel[0] > 180);
                    assert!(
                        (drawn as f64 / expected - 1.0).abs() < 0.2,
                        "{name}: a body of {radius} radians is {drawn} pixels, {expected} expected"
                    );
                }
                // How wide the middle row of it is, edge and all.
                extents.push(
                    (0..SIZE)
                        .filter(|&x| pixel(&picture, x, SIZE / 2)[0] > 30)
                        .count(),
                );
            }
            // One that does not shine is as big: it only darkens towards its edge.
            assert!(
                extents[0].abs_diff(extents[1]) <= 2,
                "{name}: {radius} radians: {extents:?} pixels wide"
            );
        }
    }
}

#[test]
fn a_body_listed_later_covers_one_listed_before_it() {
    for context in contexts() {
        let name = adapter_name(&context);
        let mut renderer = new_renderer(&context);
        let far = red_body(0.05);
        let mut near = red_body(0.02);
        near.color = [0.0, 1.0, 0.0];
        let (picture, camera) = picture_of(&mut renderer, &[far, near], AHEAD);
        let middle = pixel(&picture, SIZE / 2, SIZE / 2);
        assert!(middle[1] > 245 && middle[0] < 10, "{name}: {middle:?}");
        // (A ball lit from behind the eye darkens towards its edge, so the ring is not as bright as the middle of its body would be.)
        let out = (0.035 * pixels_per_radian(&camera)) as u32;
        let ring = pixel(&picture, SIZE / 2 + out, SIZE / 2);
        assert!(ring[0] > 150 && ring[1] < 10, "{name}: round it {ring:?}");
    }
}

#[test]
fn terrain_in_front_of_a_body_hides_it() {
    for context in contexts() {
        let name = adapter_name(&context);
        let mut renderer = new_renderer(&context);
        let wall: Vec<([u8; 3], u32)> = (0..32u8)
            .flat_map(|x| (0..32u8).map(move |y| ([x, y, 30], RED)))
            .collect();
        place_voxels(&mut renderer, ORIGIN_BRICK, &wall);
        let mut green = red_body(0.05);
        green.color = [0.0, 1.0, 0.0];
        let (without, _) = picture_of(&mut renderer, &[], AHEAD);
        let (with, _) = picture_of(&mut renderer, &[green], AHEAD);
        assert_eq!(with, without, "{name}: the wall hides the body");
    }
}
