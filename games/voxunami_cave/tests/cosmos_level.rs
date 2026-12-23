//! The level `voxunami_cave:cosmos` (`docs/specs/cosmos-spec.md`): the real solar system at its real size, for trying rockets, orbits and the map. A new world has it third, with the Sun, the eight
//! planets and the Moon in it, on rails, where they were at the start of the year 2000, and players who go there arrive on the Earth.
//!
//! The positions are checked against where JPL Horizons has the real bodies, and not against the numbers that made the files: what is tested is that the files put each body where the
//! real one was, in the hand and the axes the game has (the level's +y is the ecliptic's north, +x the vernal equinox, and the ecliptic's +y is the level's -z). The orbits of the files (the
//! elements of the JPL table of mean elements for 1800 to 2050) say how large each path is and how long it takes; where a body is, its computed series says (`cosmos_series.rs`).

mod common;

use common::{SEED, horizons_places, length, minus, ship_id};
use game_shell::{GameContent, GameDefinition};
use voxel_space::{GridId, LevelIndex};
use voxunami_cave::content::{CaveContent, cosmos_id, mini_cosmos_id, overworld_id};
use voxunami_cave::game::Cave;

const AU: f64 = 149_597_870_700.0;
/// The seconds in a day.
const DAY: f64 = 86_400.0;

/// The bodies of the level.
const NAMES: [&str; 10] = [
    "sun", "mercury", "venus", "earth", "moon", "mars", "jupiter", "saturn", "uranus", "neptune",
];

/// What the real bodies are, from the sources in the spec: the mean radius in metres, GM in cubic metres a second squared, and the real height of the lowest and the highest ground
/// from the mean radius in metres.
fn real(name: &str) -> (f64, f64, (f64, f64)) {
    match name {
        "sun" => (695_700_000.0, 1.3271244004127942e20, (0.0, 0.0)),
        "mercury" => (2_439_400.0, 2.20318685514e13, (-5380.0, 4480.0)),
        "venus" => (6_051_800.0, 3.24858592e14, (-2900.0, 11_000.0)),
        "earth" => (6_371_000.0, 3.986004355070227e14, (-10_935.0, 8849.0)),
        "moon" => (1_737_400.0, 4.90280011845755e12, (-9129.0, 10_792.0)),
        "mars" => (3_389_500.0, 4.282837362069909e13, (-8200.0, 21_300.0)),
        "jupiter" => (69_911_000.0, 1.266865319003704e17, (-102_000.0, 31_000.0)),
        "saturn" => (58_232_000.0, 3.793120623436167e16, (-205_000.0, 8000.0)),
        "uranus" => (25_362_000.0, 5.793951256527211e15, (0.0, 28_000.0)),
        "neptune" => (24_622_000.0, 6.835103145462294e15, (0.0, 14_000.0)),
        _ => unreachable!(),
    }
}

/// The ecliptic's axes in the level's: +x the vernal equinox, +y north, +z the ecliptic's -Y.
fn in_the_level(ecliptic: [f64; 3]) -> [f64; 3] {
    [ecliptic[0], ecliptic[2], -ecliptic[1]]
}

fn a_world() -> server_free::World {
    server_free::World::new()
}

/// What a test needs of a new world without a server.
mod server_free {
    use super::*;

    pub struct World {
        pub world: world_storage::WorldData,
    }

    impl World {
        pub fn new() -> Self {
            let content = CaveContent::new();
            let world = content.new_world(SEED);
            Self { world }
        }

        /// The ship of a body, by its name: the one whose terrain generator is the body's (the order the world makes the bodies in is the order of what goes round what, and is no concern of a test).
        pub fn ship(&self, name: &str) -> &world_storage::MovingGrid {
            let generator = self
                .world
                .main()
                .terrain
                .generators()
                .runtime_id(&format!("voxunami_cave:cosmos_{name}").parse().unwrap())
                .expect("the body has a generator");
            self.world
                .grids()
                .iter()
                .map(|(_, ship)| ship)
                .find(|ship| {
                    ship.terrain
                        .is_some_and(|terrain| terrain.generator == generator)
                })
                .expect("the body is a ship")
        }
    }
}

#[test]
fn a_new_world_has_the_level_of_the_solar_system_third_after_the_first_level_of_space_and_the_overworld()
 {
    let world = a_world();
    let levels: Vec<String> = world
        .world
        .levels()
        .map(|(_, id, _)| id.to_string())
        .collect();
    assert_eq!(
        levels,
        [mini_cosmos_id(), overworld_id(), cosmos_id()].map(|id| id.to_string())
    );
    // Players still start in the first, and the planet of it is the first ship.
    assert_eq!(
        world.world.level_id(LevelIndex::MAIN),
        Some(&mini_cosmos_id())
    );
    let home = world.world.grids().get(ship_id(0)).unwrap();
    assert_eq!(home.level, LevelIndex::MAIN);
    // The level of the solar system has the ten bodies, and nothing else: the level's own ground is air.
    let cosmos = world.world.level_index(&cosmos_id()).unwrap();
    let in_it: Vec<_> = world
        .world
        .grids()
        .iter()
        .filter(|(_, ship)| ship.level == cosmos)
        .collect();
    assert_eq!(in_it.len(), NAMES.len());
    assert_eq!(world.world.grids().len(), 1 + NAMES.len());
    assert_eq!(
        world
            .world
            .level(cosmos)
            .unwrap()
            .preferred_default_generator()
            .to_string(),
        "voxunami_cave:empty_v1"
    );
}

#[test]
fn each_body_weighs_what_the_real_one_does_and_pulls_at_its_surface_as_the_real_one_does() {
    let world = a_world();
    let pull = Cave::gravity().pull_strength;
    for name in NAMES {
        let (radius, mu, _) = real(name);
        let ship = world.ship(name);
        // GM is the real GM to the last digit that the file keeps (twelve), and the surface pull is the real one: GM over the square of the radius.
        let found = pull * ship.mass;
        assert!(
            ((found - mu) / mu).abs() < 1e-11,
            "{name}: GM {found} for the real {mu}"
        );
        assert!(
            ship.held && !ship.frozen && ship.terrain.is_some(),
            "{name}"
        );
        // The ground reaches past the mean radius and the highest ground by a few bricks and not by more.
        let reach = ship.terrain.unwrap().extent.max().x() as f64 * 32.0;
        assert!(
            reach > radius && reach < radius * 1.002 + 40_000.0,
            "{name}: ground to {reach} for a radius of {radius}"
        );
    }
}

#[test]
fn the_bodies_are_where_the_real_ones_were_at_the_start_of_the_year_2000_in_the_axes_of_the_level()
{
    let world = a_world();
    let position_of = |name: &str| world.ship(name).pose.position.in_voxels();
    // The Sun is at the origin of the level.
    assert_eq!(position_of("sun"), [0.0; 3]);
    // Where JPL Horizons has each body at J2000 (the planets from the Sun, the Moon from the Earth), to a ten-thousandth of its distance, which is well under a hundredth of a
    // degree; and not the least bit of a turn or a mirror image.
    let real = horizons_places();
    let earth = position_of("earth");
    for name in NAMES {
        if name == "sun" {
            continue;
        }
        let (_, _, place) = real
            .iter()
            .find(|(body, day, _)| body == name && *day == 2_451_545.0)
            .expect("the reference has every body at J2000");
        let wanted = place.map(|kilometres| kilometres * 1000.0);
        let found = match name {
            "moon" => minus(position_of("moon"), earth),
            _ => position_of(name),
        };
        let wrong = length(minus(found, wanted));
        assert!(
            wrong < length(wanted) * 1e-4,
            "{name}: at {found:?}, where the real one was at {wanted:?} ({wrong} metres out)"
        );
    }
    // Anchors from the real sky, not from the files: the Earth at J2000 is at a heliocentric longitude of 100.4 degrees (the Sun is seen at 280.4 from the Earth, which is
    // the start of January near the shortest distance of the year, 0.9833 of an astronomical unit), and 23.4 degrees of the pole's tilt to the ecliptic.
    let longitude = libm::atan2(-earth[2], earth[0])
        .to_degrees()
        .rem_euclid(360.0);
    let distance = length(earth) / AU;
    assert!((longitude - 100.37).abs() < 0.1, "longitude {longitude}");
    assert!((distance - 0.9833).abs() < 0.0005, "distance {distance} au");
}

/// The pole of each body (the IAU's right ascension and declination of the north pole, at J2000) and how fast it turns (degrees a day, negative for a body that turns backward).
fn pole(name: &str) -> (f64, f64, f64) {
    match name {
        "sun" => (286.13, 63.87, 14.1844),
        "mercury" => (281.0103, 61.4155, 6.1385108),
        "venus" => (272.76, 67.16, -1.4813688),
        "earth" => (0.0, 90.0, 360.9856235),
        "moon" => (269.9949, 66.5392, 13.17635815),
        "mars" => (317.6808544, 52.8864393, 350.891982443297),
        "jupiter" => (268.057204, 64.49581, 870.536),
        "saturn" => (40.589, 83.537, 810.7939024),
        "uranus" => (257.311, -15.175, -501.1600928),
        "neptune" => (299.333739, 42.950359, 541.1397757),
        _ => unreachable!(),
    }
}

/// The direction of a pole in the level's axes, from its right ascension and declination by the formulas of the ecliptic's longitude and latitude (and not by turning the vector about the
/// axis of the equinox, which is how the file's was made).
fn pole_in_the_level(right_ascension: f64, declination: f64) -> [f64; 3] {
    let (alpha, delta) = (right_ascension.to_radians(), declination.to_radians());
    let epsilon = 23.439_291_111f64.to_radians();
    let longitude = libm::atan2(
        libm::sin(alpha) * libm::cos(epsilon) + libm::tan(delta) * libm::sin(epsilon),
        libm::cos(alpha),
    );
    let latitude = libm::asin(
        libm::sin(delta) * libm::cos(epsilon)
            - libm::cos(delta) * libm::sin(epsilon) * libm::sin(alpha),
    );
    in_the_level([
        libm::cos(latitude) * libm::cos(longitude),
        libm::cos(latitude) * libm::sin(longitude),
        libm::sin(latitude),
    ])
}

#[test]
fn the_poles_and_the_turns_of_the_bodies_are_the_real_ones() {
    let world = a_world();
    for name in NAMES {
        let (right_ascension, declination, degrees_a_day) = pole(name);
        let spin = world
            .ship(name)
            .rail
            .as_ref()
            .expect("a rail")
            .spin
            .expect("a spin");
        let wanted = pole_in_the_level(right_ascension, declination);
        assert!(
            length(minus(spin.axis, wanted)) < 1e-9,
            "{name}: the axis is {:?}, where the pole of the real body is {wanted:?}",
            spin.axis
        );
        // The turn: a period of 360 degrees over the rate, backward (negative) for a body whose rate is. The angle at time 0 is not a real one (the maps of the bodies are not).
        // The Earth's is: its period is counted from the equinox, which goes backward round the ecliptic's pole (see `cosmos_series.rs`).
        let degrees_a_day = if name == "earth" {
            360.985_647_366_29
        } else {
            degrees_a_day
        };
        assert_eq!(spin.precession.is_some(), name == "earth", "{name}");
        let wanted_period = 360.0 / degrees_a_day * DAY;
        assert!(
            (spin.period - wanted_period).abs() < wanted_period.abs() * 1e-9,
            "{name}: turns in {} seconds, the real one in {wanted_period}",
            spin.period
        );
    }
    // Anchors from the real sky, not from the table: the Earth's pole is 23.44 degrees from the ecliptic's, the day is 23 hours 56 minutes, Venus and Uranus turn backward, and the
    // axis Uranus turns about is within 8 degrees of the ecliptic (tilted 97.8 degrees, which is 82.2 from the north that the IAU's pole is toward).
    let earth = world.ship("earth").rail.as_ref().unwrap().spin.unwrap();
    assert!((libm::acos(earth.axis[1]).to_degrees() - 23.44).abs() < 0.01);
    assert!((earth.period / 3600.0 - 23.934).abs() < 0.001);
    // The equinoxes go round in 25,772 years, backward; and against the stars the Earth turns once in 86,164.0989 seconds (the
    // IERS Earth rotation angle: 1.00273781191135448 turns a day), the equinox's way taken in.
    let precession = earth.precession.expect("the Earth's axis goes round");
    assert_eq!(precession.axis, [0.0, 1.0, 0.0]);
    assert!((precession.period / (365.25 * DAY) + 25_771.6).abs() < 1.0);
    let against_the_stars = std::f64::consts::TAU
        / (std::f64::consts::TAU / earth.period
            + std::f64::consts::TAU / precession.period * earth.axis[1]);
    assert!(
        (against_the_stars - DAY / 1.002_737_811_911_354_6).abs() < 0.000_1,
        "{against_the_stars}"
    );
    for name in ["venus", "uranus"] {
        assert!(world.ship(name).rail.as_ref().unwrap().spin.unwrap().period < 0.0);
    }
    let uranus = world.ship("uranus").rail.as_ref().unwrap().spin.unwrap();
    assert!((libm::acos(uranus.axis[1]).to_degrees() - 82.23).abs() < 0.1);
}

#[test]
fn the_orbits_take_the_real_years() {
    let world = a_world();
    for (name, days) in [
        ("mercury", 87.969),
        ("venus", 224.701),
        ("earth", 365.256),
        ("mars", 686.980),
        ("jupiter", 4332.589),
        ("saturn", 10_759.22),
        ("uranus", 30_685.4),
        ("neptune", 60_189.0),
        ("moon", 27.3217),
    ] {
        let orbit = world
            .ship(name)
            .rail
            .as_ref()
            .and_then(|rail| rail.orbit.as_ref())
            .expect("an orbit");
        let found = orbit.period() / DAY;
        // (The Moon's month is the Earth's mass alone gives, 27.45 days: the real one, 27.32, is shortened by the Sun's pull, which a rail does not model.)
        let tolerance = if name == "moon" { 6e-3 } else { 1e-3 };
        // (The planets' years are Kepler's, from the Sun's mass alone and the semi-major axis of the JPL table: so a tenth of a percent at the most from the real ones. Jupiter's own mass adds 0.05
        // percent to the real year, and the table's axis for Neptune, which is fitted to the planet's place in 1800 to 2050 and not to its period, gives a year 0.064 percent too long.)
        assert!(
            (found.abs() - days).abs() < days * tolerance,
            "{name}: goes round in {found} days, the real one in {days}"
        );
    }
}

#[test]
fn level_go_cosmos_takes_a_player_to_the_equator_of_the_earth_at_noon_and_stands_them_on_its_ground()
 {
    use common::{Scene, player_pose, say, tick_and_follow};
    use voxunami_cave::aboard::in_voxels;
    let mut scene = Scene::in_the_world_of_the_game();
    let start = Cave::default_camera().position;
    let mut player = scene.rig.join_walking(start, 0.0, 0.0);
    scene.rig.settle(&mut [&mut player]);
    tick_and_follow(&mut scene, &mut player, 20);
    let reply = say(&mut scene, &mut player, "/level go cosmos");
    assert!(
        reply.contains("you are now in voxunami_cave:cosmos"),
        "{reply}"
    );
    tick_and_follow(&mut scene, &mut player, 200);
    let world = a_world_like(&scene);
    let earth = world.ship_number("earth");
    let pose = player_pose(&scene, 1);
    // Aboard the Earth, and not the first body of the level (the Sun, which is the first ship that has terrain).
    assert_eq!(pose.grid, ship_id(earth), "aboard the Earth");
    let [x, y, z] = in_voxels(pose.position);
    let distance = (x * x + y * y + z * z).sqrt();
    // The eyes of a player on the ground of a planet of 6,370 kilometres with hills of up to 10: within 12 kilometres of the mean radius, and on the equator where Greenwich is (+x).
    assert!(
        (distance - 6_371_000.0).abs() < 12_000.0,
        "{distance} metres from the middle of the Earth"
    );
    assert!(
        x > 0.99 * distance && y.abs() < 100.0 && z.abs() < 100.0,
        "{x} {y} {z}"
    );
    // And stands: the same place for the next second, to a ten-thousandth of a millimetre (the number a position of the planet's 6,377 kilometres is exact to is a nanometre; and what pulls
    // the walker besides the Earth moves a little, the Moon's pull being 3e-6 of the Earth's, so the way that up is turns by a hundred-millionth of a turn).
    let standing = pose;
    tick_and_follow(&mut scene, &mut player, 20);
    let later = player_pose(&scene, 1);
    assert_eq!(later.grid, standing.grid);
    assert!(
        length(minus(
            in_voxels(later.position),
            in_voxels(standing.position)
        )) < 1e-4,
        "{standing:?} then {later:?}"
    );
    // And the rest of the solar system is in their sky (the owner, 2026-12-22): every body but the Earth, whose ground is drawn, once it has been.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        tick_and_follow(&mut scene, &mut player, 1);
        player.update_view();
        let bodies = player.distant_bodies();
        if bodies.len() == NAMES.len() - 1 {
            check_the_sky(&scene, &player, &bodies);
            check_the_day(&scene, &player);
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "gave up waiting for the ground of the Earth: {} bodies painted",
            bodies.len()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // Twelve hours on, the Earth has turned away from the Sun: it is midnight where they stand, the sky is black and the stars are out, and they are still on their ground.
    let reply = say(&mut scene, &mut player, "/time set 2000-01-02 00:00");
    assert!(reply.contains("2 January 2000"), "{reply}");
    tick_and_follow(&mut scene, &mut player, 20);
    player.update_view();
    let night = player.sun_view().expect("the level has a day");
    assert_eq!(night.daylight, 0.0, "{night:?}");
    assert_eq!(night.sky_color, [0.0; 3]);
    assert_eq!(night.heavens.star_light, 1.0);
    assert!(
        !(0.1..23.9).contains(&night.hours),
        "midnight where they stand: {}",
        night.hours
    );
    let still = player_pose(&scene, 1);
    assert_eq!(still.grid, standing.grid);
    assert!(
        length(minus(
            in_voxels(still.position),
            in_voxels(standing.position)
        )) < 0.01,
        "{standing:?} then {still:?}"
    );
}

/// That it is noon where the player stands as a new world begins, lit from the Sun that is a body in the level.
fn check_the_day(scene: &common::Scene, player: &common::Player) {
    let world = scene.rig.server.world();
    let numbers = a_world_like(scene);
    let sun = world
        .grids()
        .get(ship_id(numbers.ship_number("sun")))
        .expect("the Sun is a ship");
    let from_the_eye = sun
        .pose
        .position
        .relative_to(player.drawn_camera().position);
    let distance = length(from_the_eye);
    let day = player.sun_view().expect("the level has a day");
    for (axis, part) in from_the_eye.into_iter().enumerate() {
        assert!(
            (f64::from(day.direction[axis]) - part / distance).abs() < 1e-3,
            "the light comes from {:?}, the Sun is {from_the_eye:?}",
            day.direction
        );
    }
    // (The Sun itself is a ball of ground: it must not be in the way of its own light.)
    assert_eq!(day.daylight, 1.0, "{day:?}");
    // (The world begins at 12:00 on 1 January 2000, when the true sun at Greenwich is three minutes short of noon.)
    assert!((11.9..12.0).contains(&day.hours), "{}", day.hours);
}

/// That the bodies painted on the sky are where the server has them from the player's eyes, as big as they are, with the Sun the one that shines and lights the rest.
fn check_the_sky(scene: &common::Scene, player: &common::Player, bodies: &[renderer::DistantBody]) {
    let world = scene.rig.server.world();
    let numbers = a_world_like(scene);
    let place = |name: &str| {
        let ship = world
            .grids()
            .get(ship_id(numbers.ship_number(name)))
            .expect("the body is a ship");
        ship.pose
            .position
            .relative_to(player.drawn_camera().position)
    };
    // The Sun is the farthest of those a player on the Earth sees but for the outer planets, and the only one that shines.
    let shining: Vec<&renderer::DistantBody> = bodies.iter().filter(|body| body.shines).collect();
    assert_eq!(shining.len(), 1, "{bodies:?}");
    for name in NAMES {
        if name == "earth" {
            continue;
        }
        let from_the_eye = place(name);
        let distance = length(from_the_eye);
        let direction = from_the_eye.map(|part| part / distance);
        let size = libm::asin(real(name).0 / distance);
        // (The one in its direction: no two bodies are within a thousandth of a radian of each other at this date. The ship of the client and of the server are a tick apart at
        // most: 30 kilometres a second is nothing at these distances.)
        let found = bodies
            .iter()
            .find(|body| {
                (0..3).all(|axis| (f64::from(body.direction[axis]) - direction[axis]).abs() < 1e-3)
            })
            .unwrap_or_else(|| panic!("{name} is not in the sky: {bodies:?}"));
        assert!(
            (f64::from(found.angular_radius) / size - 1.0).abs() < 0.02,
            "{name}: {} radians, {size} expected",
            found.angular_radius
        );
        assert_eq!(found.shines, name == "sun", "{name}");
        if name != "sun" {
            let sun = place("sun");
            let to_the_sun = minus(sun, from_the_eye);
            let toward = to_the_sun.map(|part| part / length(to_the_sun));
            for axis in 0..3 {
                assert!(
                    (f64::from(found.toward_light[axis]) - toward[axis]).abs() < 1e-3,
                    "{name} is lit from {:?}, the Sun is {toward:?}",
                    found.toward_light
                );
            }
        }
    }
    // The Sun that is a body is the sun of the sky: the disc of the day's own sun is not drawn as well.
    let sky = player.sun_view().expect("the level has a day");
    assert_eq!(sky.heavens.sun_color, [0.0; 3]);
}

/// The ships of a scene's world, by what each is the body of.
fn a_world_like(scene: &common::Scene) -> Numbers<'_> {
    Numbers {
        world: scene.rig.server.world(),
    }
}

struct Numbers<'a> {
    world: &'a world_storage::WorldData,
}

impl Numbers<'_> {
    /// The number of the ship that is the body called this, counting from the first ship made.
    fn ship_number(&self, name: &str) -> u64 {
        let generator = self
            .world
            .main()
            .terrain
            .generators()
            .runtime_id(&format!("voxunami_cave:cosmos_{name}").parse().unwrap())
            .expect("the body has a generator");
        self.world
            .grids()
            .iter()
            .find(|(_, ship)| {
                ship.terrain
                    .is_some_and(|terrain| terrain.generator == generator)
            })
            .map(|(id, _)| id.get() - GridId::FIRST_ALLOCATED)
            .expect("the body is a ship")
    }
}

#[test]
fn the_body_files_are_what_the_table_of_the_script_makes() {
    // `tools/make_cosmos_bodies.py` holds the table and writes the files, and `--check` says whether they are what it makes: a file edited by hand, or a table edited and the files not made again,
    // is found here. (Skipped where there is no Python to run: the gate and the machines of CI have one.)
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for python in ["python3", "python"] {
        let Ok(output) = std::process::Command::new(python)
            .arg("tools/make_cosmos_bodies.py")
            .arg("--check")
            .current_dir(&root)
            .output()
        else {
            continue;
        };
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    eprintln!("no Python: the body files were not checked against their table");
}
