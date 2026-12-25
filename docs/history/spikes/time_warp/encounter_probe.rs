//! Probe for phase 5 of `docs/specs/time-warp-spec.md` (2026-12-21): can the instant at which a ship comes within a moon's sphere be found by **conservative
//! advancement** (step by what the distance provably cannot close in), and what does it cost? The Earth and the Moon with the real figures.
//!
//! To run it, copy it to `engine/wide_kepler/examples/encounter_probe.rs` and
//! `cargo run --release -p wide_kepler --example encounter_probe`, then delete the copy.

use std::f64::consts::{PI, TAU};
use std::time::Instant;

use wide_float::{Precision, WideFloat};
use wide_kepler::{Elements, Time};

/// G M of the Earth and of the Moon, in metres cubed a second squared, and the Moon's ellipse.
const EARTH: f64 = 3.986_004_355e14;
const MOON: f64 = 4.902_800_118e12;
const MOON_AXIS: f64 = 3.844e8;
const MOON_ECCENTRICITY: f64 = 0.0549;

/// An ellipse in a plane that is tilted by `inclination` about the x axis, in f64.
#[derive(Clone, Copy)]
struct Ellipse {
    axis: f64,
    eccentricity: f64,
    periapsis: f64,
    phase: f64,
    inclination: f64,
}

impl Ellipse {
    fn rate(&self) -> f64 {
        libm::sqrt(EARTH / (self.axis * self.axis * self.axis))
    }

    /// Place, velocity and distance from the Earth at `time`.
    fn at(&self, time: f64) -> ([f64; 3], [f64; 3], f64) {
        let mean = (self.phase + self.rate() * time).rem_euclid(TAU);
        let e = self.eccentricity;
        let mut anomaly = if e < 0.8 { mean } else { PI };
        for _ in 0..30 {
            let step = (anomaly - e * libm::sin(anomaly) - mean) / (1.0 - e * libm::cos(anomaly));
            anomaly -= step;
            if step.abs() < 1.0e-13 {
                break;
            }
        }
        let (sine, cosine) = (libm::sin(anomaly), libm::cos(anomaly));
        let minor = libm::sqrt(1.0 - e * e);
        let distance = self.axis * (1.0 - e * cosine);
        let speed = self.rate() * self.axis * self.axis / distance;
        let place = [self.axis * (cosine - e), self.axis * minor * sine];
        let velocity = [-speed * sine, speed * minor * cosine];
        let turn = |p: [f64; 2]| {
            let (s, c) = (libm::sin(self.periapsis), libm::cos(self.periapsis));
            let (x, y) = (p[0] * c - p[1] * s, p[0] * s + p[1] * c);
            let (si, ci) = (libm::sin(self.inclination), libm::cos(self.inclination));
            [x, y * ci, y * si]
        };
        (turn(place), turn(velocity), distance)
    }

    fn nearest(&self) -> f64 {
        self.axis * (1.0 - self.eccentricity)
    }

    /// The most speed at or above a distance `radius` (vis-viva).
    fn speed_at(&self, radius: f64) -> f64 {
        libm::sqrt((EARTH * (2.0 / radius - 1.0 / self.axis)).max(0.0))
    }
}

fn apart(ship: &Ellipse, moon: &Ellipse, time: f64) -> f64 {
    let (a, b) = (ship.at(time).0, moon.at(time).0);
    libm::sqrt((0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum())
}

/// The first time at or after `from` at which the two are within `distance`, by conservative advancement; the steps it took.
fn search(
    ship: &Ellipse,
    moon: &Ellipse,
    distance: f64,
    from: f64,
    until: f64,
) -> (Option<f64>, u64) {
    let mut time = from;
    let mut before = from;
    let mut steps = 0;
    loop {
        steps += 1;
        let (place, velocity, own) = ship.at(time);
        let (its_place, its_velocity, its_own) = moon.at(time);
        let gap: [f64; 3] = [0, 1, 2].map(|i| place[i] - its_place[i]);
        let size = libm::sqrt(gap.iter().map(|x| x * x).sum());
        let over = size - distance;
        if over <= 0.0 {
            let (mut low, mut high) = (before, time);
            while high - low > 1.0e-6 {
                let middle = 0.5 * (low + high);
                if apart(ship, moon, middle) > distance {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            return (Some(high), steps);
        }
        if time >= until {
            return (None, steps);
        }
        // How fast the gap closes now, and the most it can gain in closing: the two pulls of the Earth where each body can be during the step.
        let closing: f64 = (0..3)
            .map(|i| gap[i] * (velocity[i] - its_velocity[i]))
            .sum::<f64>()
            / size;
        let low = (own * 0.5).max(ship.nearest());
        let its_low = (its_own * 0.5).max(moon.nearest());
        let pull = EARTH / (low * low) + EARTH / (its_low * its_low);
        let root = libm::sqrt(closing * closing + 2.0 * pull * over);
        let by_the_gap = if closing < 0.0 {
            2.0 * over / (root - closing)
        } else {
            (closing + root) / pull
        };
        // (A body moves at most half its distance from the Earth in the step, so that the pulls above hold.)
        let by_the_ship = 0.5 * own / ship.speed_at(low);
        let by_the_moon = 0.5 * its_own / moon.speed_at(its_low);
        let step = by_the_gap.min(by_the_ship).min(by_the_moon).max(1.0 / 1024.0);
        before = time;
        time += step;
    }
}

fn dense(ship: &Ellipse, moon: &Ellipse, distance: f64, until: f64, every: f64) -> Option<f64> {
    let mut time = 0.0;
    while time <= until {
        if apart(ship, moon, time) <= distance {
            return Some(time);
        }
        time += every;
    }
    None
}

/// A source of numbers that is the same every run.
struct Numbers(u64);

impl Numbers {
    fn between(&mut self, low: f64, high: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        low + (high - low) * (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn ship_orbit(numbers: &mut Numbers, inclination: f64) -> Ellipse {
    let low = numbers.between(6.8e6, 1.5e8);
    let high = numbers.between(3.2e8, 6.0e8);
    Ellipse {
        axis: 0.5 * (low + high),
        eccentricity: (high - low) / (high + low),
        periapsis: numbers.between(0.0, TAU),
        phase: numbers.between(0.0, TAU),
        inclination: numbers.between(-inclination, inclination),
    }
}

fn main() {
    let moon = Ellipse {
        axis: MOON_AXIS,
        eccentricity: MOON_ECCENTRICITY,
        periapsis: 0.3,
        phase: 1.1,
        inclination: 0.0,
    };
    let sphere = MOON_AXIS * libm::pow(MOON / EARTH, 0.4);
    println!("the Moon's sphere: {:.0} km", sphere / 1000.0);
    let day = 86_400.0;
    let until = 120.0 * day;

    // 1. Against a dense sampling, random orbits that cross the Moon's distance.
    for inclination in [0.0, 0.2, 0.6] {
        let mut numbers = Numbers(0x1234_5678_9abc_def1);
        let (mut met, mut none, mut wrong, mut steps, mut most) = (0, 0, 0, 0u64, 0u64);
        let mut spent = 0.0;
        let mut visits = Vec::new();
        for _ in 0..200 {
            let ship = ship_orbit(&mut numbers, inclination);
            let start = Instant::now();
            let (found, took) = search(&ship, &moon, sphere, 0.0, until);
            spent += start.elapsed().as_secs_f64();
            steps += took;
            most = most.max(took);
            let sampled = dense(&ship, &moon, sphere, until, 20.0);
            match (found, sampled) {
                (Some(a), Some(b)) if (a - b).abs() <= 20.0 => {
                    met += 1;
                    // How long the visit lasts.
                    let mut end = a;
                    while apart(&ship, &moon, end + 100.0) <= sphere && end < a + 60.0 * day {
                        end += 100.0;
                    }
                    visits.push(end - a);
                }
                (None, None) => none += 1,
                // (A visit shorter than the sampling is found by the search and not by it.)
                (Some(a), b) if b.is_none_or(|b| a < b) && apart(&ship, &moon, a) <= sphere => {
                    met += 1;
                }
                _ => wrong += 1,
            }
        }
        visits.sort_by(f64::total_cmp);
        println!(
            "inclination to {inclination} rad: {met} met, {none} did not in 120 days, {wrong} WRONG; steps {} mean, {most} most; {:.0} us a search",
            steps / 200,
            spent / 200.0 * 1.0e6
        );
        if let (Some(shortest), Some(middle)) = (visits.first(), visits.get(visits.len() / 2)) {
            println!(
                "  a visit: shortest {:.2} days, median {:.2} days; a tick is {:.1} days at a rate of 10^7 and {:.0} days at 10^9",
                shortest / day,
                middle / day,
                1.0e7 * 0.05 / day,
                1.0e9 * 0.05 / day
            );
        }
    }

    // 2. Grazes: the sphere a metre over and a metre under the nearest the two come in one passage.
    let mut numbers = Numbers(0x0fed_cba9_8765_4321);
    let (mut tried, mut right, mut most) = (0, 0, 0u64);
    while tried < 40 {
        let ship = ship_orbit(&mut numbers, 0.1);
        let (Some(first), _) = search(&ship, &moon, sphere, 0.0, until) else {
            continue;
        };
        // The nearest of that passage, by golden section on the two days after the entry.
        let mut best = (first, apart(&ship, &moon, first));
        let mut time = first;
        while time < first + 10.0 * day && apart(&ship, &moon, time) <= sphere {
            let there = apart(&ship, &moon, time);
            if there < best.1 {
                best = (time, there);
            }
            time += 60.0;
        }
        let (mut low, mut high) = (best.0 - 60.0, best.0 + 60.0);
        for _ in 0..80 {
            let third = (high - low) / 3.0;
            if apart(&ship, &moon, low + third) < apart(&ship, &moon, high - third) {
                high -= third;
            } else {
                low += third;
            }
        }
        let nearest = apart(&ship, &moon, low);
        if low < first + 100.0 {
            continue;
        }
        tried += 1;
        let (over, a) = search(&ship, &moon, nearest + 1.0, 0.0, low + day);
        let (under, b) = search(&ship, &moon, nearest - 1.0, 0.0, low + day);
        most = most.max(a).max(b);
        // (Under it there is no entry in this passage.)
        if over.is_some_and(|at| (at - low).abs() < 600.0) && under.is_none_or(|at| at > low + 600.0)
        {
            right += 1;
        }
    }
    println!("grazes by a metre: {right} of {tried} right; most steps {most}");

    // 3. The long run: an inclined orbit that crosses the Moon's distance and never meets it, for a century.
    let ship = Ellipse {
        axis: 2.5e8,
        eccentricity: 0.6,
        periapsis: PI / 2.0,
        phase: 0.0,
        inclination: 1.2,
    };
    let start = Instant::now();
    let (found, steps) = search(&ship, &moon, sphere, 0.0, 100.0 * 365.25 * day);
    println!(
        "a century of an orbit that misses: {found:?}, {steps} steps, {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );

    // 4. What a place costs in wide numbers, which decides whether the whole search can be made in them.
    let precision = Precision::MINIMUM;
    let number = |x: f64| WideFloat::from_f64(x, precision).unwrap();
    let elements = Elements {
        normal: [number(0.0), number(1.0), number(0.0)],
        radius: number(MOON_AXIS),
        ratio: number(1.0 - MOON_ECCENTRICITY),
        periapsis: number(0.3),
        period: number(TAU / moon.rate()),
        phase: number(1.1),
    };
    let prepared = elements.prepare(precision).unwrap();
    let start = Instant::now();
    for tick in 0..10_000 {
        let time = Time {
            units: tick * 1_000_003,
            units_per_second: 20,
        };
        std::hint::black_box(prepared.place_at(time).unwrap());
    }
    println!(
        "a wide place: {:.1} us",
        start.elapsed().as_secs_f64() / 10_000.0 * 1.0e6
    );
}
