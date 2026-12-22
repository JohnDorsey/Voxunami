//! The historical dates of the solar system (`docs/specs/time-warp-spec.md`, section 5): **the planets and the Moon are within a tenth of a degree from 3000 BC to 3000 AD**, seen
//! from the Earth. The bodies of a new world are asked where they are at thirteen dates of those six thousand years, and held against where JPL Horizons has the real ones
//! (`data/horizons.txt`: dates the corrections of the series were not fitted to).

use game_shell::GameContent;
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

    /// The orbit of the body of this name: the ellipse, and its series.
    fn orbit(&self, name: &str) -> &world_storage::rail::Orbit {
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
            .orbit
            .as_ref()
            .expect("it goes round something")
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
