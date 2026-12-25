//! The computed series of a body file's rail (`rail.series`): where the body is from what it goes round, as sums of periodic terms (`ephemeris`). A term is written
//! `[power, amplitude, a0, a1, a2, a3, a4]`, trailing nothings left out.

use ephemeris::{Ephemeris, Series, Shape, Term};
use serde_json::Value;

use crate::walk::{Path, Walk};

const KEYS: [&str; 5] = [
    "seconds_per_unit",
    "valid",
    "axes",
    "rectangular",
    "spherical",
];
const RECTANGULAR_KEYS: [&str; 4] = ["x", "y", "z", "turn"];
const SPHERICAL_KEYS: [&str; 6] = [
    "mean_longitude",
    "tip_p",
    "tip_q",
    "longitude",
    "latitude",
    "distance",
];

pub(crate) fn read_series(walk: &mut Walk, value: &Value, path: &Path) -> Option<Ephemeris> {
    let object = walk.object(value, path, &KEYS)?;
    let unit = walk
        .require(object, "seconds_per_unit", path)
        .and_then(|unit| walk.positive_number(unit, &path.key("seconds_per_unit")));
    let valid = walk
        .require(object, "valid", path)
        .and_then(|valid| numbers::<2>(walk, valid, &path.key("valid")));
    let axes = walk.require(object, "axes", path).and_then(|axes| {
        let path = path.key("axes");
        let rows = walk.array(axes, &path)?;
        if rows.len() != 3 {
            walk.fail(&path, "the axes are three rows of three numbers");
            return None;
        }
        let rows: Vec<Option<[f64; 3]>> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| numbers::<3>(walk, row, &path.index(index)))
            .collect();
        Some([rows[0]?, rows[1]?, rows[2]?])
    });
    let shape = match (object.get("rectangular"), object.get("spherical")) {
        (Some(rectangular), None) => read_rectangular(walk, rectangular, &path.key("rectangular")),
        (None, Some(spherical)) => read_spherical(walk, spherical, &path.key("spherical")),
        _ => {
            walk.fail(
                path,
                "a series is \"rectangular\" (x, y, z) or \"spherical\" (longitude, latitude, distance)",
            );
            None
        }
    };
    let ephemeris = Ephemeris {
        seconds_per_unit: unit?,
        valid: valid?,
        axes: axes?,
        shape: shape?,
    };
    match ephemeris.check() {
        Ok(()) => Some(ephemeris),
        Err(problem) => {
            walk.fail(path, problem);
            None
        }
    }
}

fn read_rectangular(walk: &mut Walk, value: &Value, path: &Path) -> Option<Shape> {
    let object = walk.object(value, path, &RECTANGULAR_KEYS)?;
    let coordinate = |walk: &mut Walk, key: &str| {
        walk.require(object, key, path)
            .and_then(|list| terms(walk, list, &path.key(key)))
    };
    let (x, y, z) = (
        coordinate(walk, "x"),
        coordinate(walk, "y"),
        coordinate(walk, "z"),
    );
    let turn = match object.get("turn") {
        Some(list) => terms(walk, list, &path.key("turn")),
        None => Some(Vec::new()),
    };
    Some(Shape::Rectangular {
        coordinates: [x?, y?, z?],
        turn: turn?,
    })
}

fn read_spherical(walk: &mut Walk, value: &Value, path: &Path) -> Option<Shape> {
    let object = walk.object(value, path, &SPHERICAL_KEYS)?;
    let polynomial = |walk: &mut Walk, key: &str| {
        walk.require(object, key, path)
            .and_then(|list| numbers::<5>(walk, list, &path.key(key)))
    };
    let mean_longitude = polynomial(walk, "mean_longitude");
    let tip_p = polynomial(walk, "tip_p");
    let tip_q = polynomial(walk, "tip_q");
    let coordinate = |walk: &mut Walk, key: &str| {
        walk.require(object, key, path)
            .and_then(|list| terms(walk, list, &path.key(key)))
    };
    let (longitude, latitude, distance) = (
        coordinate(walk, "longitude"),
        coordinate(walk, "latitude"),
        coordinate(walk, "distance"),
    );
    Some(Shape::Spherical {
        mean_longitude: mean_longitude?,
        tip: [tip_p?, tip_q?],
        coordinates: [longitude?, latitude?, distance?],
    })
}

fn numbers<const COUNT: usize>(
    walk: &mut Walk,
    value: &Value,
    path: &Path,
) -> Option<[f64; COUNT]> {
    let list = walk.array(value, path)?;
    if list.len() != COUNT {
        walk.fail(path, format!("{COUNT} numbers, found {}", list.len()));
        return None;
    }
    let mut numbers = [0.0; COUNT];
    for (index, (slot, value)) in numbers.iter_mut().zip(list).enumerate() {
        *slot = walk.number(value, &path.index(index))?;
    }
    Some(numbers)
}

/// The terms of one series. The first term that is wrong ends the reading: a file of a thousand terms must not give a thousand errors.
fn terms(walk: &mut Walk, value: &Value, path: &Path) -> Option<Series> {
    let list = walk.array(value, path)?;
    let mut series = Vec::with_capacity(list.len().min(ephemeris::MOST_TERMS));
    for (index, value) in list.iter().enumerate() {
        let path = path.index(index);
        let values = walk.array(value, &path)?;
        if !(3..=7).contains(&values.len()) {
            walk.fail(
                &path,
                "a term is [power, amplitude, a0, ...], with one to five coefficients",
            );
            return None;
        }
        let power = walk.integer(
            &values[0],
            &path.index(0),
            0,
            i64::from(ephemeris::HIGHEST_POWER),
        )?;
        let amplitude = walk.number(&values[1], &path.index(1))?;
        let mut argument = [0.0; 5];
        for (place, (slot, value)) in argument.iter_mut().zip(&values[2..]).enumerate() {
            *slot = walk.number(value, &path.index(place + 2))?;
        }
        series.push(Term {
            power: u8::try_from(power).ok()?,
            amplitude,
            argument,
        });
    }
    Some(series)
}
