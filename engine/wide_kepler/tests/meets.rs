//! When two bodies that go round the same centre first come within a distance of each other (`docs/specs/time-warp-spec.md`, phase 5): what a ship enters a moon's
//! sphere of influence by. There is no closed form, so it is searched for, and these tests do not look at how: they use the cases that have a number by hand (two
//! circles in one plane), and they ask the places of the two (`Elements::place_at`, which the reference rows hold to its last bit) at the instant found, just before
//! it and all the way up to it.

use proptest::prelude::*;
use std::f64::consts::TAU;
use std::sync::Arc;
use wide_float::{Precision, WideFloat};
use wide_kepler::{Elements, Followed, Meeting, MeetingSearch, Progress, Time};

/// Units of a second of the instants that are found.
const GRID: u32 = 1 << 31;

fn wide(value: f64) -> WideFloat {
    WideFloat::from_f64(value, Precision::MINIMUM).unwrap()
}

/// An orbit in the plane whose normal is given (`[0, 0, 1]` has x as its first direction and y as the second).
fn orbit(
    radius: f64,
    ratio: f64,
    periapsis: f64,
    period: f64,
    phase: f64,
    normal: [f64; 3],
) -> Elements {
    Elements {
        normal: normal.map(wide),
        radius: wide(radius),
        ratio: wide(ratio),
        periapsis: wide(periapsis),
        period: wide(period),
        phase: wide(phase),
    }
}

fn circle(radius: f64, period: f64, phase: f64) -> Elements {
    orbit(radius, 1.0, 0.0, period, phase, [0.0, 0.0, 1.0])
}

fn seconds(value: i64) -> Time {
    Time {
        units: i128::from(value),
        units_per_second: 1,
    }
}

fn seconds_of(time: Time) -> f64 {
    time.units as f64 / f64::from(time.units_per_second)
}

fn on_the_grid(units: i128) -> Time {
    Time {
        units,
        units_per_second: GRID,
    }
}

fn plus(time: Time, ahead: Time) -> Time {
    let units = |time: Time| time.units * i128::from(GRID) / i128::from(time.units_per_second);
    on_the_grid(units(time) + units(ahead))
}

/// How far apart the two are at a time, the other's time being `ahead` of it, in `f64`.
fn apart(body: &Elements, other: &Elements, time: Time, ahead: Time) -> f64 {
    let precision = Precision::new(192).unwrap();
    let first = body.place_at(time, precision).unwrap().position;
    let second = other
        .place_at(plus(time, ahead), precision)
        .unwrap()
        .position;
    let squares: f64 = [0, 1, 2]
        .map(|axis| (&first[axis] - &second[axis]).to_f64())
        .iter()
        .map(|part| part * part)
        .sum();
    libm::sqrt(squares)
}

/// Searches to `until` in one asking with room for every step, and says what was found.
fn search(
    body: &Elements,
    other: &Elements,
    distance: f64,
    from: Time,
    until: Time,
    ahead: Time,
) -> Progress {
    let meeting = Meeting::new(body, other, distance, ahead).unwrap();
    let mut state = MeetingSearch::starting(from).unwrap();
    let mut steps = u32::MAX;
    meeting.search(&mut state, until, &mut steps).unwrap()
}

fn met(progress: Progress) -> Time {
    match progress {
        Progress::Met(time) => time,
        other => panic!("they were to meet, and the search says {other:?}"),
    }
}

/// Two circles in one plane, `inner` going round in half the time of `outer`, `outer` starting `lead` radians ahead: the first time they are `distance` apart. The
/// angle between them is `lead - 2 pi t / 2000`, and the distance is by the law of cosines.
fn when_the_circles_meet(lead: f64, distance: f64) -> f64 {
    let (inner, outer) = (1000.0, 1200.0);
    let angle =
        libm::acos((inner * inner + outer * outer - distance * distance) / (2.0 * inner * outer));
    (lead - angle) / (TAU / 1000.0 - TAU / 2000.0)
}

fn inner() -> Elements {
    circle(1000.0, 1000.0, 0.0)
}

fn outer(lead: f64) -> Elements {
    circle(1200.0, 2000.0, lead)
}

#[test]
fn two_circles_meet_when_a_hand_worked_example_says() {
    let found = met(search(
        &inner(),
        &outer(3.0),
        250.0,
        seconds(0),
        seconds(10_000),
        seconds(0),
    ));
    assert_eq!(found.units_per_second, GRID);
    let expected = when_the_circles_meet(3.0, 250.0);
    assert!(
        (seconds_of(found) - expected).abs() < 1.0e-6,
        "{} for {expected}",
        seconds_of(found)
    );
}

#[test]
fn the_instant_is_the_first_of_the_grid_at_which_they_are_within_the_distance() {
    let (body, other) = (inner(), outer(3.0));
    let found = met(search(
        &body,
        &other,
        250.0,
        seconds(0),
        seconds(10_000),
        seconds(0),
    ));
    assert!(apart(&body, &other, found, seconds(0)) <= 250.0);
    assert!(apart(&body, &other, on_the_grid(found.units - 1), seconds(0)) > 250.0);
}

#[test]
fn a_search_taken_a_few_steps_at_a_time_and_a_short_stretch_at_a_time_finds_the_same_instant() {
    let (body, other) = (inner(), outer(3.0));
    let whole = met(search(
        &body,
        &other,
        250.0,
        seconds(0),
        seconds(10_000),
        seconds(0),
    ));
    for (stretch, room) in [(10_000, 1), (10_000, 3), (7, u32::MAX), (113, 2)] {
        let meeting = Meeting::new(&body, &other, 250.0, seconds(0)).unwrap();
        let mut state = MeetingSearch::starting(seconds(0)).unwrap();
        let mut until = stretch;
        let found = loop {
            let mut steps = room;
            match meeting
                .search(&mut state, seconds(until), &mut steps)
                .unwrap()
            {
                Progress::Met(time) => break time,
                Progress::Clear => until += stretch,
                Progress::Unfinished => assert_eq!(steps, 0),
                Progress::Never => panic!("they meet"),
            }
            assert!(until < 20_000, "it never got there");
        };
        assert_eq!(found, whole, "stretches of {stretch}, {room} steps");
        // Asked again, it says the same.
        let again = meeting
            .search(&mut state, seconds(until), &mut { u32::MAX })
            .unwrap();
        assert_eq!(again, Progress::Met(whole));
    }
}

#[test]
fn nothing_is_met_before_the_time_it_is_searched_to() {
    let found = met(search(
        &inner(),
        &outer(3.0),
        250.0,
        seconds(0),
        seconds(10_000),
        seconds(0),
    ));
    let just_before = on_the_grid(found.units - 1);
    let progress = search(
        &inner(),
        &outer(3.0),
        250.0,
        seconds(0),
        just_before,
        seconds(0),
    );
    assert_eq!(progress, Progress::Clear);
}

#[test]
fn a_body_that_is_within_already_meets_at_once() {
    // (The two start a tenth of a radian apart: within 250.)
    let found = met(search(
        &inner(),
        &outer(0.1),
        250.0,
        seconds(5),
        seconds(10_000),
        seconds(0),
    ));
    assert_eq!(found, on_the_grid(5 * i128::from(GRID)));
}

#[test]
fn a_hair_under_the_nearest_the_two_come_is_no_meeting_and_a_hair_over_is_one() {
    // (The two circles are never nearer than 200.)
    let long = seconds(5_000);
    let over = met(search(
        &inner(),
        &outer(3.0),
        200.0 + 1.0e-6,
        seconds(0),
        long,
        seconds(0),
    ));
    let nearest_at = 3.0 / (TAU / 2000.0);
    assert!((seconds_of(over) - nearest_at).abs() < 1.0);
    let under = search(
        &inner(),
        &outer(3.0),
        200.0 - 1.0e-6,
        seconds(0),
        long,
        seconds(0),
    );
    assert_eq!(under, Progress::Never, "no distance under 200 is ever met");
}

#[test]
fn orbits_that_do_not_come_to_the_same_distances_never_meet_and_are_not_searched() {
    let meeting = Meeting::new(&inner(), &circle(5000.0, 9000.0, 0.0), 250.0, seconds(0)).unwrap();
    let mut state = MeetingSearch::starting(seconds(0)).unwrap();
    let mut steps = 1000;
    let progress = meeting
        .search(&mut state, seconds(1_000_000), &mut steps)
        .unwrap();
    assert_eq!(progress, Progress::Never);
    assert_eq!(steps, 1000);
}

#[test]
fn the_other_that_goes_by_a_clock_ahead_is_met_where_that_clock_has_it() {
    // A clock 300 seconds ahead has the outer circle 0.3 x pi radians further on.
    let ahead = seconds(300);
    let found = met(search(
        &inner(),
        &outer(3.0 - TAU * 300.0 / 2000.0),
        250.0,
        seconds(0),
        seconds(10_000),
        ahead,
    ));
    let expected = when_the_circles_meet(3.0, 250.0);
    assert!((seconds_of(found) - expected).abs() < 1.0e-6);
}

#[test]
fn a_meeting_a_very_long_time_after_the_start_of_time_is_as_exact() {
    // 10^6 rounds of both, so that the two are where they were at time 0: two thousand million seconds.
    let long_after = 2_000_000_000;
    let found = met(search(
        &inner(),
        &outer(3.0),
        250.0,
        seconds(long_after),
        seconds(long_after + 10_000),
        seconds(0),
    ));
    let expected = when_the_circles_meet(3.0, 250.0);
    let after = (found.units - i128::from(long_after) * i128::from(GRID)) as f64 / f64::from(GRID);
    assert!((after - expected).abs() < 1.0e-6, "{after} for {expected}");
}

#[test]
fn a_body_on_a_hyperbola_meets_on_the_way_and_never_after_it_has_gone() {
    let other = circle(1200.0, 2000.0, 1.44);
    // (A hyperbola with its nearest point 100 from the centre, on the x axis, at time 0.)
    let body = orbit(200.0, -0.5, 0.0, 300.0, 0.0, [0.0, 0.0, 1.0]);
    let found = met(search(
        &body,
        &other,
        300.0,
        seconds(-1_000),
        seconds(10_000),
        seconds(0),
    ));
    assert!(apart(&body, &other, found, seconds(0)) <= 300.0);
    assert!(apart(&body, &other, on_the_grid(found.units - 1), seconds(0)) > 300.0);
    // And a long time after it has gone past them all there is nothing to search for.
    let gone = search(
        &body,
        &other,
        300.0,
        seconds(5_000),
        seconds(1_000_000),
        seconds(0),
    );
    assert_eq!(gone, Progress::Never);
}

#[test]
fn a_body_that_goes_the_other_way_round_meets_sooner() {
    // The inner body backward: the angle between them closes at the sum of their rates.
    let body = circle(1000.0, -1000.0, 0.0);
    let found = met(search(
        &body,
        &outer(3.0),
        250.0,
        seconds(0),
        seconds(10_000),
        seconds(0),
    ));
    let angle = libm::acos((1000.0 * 1000.0 + 1200.0 * 1200.0 - 250.0 * 250.0) / 2_400_000.0);
    // The outer is at 3 + w t and the inner at -2 w t: apart by 3 + 3 w t, which comes to a whole turn less the angle.
    let expected = (TAU - angle - 3.0) / (TAU / 2000.0 + TAU / 1000.0);
    assert!((seconds_of(found) - expected).abs() < 1.0e-6);
}

#[test]
fn a_body_at_the_edge_on_its_way_out_is_not_met_again_until_it_comes_back() {
    let distance = 250.0;
    // The instant the two are `distance` apart on their way apart: the second root of the circles.
    let angle = libm::acos((2_440_000.0 - distance * distance) / 2_400_000.0);
    let out = (3.0 + angle) / (TAU / 2000.0);
    let just_after = on_the_grid((out * f64::from(GRID)) as i128 + 1_000);
    let found = met(search(
        &inner(),
        &outer(3.0),
        distance,
        just_after,
        seconds(10_000),
        seconds(0),
    ));
    // (The next time round is a synodic period later: 2,000 seconds after the first meeting.)
    let next = when_the_circles_meet(3.0, distance) + 2000.0;
    assert!(
        (seconds_of(found) - next).abs() < 1.0e-5,
        "{} for {next}",
        seconds_of(found)
    );
}

#[test]
fn what_is_no_distance_and_no_orbit_is_refused() {
    assert!(Meeting::new(&inner(), &outer(0.0), 0.0, seconds(0)).is_err());
    assert!(Meeting::new(&inner(), &outer(0.0), -1.0, seconds(0)).is_err());
    assert!(Meeting::new(&inner(), &outer(0.0), f64::NAN, seconds(0)).is_err());
    let mut bad = inner();
    bad.radius = wide(-1.0);
    assert!(Meeting::new(&bad, &outer(0.0), 1.0, seconds(0)).is_err());
}

/// An orbit that goes between `low` and `high` from the centre, in a plane tilted by `tilt` about x.
fn between(low: f64, high: f64, periapsis: f64, phase: f64, tilt: f64, way: f64) -> Elements {
    let radius = 0.5 * (low + high);
    // (A centre of G M = 10^12, so that the periods are of the orbits of one world.)
    let period = TAU * libm::sqrt(radius * radius * radius / 1.0e12);
    orbit(
        radius,
        low / radius,
        periapsis,
        way * period,
        phase,
        [0.0, -libm::sin(tilt), libm::cos(tilt)],
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn no_dense_sampling_finds_the_two_within_the_distance_before_the_instant_found(
        low in 1_000.0f64..30_000.0,
        // (Not under 41,000: an orbit that does not reach within 9,000 of 50,000 never meets, which is another test.)
        high in 42_000.0f64..90_000.0,
        periapsis in 0.0f64..TAU,
        phase in 0.0f64..TAU,
        tilt in -0.3f64..0.3,
        its_phase in 0.0f64..TAU,
        way in prop_oneof![Just(1.0f64), Just(-1.0f64)],
    ) {
        let body = between(low, high, periapsis, phase, tilt, way);
        let other = between(50_000.0, 54_000.0, 0.7, its_phase, 0.0, 1.0);
        let distance = 9_000.0;
        let until = 600;
        let progress = search(&body, &other, distance, seconds(0), seconds(until), seconds(0));
        let end = match progress {
            Progress::Met(time) => {
                prop_assert!(apart(&body, &other, time, seconds(0)) <= distance);
                if time.units > 0 {
                    prop_assert!(
                        apart(&body, &other, on_the_grid(time.units - 1), seconds(0)) > distance
                    );
                }
                seconds_of(time)
            }
            Progress::Clear => until as f64,
            other => return Err(TestCaseError::fail(format!("{other:?}"))),
        };
        // (Nothing is before the start: two that are within the distance at once are not sampled.)
        let samples = if end > 0.0 { 600 } else { 0 };
        for index in 0..samples {
            let time = on_the_grid((end * f64::from(index) / f64::from(samples) * f64::from(GRID)) as i128);
            let there = apart(&body, &other, time, seconds(0));
            prop_assert!(there > distance, "{there} at {} of {end}", seconds_of(time));
        }
    }
}

// ---- a body that goes by a path in place of its ellipse ----

/// The other body's ellipse with something added: it strays by `bulge` of its distance, `times` as often as it goes round.
#[derive(Debug)]
struct Straying {
    radius: f64,
    period: f64,
    phase: f64,
    bulge: f64,
    times: f64,
}

impl Followed for Straying {
    fn state(&self, at: f64) -> ([f64; 3], [f64; 3]) {
        let rate = TAU / self.period;
        let angle = self.phase + rate * at;
        let out = self.radius * (1.0 + self.bulge * libm::sin(self.times * angle));
        let outward = self.radius * self.bulge * self.times * rate * libm::cos(self.times * angle);
        let (sine, cosine) = (libm::sin(angle), libm::cos(angle));
        (
            [out * cosine, out * sine, 0.0],
            [
                outward * cosine - out * rate * sine,
                outward * sine + out * rate * cosine,
                0.0,
            ],
        )
    }
}

fn straying(bulge: f64) -> Straying {
    Straying {
        radius: 1200.0,
        period: 2000.0,
        phase: 3.0,
        bulge,
        times: 5.0,
    }
}

/// How far `inner` is from the body on the path at a time.
fn apart_from_path(path: &Straying, time: f64, ahead: f64) -> f64 {
    let angle = TAU / 1000.0 * time;
    let (place, _) = path.state(time + ahead);
    let gap = [
        1000.0 * libm::cos(angle) - place[0],
        1000.0 * libm::sin(angle) - place[1],
    ];
    libm::sqrt(gap[0] * gap[0] + gap[1] * gap[1])
}

fn search_following(path: Straying, distance: f64, ahead: i64) -> Progress {
    let meeting = Meeting::new(&inner(), &outer(3.0), distance, seconds(ahead))
        .unwrap()
        .following(Arc::new(path));
    let mut state = MeetingSearch::starting(seconds(0)).unwrap();
    meeting
        .search(&mut state, seconds(10_000), &mut { u32::MAX })
        .unwrap()
}

#[test]
fn a_path_that_is_the_ellipse_is_met_when_the_ellipse_is() {
    let by_path = met(search_following(straying(0.0), 250.0, 0));
    let expected = when_the_circles_meet(3.0, 250.0);
    assert!(
        (seconds_of(by_path) - expected).abs() < 1.0e-6,
        "{} for {expected}",
        seconds_of(by_path)
    );
}

#[test]
fn a_body_on_a_path_is_met_the_first_time_the_path_comes_within_the_distance() {
    // Several strays and distances and clocks ahead, each held against looking at every thousandth of a second (the two close at under 10 voxels a second).
    for (bulge, distance, ahead) in [
        (0.05, 250.0, 0),
        (-0.08, 320.0, 0),
        (0.08, 300.0, 300),
        (-0.03, 205.0, -450),
    ] {
        let path = straying(bulge);
        let step = 1.0e-3;
        let by_looking = (0..10_000_000)
            .map(|index| f64::from(index) * step)
            .find(|&time| apart_from_path(&path, time, ahead as f64) <= distance)
            .unwrap_or_else(|| panic!("they meet: {bulge} {distance} {ahead}"));
        let found = met(search_following(straying(bulge), distance, ahead));
        let found = seconds_of(found);
        assert!(
            found <= by_looking + 1.0e-6 && found > by_looking - step - 1.0e-6,
            "{bulge} {distance} {ahead}: {found} against {by_looking}"
        );
        // It is not where the ellipse alone would be met.
        let by_ellipse = Meeting::new(&inner(), &outer(3.0), distance, seconds(ahead))
            .unwrap()
            .search(
                &mut MeetingSearch::starting(seconds(0)).unwrap(),
                seconds(10_000),
                &mut { u32::MAX },
            )
            .unwrap();
        assert!(
            !matches!(by_ellipse, Progress::Met(time) if (seconds_of(time) - found).abs() < 0.1),
            "{bulge}: the path made no difference"
        );
    }
}

#[test]
fn a_path_that_comes_nearer_than_its_ellipse_ever_does_is_still_searched() {
    // The ellipse keeps 200 voxels from the inner circle, and the path comes to within 140: a distance of 170 is met on the path alone.
    let found = met(search_following(straying(0.05), 170.0, 0));
    assert!(apart_from_path(&straying(0.05), seconds_of(found), 0.0) <= 170.0 + 1.0e-6);
    assert!(apart_from_path(&straying(0.05), seconds_of(found) - 0.01, 0.0) > 170.0);
}
