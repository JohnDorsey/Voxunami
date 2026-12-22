//! What is painted on the sky for the bodies (planets, moons, stars) whose ground is not drawn: where each is from the camera, how much of the view it takes up, and what
//! lights it (`docs/specs/cosmos-spec.md`). The renderer draws them (`renderer::DistantBody`); this says what there is to draw.

use data_packs::BodyLook;
use renderer::{DistantBody, MAXIMUM_DISTANT_BODIES, srgb_to_linear_color};
use voxel_space::WorldPosition;

/// A body of the level watched, as the client knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Body {
    /// Where its middle is drawn.
    pub centre: WorldPosition,
    /// The radius of the ball that is painted for it, in voxels: one that is ground all through.
    pub radius: f64,
    pub look: BodyLook,
    /// Whether its ground is drawn, so that it is not painted. (It still lights the others if it shines.)
    pub ground_is_drawn: bool,
}

fn unit(vector: [f64; 3]) -> Option<([f64; 3], f64)> {
    let length = libm::sqrt(vector.iter().map(|part| part * part).sum());
    (length > 0.0 && length.is_finite()).then(|| (vector.map(|part| part / length), length))
}

/// The bodies to paint for a camera at `camera`, **farthest first** (the renderer paints a later one over an earlier one), at most [`MAXIMUM_DISTANT_BODIES`] of them: the
/// ones that shine first, then the ones that take up the most of the view. A body that does not shine is lit from the first body that does, wherever that is, and from
/// `otherwise_lit_from` in a level with none. One the camera is inside is left out.
pub(crate) fn to_paint(
    camera: WorldPosition,
    bodies: &[Body],
    otherwise_lit_from: [f32; 3],
) -> Vec<DistantBody> {
    let star = bodies.iter().find(|body| body.look.shines);
    let mut painted: Vec<(f64, DistantBody)> = bodies
        .iter()
        .filter(|body| !body.ground_is_drawn)
        .filter_map(|body| {
            let (direction, distance) = unit(body.centre.relative_to(camera))?;
            if distance <= body.radius {
                return None;
            }
            let toward_light = star
                .and_then(|star| unit(star.centre.relative_to(body.centre)))
                .map_or(otherwise_lit_from, |(toward, _)| {
                    toward.map(|part| part as f32)
                });
            Some((
                distance,
                DistantBody {
                    direction: direction.map(|part| part as f32),
                    angular_radius: libm::asin(body.radius / distance) as f32,
                    color: srgb_to_linear_color(
                        body.look.color.map(|byte| f32::from(byte) / 255.0),
                    ),
                    shines: body.look.shines,
                    toward_light,
                },
            ))
        })
        .collect();
    painted.sort_by(|(_, first), (_, second)| {
        second
            .shines
            .cmp(&first.shines)
            .then(second.angular_radius.total_cmp(&first.angular_radius))
    });
    painted.truncate(MAXIMUM_DISTANT_BODIES);
    painted.sort_by(|(first, _), (second, _)| second.total_cmp(first));
    painted.into_iter().map(|(_, body)| body).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, z: f64) -> WorldPosition {
        WorldPosition::from_voxels([x, y, z])
    }

    fn body(centre: WorldPosition, radius: f64, color: [u8; 3]) -> Body {
        Body {
            centre,
            radius,
            look: BodyLook {
                color,
                shines: false,
            },
            ground_is_drawn: false,
        }
    }

    fn close(found: [f32; 3], expected: [f32; 3]) -> bool {
        found
            .iter()
            .zip(expected)
            .all(|(found, expected)| (found - expected).abs() < 1e-5)
    }

    const ABOVE: [f32; 3] = [0.0, 1.0, 0.0];

    #[test]
    fn a_body_is_where_it_is_from_the_camera_and_takes_up_the_view_its_size_and_distance_say() {
        // A camera a long way from the origin, and a body 2,000 to its east with a radius of 1,000: half of 60 degrees across.
        let camera = at(1.0e11, 5.0, -3.0e10);
        let found = to_paint(
            camera,
            &[body(
                at(1.0e11 + 2_000.0, 5.0, -3.0e10),
                1_000.0,
                [255, 0, 0],
            )],
            ABOVE,
        );
        assert_eq!(found.len(), 1);
        assert!(close(found[0].direction, [1.0, 0.0, 0.0]), "{found:?}");
        assert!((found[0].angular_radius - std::f32::consts::FRAC_PI_6).abs() < 1e-5);
        assert!(close(found[0].color, [1.0, 0.0, 0.0]), "{found:?}");
        assert!(!found[0].shines);
        assert!(close(found[0].toward_light, ABOVE), "{found:?}");
    }

    #[test]
    fn they_are_painted_farthest_first_and_not_one_the_camera_is_in_or_whose_ground_is_drawn() {
        let mut drawn = body(at(0.0, 0.0, -50.0), 10.0, [1, 1, 1]);
        drawn.ground_is_drawn = true;
        let found = to_paint(
            at(0.0, 0.0, 0.0),
            &[
                body(at(100.0, 0.0, 0.0), 1.0, [255, 0, 0]),
                body(at(0.0, 0.0, 5_000.0), 1.0, [0, 255, 0]),
                body(at(0.0, 3.0, 0.0), 10.0, [0, 0, 255]),
                drawn,
                body(at(0.0, -900.0, 0.0), 1.0, [255, 255, 255]),
            ],
            ABOVE,
        );
        let order: Vec<[f32; 3]> = found.iter().map(|body| body.direction).collect();
        assert_eq!(order, [[0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]]);
    }

    #[test]
    fn a_shining_body_lights_the_others_from_where_it_is_even_when_its_own_ground_is_drawn() {
        let mut star = body(at(0.0, 0.0, 1_000.0), 10.0, [255, 255, 200]);
        star.look.shines = true;
        let planet = body(at(1_000.0, 0.0, 1_000.0), 10.0, [9, 9, 9]);
        let found = to_paint(at(0.0, 0.0, 0.0), &[planet, star], ABOVE);
        // The planet is the farther of the two, and is lit from the star, which is to its -x.
        assert!(close(found[0].toward_light, [-1.0, 0.0, 0.0]), "{found:?}");
        assert!(found[1].shines);
        star.ground_is_drawn = true;
        let found = to_paint(at(0.0, 0.0, 0.0), &[planet, star], ABOVE);
        assert_eq!(found.len(), 1);
        assert!(close(found[0].toward_light, [-1.0, 0.0, 0.0]), "{found:?}");
    }

    #[test]
    fn when_there_are_too_many_to_paint_the_smallest_go_and_not_the_shining_one() {
        let mut bodies: Vec<Body> = (1..=MAXIMUM_DISTANT_BODIES + 4)
            .map(|number| body(at(0.0, 0.0, 1_000.0), number as f64, [number as u8, 0, 0]))
            .collect();
        let mut star = body(at(0.0, 0.0, -1.0e9), 1.0, [255, 255, 255]);
        star.look.shines = true;
        bodies.push(star);
        let found = to_paint(at(0.0, 0.0, 0.0), &bodies, ABOVE);
        assert_eq!(found.len(), MAXIMUM_DISTANT_BODIES);
        assert!(found[0].shines, "the farthest is the star: {:?}", found[0]);
        let least = found
            .iter()
            .filter(|body| !body.shines)
            .map(|body| body.angular_radius)
            .fold(f32::INFINITY, f32::min);
        // The five smallest of the others are not there: one for the star and four over.
        assert!(
            (f64::from(least) - libm::asin(6.0 / 1_000.0)).abs() < 1e-6,
            "{least}"
        );
    }
}
