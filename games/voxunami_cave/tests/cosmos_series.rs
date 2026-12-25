//! The historical dates of the solar system (`docs/specs/time-warp-spec.md`, section 5): **the planets and the Moon are within a tenth of a degree from 3000 BC to 3000 AD**, seen
//! from the Earth. The bodies of a new world are asked where they are at thirteen dates of those six thousand years, and held against where JPL Horizons has the real ones
//! (`data/horizons.txt`: dates the corrections of the series were not fitted to).

use game_shell::GameContent;
use voxel_space::{BrickCoordinate, GridPose, Orientation, WorldPosition};
use voxunami_cave::content::CaveContent;
use world_storage::rail::{Rail, RailTime};

mod common;

use common::{SEED, horizons_places, length};

/// The Julian day of tick 0 of a world: 2000-01-01 12:00 TT.
const J2000: f64 = 2_451_545.0;
const TICKS_PER_SECOND: u32 = 20;

/// What the promise is, and what the series do when they are as they were measured (`docs/history/spikes/time_warp/ephemeris_probe.py`: 0.026 degrees at the worst).
const PROMISED_DEGREES: f64 = 0.1;
const MEASURED_DEGREES: f64 = 0.04;

/// Where each body of the level is from what it goes round, in voxels, at a Julian day.
struct Sky {
    world: world_storage::WorldData,
}

impl Sky {
    fn new() -> Self {
        Self {
            world: CaveContent::new().new_world(SEED),
        }
    }

    /// The rail of the body of this name.
    fn rail(&self, name: &str) -> &Rail {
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
            .rail
            .as_ref()
            .expect("it is on a rail")
    }

    /// The orbit of the body of this name: the ellipse, and its series.
    fn orbit(&self, name: &str) -> &world_storage::rail::Orbit {
        self.rail(name)
            .orbit
            .as_ref()
            .expect("it goes round something")
    }

    /// The direction to the Sun from the middle of the Earth at a Julian day, in the level's axes and in the Earth's own: how the Earth is turned then.
    fn the_sun_from_the_earth(&self, day: f64) -> ([f64; 3], [f64; 3], Orientation) {
        let ticks = ((day - J2000) * 86_400.0 * f64::from(TICKS_PER_SECOND)).round() as i64;
        let turn = self
            .rail("earth")
            .state(
                RailTime::of_date(ticks, TICKS_PER_SECOND),
                [0.0; 3],
                [0.0; 3],
            )
            .orientation
            .expect("the Earth turns");
        let place = self.place_from_centre("earth", day);
        let out = length(place);
        let sun = place.map(|part| -part / out);
        (sun, turned(turn.inverse(), sun), turn)
    }

    fn place_from_centre(&self, name: &str, day: f64) -> [f64; 3] {
        let ticks = ((day - J2000) * 86_400.0 * f64::from(TICKS_PER_SECOND)).round() as i64;
        Rail {
            spin: None,
            orbit: Some(self.orbit(name).clone()),
        }
        .state(
            RailTime::of_date(ticks, TICKS_PER_SECOND),
            [0.0; 3],
            [0.0; 3],
        )
        .offset
        .expect("it goes round something")
        .in_voxels()
    }
}

fn degrees_apart(first: [f64; 3], second: [f64; 3]) -> f64 {
    let dot: f64 = (0..3).map(|axis| first[axis] * second[axis]).sum();
    let cross = [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ];
    libm::atan2(length(cross), dot).to_degrees()
}

#[test]
fn the_sun_the_planets_and_the_moon_are_seen_from_the_earth_where_the_real_ones_were_for_six_thousand_years()
 {
    let sky = Sky::new();
    let reference = horizons_places();
    assert_eq!(reference.len(), 9 * 13, "nine bodies at thirteen dates");
    let mut worst: Vec<(String, f64)> = Vec::new();
    for (name, day, real) in &reference {
        let real = real.map(|kilometres| kilometres * 1000.0);
        let the_earth = |day: f64| {
            reference
                .iter()
                .find(|(other, at, _)| other == "earth" && *at == day)
                .expect("the Earth at every date")
                .2
                .map(|kilometres| kilometres * 1000.0)
        };
        let earth_here = sky.place_from_centre("earth", *day);
        let (seen, wanted) = match name.as_str() {
            "moon" => (sky.place_from_centre("moon", *day), real),
            // The Sun, seen from the Earth, is where the Earth is not.
            "earth" => (earth_here.map(|value| -value), real.map(|value| -value)),
            _ => {
                let here = sky.place_from_centre(name, *day);
                let there = the_earth(*day);
                (
                    [0, 1, 2].map(|axis| here[axis] - earth_here[axis]),
                    [0, 1, 2].map(|axis| real[axis] - there[axis]),
                )
            }
        };
        let apart = degrees_apart(seen, wanted);
        match worst.iter_mut().find(|(other, _)| other == name) {
            Some(entry) => entry.1 = entry.1.max(apart),
            None => worst.push((name.clone(), apart)),
        }
        assert!(
            apart < PROMISED_DEGREES,
            "{name} on Julian day {day} is {apart} degrees from where it was"
        );
        // (The distance is as good: a part in a thousand.)
        let (near, far) = (length(seen), length(wanted));
        assert!(
            ((near - far) / far).abs() < 1e-3,
            "{name} on Julian day {day} is {near} voxels away and was {far}"
        );
    }
    println!("worst by body, degrees: {worst:?}");
    for (name, apart) in worst {
        assert!(
            apart < MEASURED_DEGREES,
            "{name}: {apart} degrees, more than the series were measured to be"
        );
    }
}

/// The search for a ship's meeting with a body steps by what the body's ellipse says, widened by a tenth (`wide_kepler::Followed`): its series must keep within that for all the
/// dates it is good for, in how far it is from what it goes round, how fast it goes and how hard it is pulled.
#[test]
fn no_body_strays_from_its_ellipse_by_more_than_the_searches_for_meetings_allow_for() {
    let sky = Sky::new();
    for name in [
        "mercury", "venus", "earth", "moon", "mars", "jupiter", "saturn", "uranus", "neptune",
    ] {
        let orbit = sky.orbit(name);
        let series = &orbit.series.as_ref().expect("it goes by a series").0;
        let [from, to] = series.valid;
        let (nearest, farthest) = (orbit.nearest_distance(), orbit.farthest_distance());
        let (mu, axis) = (orbit.mass_parameter(), orbit.radius());
        // (A step that is no part of a month or a year, so that every part of them is looked at.)
        let step = if name == "moon" { 3.17 } else { 97.3 } * 86_400.0;
        let mut worst = [0.0_f64; 3];
        // (Inside the range: the speed steps at its ends by the rate the slow parts were changing at.)
        let mut seconds = from + 3600.0;
        while seconds < to - 3600.0 {
            let (place, velocity) = series.state(seconds);
            let out = length(place);
            let stray = if out < nearest {
                1.0 - out / nearest
            } else {
                out / farthest - 1.0
            };
            worst[0] = worst[0].max(stray);
            let most_speed = libm::sqrt(mu * (2.0 / out - 1.0 / axis));
            worst[1] = worst[1].max(length(velocity) / most_speed - 1.0);
            let (before, after) = (
                series.state(seconds - 60.0).1,
                series.state(seconds + 60.0).1,
            );
            let pull = length([0, 1, 2].map(|axis| (after[axis] - before[axis]) / 120.0));
            worst[2] = worst[2].max(pull / (mu / (out * out)) - 1.0);
            seconds += step;
        }
        println!("{name}: strays {worst:?}");
        assert!(
            worst.iter().all(|stray| *stray < 0.08),
            "{name}: distance, speed and pull stray by {worst:?} of the ellipse's, and a tenth is allowed for"
        );
    }
}

/// `vector` turned by `turn`.
fn turned(turn: Orientation, vector: [f64; 3]) -> [f64; 3] {
    let origin = WorldPosition::new(BrickCoordinate::ORIGIN, [0.0; 3]);
    GridPose::new(origin, turn).direction_to_world(vector)
}

fn dot(first: [f64; 3], second: [f64; 3]) -> f64 {
    (0..3).map(|axis| first[axis] * second[axis]).sum()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The difference of two angles in degrees, the short way round.
fn between_angles(first: f64, second: f64) -> f64 {
    ((first - second + 540.0).rem_euclid(360.0) - 180.0).abs()
}

/// The numbers of the lines of `data/horizons_turn.txt` that start with `kind`.
fn turn_rows(kind: &str) -> Vec<Vec<f64>> {
    include_str!("data/horizons_turn.txt")
        .lines()
        .filter_map(|line| line.strip_prefix(kind))
        .map(|line| {
            line.split_whitespace()
                .map(|word| word.parse().expect("a number"))
                .collect()
        })
        .collect()
}

/// The Earth's axis goes round the ecliptic's pole, so where the Sun stands against the equator of a date is where it really stood: **within half a degree of height and one of
/// right ascension from 3000 BC to 3000 AD** (a steady turn with the tilt of today, where the real tilt was 0.6 degrees more in 3000 BC).
#[test]
fn the_sun_stands_against_the_earths_equator_of_a_date_where_it_really_did() {
    let sky = Sky::new();
    let rows = turn_rows("sun ");
    assert_eq!(rows.len(), 11);
    for row in rows {
        let (day, right_ascension, declination) = (row[0], row[1], row[2]);
        let (sun, own, turn) = sky.the_sun_from_the_earth(day);
        let height = libm::asin(own[1]).to_degrees();
        assert!(
            (height - declination).abs() < 0.5,
            "day {day}: the Sun is {height} degrees over the equator, where it was {declination}"
        );
        // Right ascension is counted from where the equator crosses the ecliptic, eastward about the axis.
        let axis = turned(turn, [0.0, 1.0, 0.0]);
        let toward = cross(axis, [0.0, 1.0, 0.0]);
        let equinox = toward.map(|part| part / length(toward));
        let found = libm::atan2(dot(sun, cross(axis, equinox)), dot(sun, equinox)).to_degrees();
        assert!(
            between_angles(found, right_ascension) < 1.0,
            "day {day}: right ascension {found}, where it was {right_ascension}"
        );
    }
}

/// The Earth's own +x is the meridian of longitude 0, turned as Greenwich is: **near today the Sun is over the longitude it is really over**, to the half degree that the
/// Earth's unsteady turning (which nothing models: the sky's clock is steady) has put it off by in a century.
#[test]
fn near_today_the_sun_is_over_the_longitude_it_is_really_over() {
    let sky = Sky::new();
    let suns = turn_rows("sun ");
    let times = turn_rows("sidereal ");
    assert_eq!(times.len(), 4);
    for row in times {
        let (day, hours) = (row[0], row[1]);
        let right_ascension = suns
            .iter()
            .find(|sun| sun[0] == day)
            .expect("the Sun at that date")[1];
        let (_, own, _) = sky.the_sun_from_the_earth(day);
        let longitude = libm::atan2(-own[2], own[0]).to_degrees();
        let wanted = right_ascension - 15.0 * hours;
        assert!(
            between_angles(longitude, wanted) < 0.5,
            "day {day}: the Sun is over longitude {longitude}, where it was over {wanted}"
        );
    }
}
