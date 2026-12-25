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
    /// The unit vector its own +y points along, in the world: the axis it turns about.
    pub axis: [f64; 3],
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

/// How near a body must be, in radii over its surface, for the camera to be at a place on it, with a time of day.
const AT_A_PLACE: f64 = 1.0;
/// How near the surface of a star, in radii over it, the light comes from overhead: from the middle of the star it would come from under the feet of whoever stands on it.
const ON_A_STAR: f64 = 0.01;

/// What the star of a level does at the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Starlight {
    /// The unit vector from the camera towards where the light comes from.
    pub direction: [f64; 3],
    /// The time of day where the camera is, by the star over the body under it, from 0 up to 24; or the time the player pinned. None where no body is under the camera, or
    /// the camera is at a pole of one.
    pub hours: Option<f64>,
}

fn dot(first: [f64; 3], second: [f64; 3]) -> f64 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

fn cross(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ]
}

/// The light of the first body that shines, at `camera`; `None` in a level with none. With an hour `pinned`, and a body under the camera, the light is where it would be
/// at that hour over the camera's place: overhead at 12, in the east at 6, in the west at 18 and underfoot at midnight.
pub(crate) fn starlight(
    camera: WorldPosition,
    bodies: &[Body],
    pinned: Option<f64>,
) -> Option<Starlight> {
    let star = bodies.iter().find(|body| body.look.shines)?;
    let (mut direction, distance) = unit(star.centre.relative_to(camera))?;
    if distance <= star.radius * (1.0 + ON_A_STAR) {
        direction = direction.map(|part| -part);
    }
    // The body that does not shine whose surface the camera is nearest, in its radii, and the way up from it.
    let under = bodies
        .iter()
        .filter(|body| !body.look.shines)
        .filter_map(|body| {
            let (up, distance) = unit(camera.relative_to(body.centre))?;
            let over = (distance - body.radius) / body.radius;
            (over < AT_A_PLACE).then_some((over, up, body.axis))
        })
        .min_by(|(first, ..), (second, ..)| first.total_cmp(second));
    let Some((_, up, axis)) = under else {
        return Some(Starlight {
            direction,
            hours: None,
        });
    };
    // (East is the way the ground goes. A body that turns the other way has its morning in the west, and this does not know which way it turns: the hours go backwards
    // there.)
    let east = unit(cross(axis, up)).filter(|(_, length)| *length > 1.0e-3);
    if let Some(hours) = pinned {
        let (east, _) = east
            .or_else(|| unit(cross([1.0, 0.0, 0.0], up)))
            .or_else(|| unit(cross([0.0, 0.0, 1.0], up)))?;
        let angle = (hours - 12.0) / 24.0 * std::f64::consts::TAU;
        let (sine, cosine) = (libm::sin(angle), libm::cos(angle));
        return Some(Starlight {
            direction: std::array::from_fn(|part| up[part] * cosine - east[part] * sine),
            hours: Some(hours),
        });
    }
    // The angle about the axis from where the star is to where the camera is: none at noon.
    let hours = east.map(|_| {
        let across = |vector: [f64; 3]| {
            std::array::from_fn(|part| vector[part] - axis[part] * dot(vector, axis))
        };
        let (of_the_star, of_the_place) = (across(direction), across(up));
        let angle = libm::atan2(
            dot(cross(of_the_star, of_the_place), axis),
            dot(of_the_star, of_the_place),
        );
        (12.0 + angle / std::f64::consts::TAU * 24.0).rem_euclid(24.0)
    });
    Some(Starlight { direction, hours })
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
            axis: [0.0, 1.0, 0.0],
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

    fn star(centre: WorldPosition) -> Body {
        let mut star = body(centre, 10.0, [255, 255, 200]);
        star.look.shines = true;
        star
    }

    /// A planet of radius 1,000 at the origin that turns about +y, and a camera on its equator at +x.
    fn on_the_equator(star_at: [f64; 3], pinned: Option<f64>) -> Starlight {
        let [x, y, z] = star_at;
        let planet = body(at(0.0, 0.0, 0.0), 1_000.0, [9, 9, 9]);
        starlight(at(1_001.0, 0.0, 0.0), &[planet, star(at(x, y, z))], pinned)
            .expect("there is a star")
    }

    fn near(found: [f64; 3], expected: [f64; 3]) -> bool {
        found
            .iter()
            .zip(expected)
            .all(|(found, expected)| (found - expected).abs() < 1e-5)
    }

    #[test]
    fn the_light_of_a_level_with_a_star_comes_from_the_star_and_a_level_with_none_has_none() {
        let found = starlight(at(0.0, 0.0, 0.0), &[star(at(0.0, 0.0, -5.0e9))], None);
        assert_eq!(
            found,
            Some(Starlight {
                direction: [0.0, 0.0, -1.0],
                hours: None
            })
        );
        let planet = body(at(100.0, 0.0, 0.0), 10.0, [9, 9, 9]);
        assert_eq!(starlight(at(0.0, 0.0, 0.0), &[planet], None), None);
        // Standing on the star, it shines from overhead.
        let found = starlight(at(0.0, 10.05, 0.0), &[star(at(0.0, 0.0, 0.0))], None).unwrap();
        assert!(near(found.direction, [0.0, 1.0, 0.0]), "{found:?}");
    }

    #[test]
    fn the_time_of_day_on_a_planet_is_the_angle_the_ground_has_turned_from_under_the_star() {
        const FAR: f64 = 1.0e12;
        // The ground at +x goes towards -z: a star at +z is behind it, and it is evening there.
        for (star_at, hours) in [
            ([FAR, 0.0, 0.0], 12.0),
            // (How high the star is in the sky is no part of the time.)
            ([FAR, -0.43 * FAR, 0.0], 12.0),
            ([0.0, 0.0, FAR], 18.0),
            ([0.0, 0.0, -FAR], 6.0),
            ([-FAR, 0.0, 1.0], 0.0),
            ([FAR, 0.0, -FAR], 9.0),
        ] {
            let found = on_the_equator(star_at, None).hours.expect("on a planet");
            let off = (found - hours + 12.0).rem_euclid(24.0) - 12.0;
            assert!(off.abs() < 1e-5, "{star_at:?}: {found}, {hours} expected");
        }
    }

    #[test]
    fn a_pinned_hour_puts_the_light_where_it_is_then_over_the_place_and_not_in_space() {
        let star_at = [0.0, 1.0e12, 0.0];
        let south_of_the_star = [0.0, 1.0, 0.0];
        let free = on_the_equator(star_at, None);
        assert!(near(free.direction, south_of_the_star), "{free:?}");
        for (hours, direction) in [
            (12.0, [1.0, 0.0, 0.0]),
            (6.0, [0.0, 0.0, -1.0]),
            (18.0, [0.0, 0.0, 1.0]),
            (0.0, [-1.0, 0.0, 0.0]),
        ] {
            let found = on_the_equator(star_at, Some(hours));
            assert!(near(found.direction, direction), "{hours}: {found:?}");
            assert_eq!(found.hours, Some(hours));
        }
        // In space there is no place for an hour to be of: the light is the star's.
        let found = starlight(at(0.0, 0.0, 0.0), &[star(at(0.0, 1.0e9, 0.0))], Some(0.0)).unwrap();
        assert!(near(found.direction, south_of_the_star), "{found:?}");
        assert_eq!(found.hours, None);
    }

    #[test]
    fn at_a_pole_there_is_no_time_of_day_and_a_pinned_hour_still_gives_a_direction() {
        let planet = body(at(0.0, 0.0, 0.0), 1_000.0, [9, 9, 9]);
        let bodies = [planet, star(at(1.0e12, 0.0, 0.0))];
        let pole = at(0.0, 1_001.0, 0.0);
        assert_eq!(starlight(pole, &bodies, None).unwrap().hours, None);
        let noon = starlight(pole, &bodies, Some(12.0)).unwrap();
        assert!(near(noon.direction, [0.0, 1.0, 0.0]), "{noon:?}");
        let morning = starlight(pole, &bodies, Some(6.0)).unwrap();
        assert!(morning.direction[1].abs() < 1e-9, "{morning:?}");
        assert!((dot(morning.direction, morning.direction) - 1.0).abs() < 1e-9);
    }
}
