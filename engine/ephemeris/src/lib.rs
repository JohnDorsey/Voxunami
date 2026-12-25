//! Where a natural body is at a time, from a computed series (`docs/specs/time-warp-spec.md`, section 5): sums of periodic terms, evaluated in `f64` with `libm`, so the same
//! to the bit on every machine. A series is data: what it is a series of is for whoever wrote it (the real solar system's are made by `tools/make_ephemerides.py`).
//!
//! Each term is `amplitude * t^power * cos(a0 + a1 t + a2 t^2 + a3 t^3 + a4 t^4)`, with `t` the seconds since time 0 of the world over [`Ephemeris::seconds_per_unit`].
//! **Outside [`Ephemeris::valid`] the series goes on without growing**: the powers of the amplitudes are held at the end of the range and the polynomials carry on as straight
//! lines from it, so that a date of any size gives a place (which is not promised to be anyone's) and no place jumps at the ends. (The speed steps there by the rate the slow parts
//! were changing at, which for a sky is nothing to speak of.)

use binary_codec::{ByteReader, ByteWriter, DecodeError};

/// The highest power of the time an amplitude may carry.
pub const HIGHEST_POWER: u8 = 5;

/// The most terms one series may have: far above what the sky takes (the whole theory of the Moon is under 40,000) and small enough to read.
pub const MOST_TERMS: usize = 100_000;

/// One periodic term.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Term {
    pub power: u8,
    pub amplitude: f64,
    /// The coefficients of the polynomial in `t` that the cosine is taken of, lowest first.
    pub argument: [f64; 5],
}

/// A sum of terms.
pub type Series = Vec<Term>;

/// What the series of a body are series of.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// The three coordinates, in voxels, and an angle in radians by which the place is turned about the third axis (none, if there are no terms).
    Rectangular {
        coordinates: [Series; 3],
        turn: Series,
    },
    /// The longitude (what is added to the polynomial `mean_longitude`) and the latitude, in radians, and the distance, in voxels, referred to a plane that tips: `tip` is the
    /// two quantities P and Q of the plane, each `t` times a polynomial in `t` (the mean ecliptic of date against that of J2000, for the Moon).
    Spherical {
        mean_longitude: [f64; 5],
        coordinates: [Series; 3],
        tip: [[f64; 5]; 2],
    },
}

/// Where a body is, from what it goes round, at any time.
#[derive(Clone, Debug, PartialEq)]
pub struct Ephemeris {
    /// How many seconds a unit of `t` is.
    pub seconds_per_unit: f64,
    /// The seconds since time 0 between which the series are what their maker says of them.
    pub valid: [f64; 2],
    /// The rows of the matrix that takes a place in the frame of the series to the frame it is wanted in.
    pub axes: [[f64; 3]; 3],
    pub shape: Shape,
}

/// The time a series is evaluated at: `t`, and where the amplitudes and the curves of the polynomials are held (`t` itself inside the range).
struct Moment {
    t: f64,
    held: f64,
    /// The powers of `held`.
    powers: [f64; HIGHEST_POWER as usize + 1],
    /// Whether `t` is inside the range, so that what is held changes with it.
    inside: bool,
}

/// A value and how fast it changes with `t`.
#[derive(Clone, Copy)]
struct Changing {
    value: f64,
    rate: f64,
}

impl Moment {
    fn new(t: f64, range: [f64; 2]) -> Self {
        let held = t.clamp(range[0], range[1]);
        let mut powers = [1.0; HIGHEST_POWER as usize + 1];
        for power in 1..powers.len() {
            powers[power] = powers[power - 1] * held;
        }
        Self {
            t,
            held,
            powers,
            inside: held == t,
        }
    }

    /// The polynomial at `held`, carried on as a straight line beyond it.
    fn polynomial(&self, [a0, a1, a2, a3, a4]: [f64; 5]) -> Changing {
        let held = self.held;
        let value = a0 + held * (a1 + held * (a2 + held * (a3 + held * a4)));
        let rate = a1 + held * (2.0 * a2 + held * (3.0 * a3 + held * 4.0 * a4));
        Changing {
            value: value + rate * (self.t - held),
            rate,
        }
    }

    fn sum(&self, series: &[Term]) -> Changing {
        let mut sum = Changing {
            value: 0.0,
            rate: 0.0,
        };
        for term in series {
            let argument = self.polynomial(term.argument);
            let (sine, cosine) = libm::sincos(argument.value);
            let power = usize::from(term.power);
            let size = term.amplitude * self.powers[power];
            sum.value += size * cosine;
            sum.rate -= size * sine * argument.rate;
            if self.inside && power > 0 {
                sum.rate +=
                    term.amplitude * f64::from(term.power) * self.powers[power - 1] * cosine;
            }
        }
        sum
    }
}

fn plus(first: Changing, second: Changing) -> Changing {
    Changing {
        value: first.value + second.value,
        rate: first.rate + second.rate,
    }
}

fn times(first: Changing, second: Changing) -> Changing {
    Changing {
        value: first.value * second.value,
        rate: first.rate * second.value + first.value * second.rate,
    }
}

fn scaled(factor: f64, changing: Changing) -> Changing {
    Changing {
        value: factor * changing.value,
        rate: factor * changing.rate,
    }
}

/// The cosine and the sine of an angle.
fn cosine_and_sine(angle: Changing) -> (Changing, Changing) {
    let (sine, cosine) = libm::sincos(angle.value);
    (
        Changing {
            value: cosine,
            rate: -sine * angle.rate,
        },
        Changing {
            value: sine,
            rate: cosine * angle.rate,
        },
    )
}

impl Ephemeris {
    /// Where the body is `seconds` after time 0 of the world (before it, if negative), from what it goes round, and how fast it moves, in voxels and voxels a second.
    pub fn state(&self, seconds: f64) -> ([f64; 3], [f64; 3]) {
        let range = self.valid.map(|end| end / self.seconds_per_unit);
        let moment = Moment::new(seconds / self.seconds_per_unit, range);
        let place = match &self.shape {
            Shape::Rectangular { coordinates, turn } => {
                let [x, y, z] = [0, 1, 2].map(|axis| moment.sum(&coordinates[axis]));
                if turn.is_empty() {
                    [x, y, z]
                } else {
                    let (cosine, sine) = cosine_and_sine(moment.sum(turn));
                    [
                        plus(times(cosine, x), scaled(-1.0, times(sine, y))),
                        plus(times(sine, x), times(cosine, y)),
                        z,
                    ]
                }
            }
            Shape::Spherical {
                mean_longitude,
                coordinates,
                tip,
            } => {
                let [longitude, latitude, distance] =
                    [0, 1, 2].map(|axis| moment.sum(&coordinates[axis]));
                let longitude = plus(longitude, moment.polynomial(*mean_longitude));
                let (cos_longitude, sin_longitude) = cosine_and_sine(longitude);
                let (cos_latitude, sin_latitude) = cosine_and_sine(latitude);
                let flat = times(distance, cos_latitude);
                let x = times(flat, cos_longitude);
                let y = times(flat, sin_longitude);
                let z = times(distance, sin_latitude);
                // The matrix of the plane's tipping (Laskar's P and Q), as ELP2000-82B's reader has it. Outside the range the plane stays as it was at the end of it: P and Q
                // are sines, and a straight line would leave them.
                let held = moment.held;
                let of_held = Changing {
                    value: held,
                    rate: if moment.inside { 1.0 } else { 0.0 },
                };
                let [p, q] = tip.map(|[c0, c1, c2, c3, c4]| {
                    let polynomial = Changing {
                        value: c0 + held * (c1 + held * (c2 + held * (c3 + held * c4))),
                        rate: (c1 + held * (2.0 * c2 + held * (3.0 * c3 + held * 4.0 * c4)))
                            * of_held.rate,
                    };
                    times(of_held, polynomial)
                });
                let one = Changing {
                    value: 1.0,
                    rate: 0.0,
                };
                let under = plus(one, scaled(-1.0, plus(times(p, p), times(q, q))));
                let root = libm::sqrt(under.value.max(0.0));
                let ra = scaled(
                    2.0,
                    Changing {
                        value: root,
                        rate: if root > 0.0 {
                            under.rate / (2.0 * root)
                        } else {
                            0.0
                        },
                    },
                );
                let across = scaled(2.0, times(p, q));
                let p_squared = plus(one, scaled(-2.0, times(p, p)));
                let q_squared = plus(one, scaled(-2.0, times(q, q)));
                let (p_tipped, q_tipped) = (times(p, ra), times(q, ra));
                let middle = plus(plus(p_squared, q_squared), scaled(-1.0, one));
                [
                    plus(
                        plus(times(p_squared, x), times(across, y)),
                        times(p_tipped, z),
                    ),
                    plus(
                        plus(times(across, x), times(q_squared, y)),
                        scaled(-1.0, times(q_tipped, z)),
                    ),
                    plus(
                        plus(scaled(-1.0, times(p_tipped, x)), times(q_tipped, y)),
                        times(middle, z),
                    ),
                ]
            }
        };
        let turned = |row: [f64; 3], of: [f64; 3]| row[0] * of[0] + row[1] * of[1] + row[2] * of[2];
        let values = place.map(|coordinate| coordinate.value);
        let rates = place.map(|coordinate| coordinate.rate / self.seconds_per_unit);
        (
            self.axes.map(|row| turned(row, values)),
            self.axes.map(|row| turned(row, rates)),
        )
    }

    /// Whether this is a series that can be evaluated: the numbers are numbers, a unit is a length of time, the range is one, and no power or count is over what is allowed.
    pub fn check(&self) -> Result<(), &'static str> {
        let finite = |values: &[f64]| values.iter().all(|value| value.is_finite());
        if !(self.seconds_per_unit > 0.0 && self.seconds_per_unit.is_finite()) {
            return Err("a unit of time is a number of seconds above nothing");
        }
        if !(finite(&self.valid) && self.valid[0] < self.valid[1]) {
            return Err("the range of a series is from a time to a later one");
        }
        if !self.axes.iter().all(|row| finite(row)) {
            return Err("the axes of a series are numbers");
        }
        let series: [&[Term]; 4] = match &self.shape {
            Shape::Rectangular { coordinates, turn } => {
                [&coordinates[0], &coordinates[1], &coordinates[2], turn]
            }
            Shape::Spherical {
                mean_longitude,
                coordinates,
                tip,
            } => {
                if !(finite(mean_longitude) && finite(&tip[0]) && finite(&tip[1])) {
                    return Err("the polynomials of a series are numbers");
                }
                [&coordinates[0], &coordinates[1], &coordinates[2], &[]]
            }
        };
        for terms in series {
            if terms.len() > MOST_TERMS {
                return Err("a series has too many terms");
            }
            for term in terms {
                if term.power > HIGHEST_POWER {
                    return Err("a term carries a higher power of the time than is allowed");
                }
                if !(term.amplitude.is_finite() && finite(&term.argument)) {
                    return Err("a term is made of numbers");
                }
            }
        }
        Ok(())
    }

    /// How many bytes [`Ephemeris::encode`] writes, to within a few: what a reader must have room for.
    pub fn encoded_length(&self) -> usize {
        const BYTES_OF_A_TERM: usize = 1 + 6 * 8;
        let terms: usize = match &self.shape {
            Shape::Rectangular { coordinates, turn } => {
                coordinates.iter().map(Vec::len).sum::<usize>() + turn.len()
            }
            Shape::Spherical { coordinates, .. } => coordinates.iter().map(Vec::len).sum(),
        };
        // (The kind, the unit, the range, the axes, the polynomials of a spherical shape and a count for each series.)
        1 + 8 * (1 + 2 + 9 + 15) + 4 * 5 + terms * BYTES_OF_A_TERM
    }

    /// The bytes of the series, as a rail holds them in a file and on the wire.
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        let spherical = matches!(self.shape, Shape::Spherical { .. });
        writer.write_u8(u8::from(spherical));
        let numbers = |writer: &mut ByteWriter, values: &[f64]| {
            for value in values {
                writer.write_u64(value.to_bits());
            }
        };
        numbers(&mut writer, &[self.seconds_per_unit]);
        numbers(&mut writer, &self.valid);
        for row in &self.axes {
            numbers(&mut writer, row);
        }
        let series = |writer: &mut ByteWriter, terms: &[Term]| {
            writer.write_varint(terms.len() as u64);
            for term in terms {
                writer.write_u8(term.power);
                numbers(writer, &[term.amplitude]);
                numbers(writer, &term.argument);
            }
        };
        match &self.shape {
            Shape::Rectangular { coordinates, turn } => {
                for terms in coordinates.iter().chain([turn]) {
                    series(&mut writer, terms);
                }
            }
            Shape::Spherical {
                mean_longitude,
                coordinates,
                tip,
            } => {
                numbers(&mut writer, mean_longitude);
                numbers(&mut writer, &tip[0]);
                numbers(&mut writer, &tip[1]);
                for terms in coordinates {
                    series(&mut writer, terms);
                }
            }
        }
        writer.into_bytes()
    }

    /// The series of bytes [`Ephemeris::encode`] wrote. Refuses what [`Ephemeris::check`] refuses, a shape nobody knows, bytes that end too soon and bytes after the end.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        fn number(reader: &mut ByteReader<'_>) -> Result<f64, DecodeError> {
            Ok(f64::from_bits(reader.read_u64()?))
        }
        fn numbers<const COUNT: usize>(
            reader: &mut ByteReader<'_>,
        ) -> Result<[f64; COUNT], DecodeError> {
            let mut values = [0.0; COUNT];
            for value in &mut values {
                *value = number(reader)?;
            }
            Ok(values)
        }
        fn series(reader: &mut ByteReader<'_>) -> Result<Series, DecodeError> {
            /// A term: a byte and six numbers.
            const BYTES_OF_A_TERM: usize = 1 + 6 * 8;
            let count = usize::try_from(reader.read_varint()?)
                .ok()
                .filter(|count| *count <= MOST_TERMS)
                .filter(|count| *count <= reader.remaining().len() / BYTES_OF_A_TERM)
                .ok_or(DecodeError::Invalid(
                    "a series with more terms than it holds",
                ))?;
            let mut terms = Vec::with_capacity(count);
            for _ in 0..count {
                terms.push(Term {
                    power: reader.read_u8()?,
                    amplitude: number(reader)?,
                    argument: numbers(reader)?,
                });
            }
            Ok(terms)
        }
        let mut reader = ByteReader::new(bytes);
        let spherical = match reader.read_u8()? {
            0 => false,
            1 => true,
            _ => return Err(DecodeError::Invalid("a series of a shape nobody knows")),
        };
        let seconds_per_unit = number(&mut reader)?;
        let valid = numbers(&mut reader)?;
        let axes = [
            numbers(&mut reader)?,
            numbers(&mut reader)?,
            numbers(&mut reader)?,
        ];
        let shape = if spherical {
            let mean_longitude = numbers(&mut reader)?;
            let tip = [numbers(&mut reader)?, numbers(&mut reader)?];
            Shape::Spherical {
                mean_longitude,
                tip,
                coordinates: [
                    series(&mut reader)?,
                    series(&mut reader)?,
                    series(&mut reader)?,
                ],
            }
        } else {
            Shape::Rectangular {
                coordinates: [
                    series(&mut reader)?,
                    series(&mut reader)?,
                    series(&mut reader)?,
                ],
                turn: series(&mut reader)?,
            }
        };
        reader.finish()?;
        let ephemeris = Self {
            seconds_per_unit,
            valid,
            axes,
            shape,
        };
        ephemeris.check().map_err(DecodeError::Invalid)?;
        Ok(ephemeris)
    }
}

#[cfg(test)]
mod tests;
