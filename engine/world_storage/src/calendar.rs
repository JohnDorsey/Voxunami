//! The calendar of a sky (`docs/specs/time-warp-spec.md`, section 5): what day and time a sky date is, and the other way. **Julian before 15 October 1582, Gregorian from then**,
//! as historians write dates; a year before 1 AD is said as BC (there is no year 0). Time 0 of a world is noon of 1 January 2000, which is what the bodies of a sky that has
//! computed series are placed by, and only such a sky is given dates: elsewhere a sky date is an amount of time since the world began ([`crate::describe_sky_date`]).
//!
//! The time of day is that of the sky's own uniform clock, which the turning Earth has kept to within minutes for a few centuries and was hours apart from in antiquity.

/// The Julian day number of 1 January 2000, whose noon is time 0 of a world.
const DAY_OF_TIME_ZERO: i64 = 2_451_545;
/// The Julian day number of 15 October 1582, the first day of the Gregorian calendar.
const FIRST_GREGORIAN_DAY: i64 = 2_299_161;
const SECONDS_IN_A_DAY: i64 = 86_400;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The calendar of a sky that has computed series: the dates all of them are good for, in seconds from time 0. A date outside them is still a date of the calendar, and is
/// called approximate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkyCalendar {
    pub first: i64,
    pub last: i64,
}

impl SkyCalendar {
    /// The dates both are good for (one that has no date in common with the other has none that is not approximate).
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self {
            first: self.first.max(other.first),
            last: self.last.min(other.last),
        }
    }

    /// "20 July 1969, 20:17", with "(approximate)" after it if the sky is not promised to be right then.
    pub fn describe(self, date: i64, ticks_per_second: u32) -> String {
        let said = CalendarTime::of_date(date, ticks_per_second).describe();
        let seconds = i128::from(date).div_euclid(i128::from(ticks_per_second.max(1)));
        if (i128::from(self.first)..i128::from(self.last)).contains(&seconds) {
            said
        } else {
            format!("{said} (approximate)")
        }
    }
}

/// A day of the calendar and a time of it. The year is counted as astronomers do: 0 is 1 BC, -1 is 2 BC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarTime {
    pub year: i64,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// The number of a day of the Julian calendar (`gregorian` false) or the Gregorian.
fn day_number(year: i64, month: i64, day: i64, gregorian: bool) -> i64 {
    let shift = i64::from(month <= 2);
    let years = year + 4800 - shift;
    let months = month + 12 * shift - 3;
    let common = day + (153 * months + 2) / 5 + 365 * years + years.div_euclid(4);
    if gregorian {
        common - years.div_euclid(100) + years.div_euclid(400) - 32_045
    } else {
        common - 32_083
    }
}

/// The year, month and day of a day number.
fn day_of_number(number: i64) -> (i64, u8, u8) {
    let mut f = number + 1401;
    if number >= FIRST_GREGORIAN_DAY {
        f += (4 * number + 274_277).div_euclid(146_097) * 3 / 4 - 38;
    }
    let e = 4 * f + 3;
    let g = e.rem_euclid(1461) / 4;
    let h = 5 * g + 2;
    let day = (h % 153) / 5 + 1;
    let month = (h / 153 + 2) % 12 + 1;
    let year = e.div_euclid(1461) - 4716 + (14 - month) / 12;
    // (Both are from 1 to 31.)
    (year, month as u8, day as u8)
}

impl CalendarTime {
    /// The day and time of the sky date `date`, in ticks of a clock of `ticks_per_second` from noon of 1 January 2000, to the minute it is in.
    pub fn of_date(date: i64, ticks_per_second: u32) -> Self {
        let per_second = i128::from(ticks_per_second.max(1));
        let since_midnight =
            i128::from(date).div_euclid(per_second) + i128::from(SECONDS_IN_A_DAY / 2);
        let days = since_midnight.div_euclid(i128::from(SECONDS_IN_A_DAY));
        let seconds = since_midnight.rem_euclid(i128::from(SECONDS_IN_A_DAY)) as i64;
        // (A date is at most 2^63 ticks, some 10^14 days.)
        let (year, month, day) = day_of_number(DAY_OF_TIME_ZERO + days as i64);
        Self {
            year,
            month,
            day,
            hour: (seconds / 3600) as u8,
            minute: (seconds / 60 % 60) as u8,
        }
    }

    /// The sky date of this day and time, or `None` if there is no such day (30 February, or one of the ten days of October 1582 that were left out) or it is more ticks than
    /// a date holds.
    pub fn date(self, ticks_per_second: u32) -> Option<i64> {
        if !(1..=12).contains(&self.month)
            || self.hour > 23
            || self.minute > 59
            || self.year.unsigned_abs() > 1_000_000_000_000
        {
            return None;
        }
        let gregorian = (self.year, self.month, self.day) >= (1582, 10, 15);
        let number = day_number(
            self.year,
            i64::from(self.month),
            i64::from(self.day),
            gregorian,
        );
        if day_of_number(number) != (self.year, self.month, self.day) {
            return None;
        }
        let seconds = i128::from(number - DAY_OF_TIME_ZERO) * i128::from(SECONDS_IN_A_DAY)
            - i128::from(SECONDS_IN_A_DAY / 2)
            + i128::from(self.hour) * 3600
            + i128::from(self.minute) * 60;
        i64::try_from(seconds * i128::from(ticks_per_second)).ok()
    }

    /// "15 March 44 BC, 12:00".
    pub fn describe(self) -> String {
        let month = MONTHS[usize::from(self.month.clamp(1, 12)) - 1];
        let year = if self.year > 0 {
            self.year.to_string()
        } else {
            format!("{} BC", 1 - self.year)
        };
        format!(
            "{} {month} {year}, {:02}:{:02}",
            self.day, self.hour, self.minute
        )
    }

    /// The day and time of the words `1969-07-20` and `20:17` (noon if the time is left out); a year before 1 AD has BC after it, `44BC-03-15`. `None` if they are not such
    /// words; whether there is such a day is for [`CalendarTime::date`].
    pub fn parse(day: &str, time: Option<&str>) -> Option<Self> {
        let number = |word: &str| -> Option<i64> {
            (!word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| word.parse().ok())
                .flatten()
        };
        let mut parts = day.split('-');
        let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let year = match year.len().checked_sub(2) {
            Some(end) if year.is_char_boundary(end) && year[end..].eq_ignore_ascii_case("bc") => {
                1 - number(&year[..end]).filter(|year| *year > 0)?
            }
            _ => number(year).filter(|year| *year > 0)?,
        };
        let (hour, minute) = match time {
            Some(time) => {
                let (hour, minute) = time.split_once(':')?;
                (number(hour)?, number(minute)?)
            }
            None => (12, 0),
        };
        Some(Self {
            year,
            month: u8::try_from(number(month)?).ok()?,
            day: u8::try_from(number(day)?).ok()?,
            hour: u8::try_from(hour).ok()?,
            minute: u8::try_from(minute).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICKS: u32 = 20;

    fn at(year: i64, month: u8, day: u8, hour: u8, minute: u8) -> CalendarTime {
        CalendarTime {
            year,
            month,
            day,
            hour,
            minute,
        }
    }

    /// The Julian day of a sky date.
    fn julian_day(date: i64) -> f64 {
        date as f64 / f64::from(TICKS) / 86_400.0 + 2_451_545.0
    }

    #[test]
    fn days_that_are_known_have_their_julian_days() {
        for (time, day) in [
            (at(2000, 1, 1, 12, 0), 2_451_545.0),
            (at(1969, 7, 20, 20, 17), 2_440_423.345_138_889),
            (at(1582, 10, 15, 0, 0), 2_299_160.5),
            (at(1582, 10, 4, 0, 0), 2_299_159.5),
            // The battle of Hastings, and the day Caesar was killed (44 BC is the astronomers' -43).
            (at(1066, 10, 14, 12, 0), 2_110_701.0),
            (at(-43, 3, 15, 12, 0), 1_705_426.0),
            // The first day of the Julian period, and the ends of what is promised.
            (at(-4712, 1, 1, 12, 0), 0.0),
            (at(-2999, 1, 1, 0, 0), 625_673.5),
            (at(3000, 1, 1, 0, 0), 2_816_787.5),
        ] {
            let date = time.date(TICKS).unwrap();
            assert!(
                (julian_day(date) - day).abs() < 1.0e-6,
                "{time:?}: {} for {day}",
                julian_day(date)
            );
            assert_eq!(CalendarTime::of_date(date, TICKS), time);
        }
    }

    #[test]
    fn every_day_follows_the_one_before_across_the_change_of_calendar_and_the_year_before_one() {
        let next = |time: CalendarTime| {
            CalendarTime::of_date(time.date(TICKS).unwrap() + 86_400 * i64::from(TICKS), TICKS)
        };
        assert_eq!(next(at(1582, 10, 4, 12, 0)), at(1582, 10, 15, 12, 0));
        assert_eq!(next(at(0, 12, 31, 12, 0)), at(1, 1, 1, 12, 0));
        // (1500 is a leap year of the Julian calendar, 1700 is none of the Gregorian, 2000 is one.)
        assert_eq!(next(at(1500, 2, 28, 12, 0)), at(1500, 2, 29, 12, 0));
        assert_eq!(next(at(1700, 2, 28, 12, 0)), at(1700, 3, 1, 12, 0));
        assert_eq!(next(at(2000, 2, 28, 12, 0)), at(2000, 2, 29, 12, 0));
        assert_eq!(next(at(-4, 2, 28, 12, 0)), at(-4, 2, 29, 12, 0));
        // Every day for three thousand years round the change, forward and back to the same number.
        let mut number = day_number(100, 1, 1, false);
        while number < day_number(3100, 1, 1, true) {
            let (year, month, day) = day_of_number(number);
            let time = at(year, month, day, 12, 0);
            assert_eq!(
                time.date(TICKS).map(julian_day),
                Some(number as f64),
                "{number}: {time:?}"
            );
            number += 1;
        }
    }

    #[test]
    fn a_date_the_sky_is_not_promised_for_is_called_approximate() {
        let calendar = SkyCalendar {
            first: -1000,
            last: 1000,
        };
        let ticks = i64::from(TICKS);
        assert_eq!(calendar.describe(0, TICKS), "1 January 2000, 12:00");
        assert_eq!(
            calendar.describe(-1000 * ticks, TICKS),
            "1 January 2000, 11:43"
        );
        assert_eq!(
            calendar.describe(-1000 * ticks - 1, TICKS),
            "1 January 2000, 11:43 (approximate)"
        );
        assert_eq!(
            calendar.describe(1000 * ticks, TICKS),
            "1 January 2000, 12:16 (approximate)"
        );
        // Two skies together are good where both are.
        let other = SkyCalendar {
            first: -5000,
            last: 10,
        };
        assert_eq!(
            calendar.and(other),
            SkyCalendar {
                first: -1000,
                last: 10
            }
        );
    }

    #[test]
    fn a_day_that_never_was_has_no_date() {
        for time in [
            at(1582, 10, 5, 12, 0),
            at(1582, 10, 14, 12, 0),
            at(2001, 2, 29, 12, 0),
            at(2001, 4, 31, 12, 0),
            at(2001, 0, 1, 12, 0),
            at(2001, 13, 1, 12, 0),
            at(2001, 1, 0, 12, 0),
            at(2001, 1, 1, 24, 0),
            at(2001, 1, 1, 12, 60),
            at(i64::MAX, 1, 1, 12, 0),
            at(1_000_000_000_000, 1, 1, 12, 0),
        ] {
            assert_eq!(time.date(TICKS), None, "{time:?}");
        }
    }

    #[test]
    fn any_date_at_all_is_some_day() {
        for date in [i64::MIN, -1, 0, 1, i64::MAX] {
            let time = CalendarTime::of_date(date, TICKS);
            assert!(
                (1..=12).contains(&time.month) && time.hour < 24,
                "{date}: {time:?}"
            );
        }
        // A tick before noon is still the minute before.
        assert_eq!(CalendarTime::of_date(-1, TICKS), at(2000, 1, 1, 11, 59));
    }

    #[test]
    fn a_day_is_said_with_its_month_and_read_from_numbers() {
        assert_eq!(at(1969, 7, 20, 20, 17).describe(), "20 July 1969, 20:17");
        assert_eq!(at(-43, 3, 15, 9, 5).describe(), "15 March 44 BC, 09:05");
        assert_eq!(at(79, 8, 24, 12, 0).describe(), "24 August 79, 12:00");
        assert_eq!(
            CalendarTime::parse("1969-07-20", Some("20:17")),
            Some(at(1969, 7, 20, 20, 17))
        );
        assert_eq!(
            CalendarTime::parse("44BC-3-15", None),
            Some(at(-43, 3, 15, 12, 0))
        );
        assert_eq!(
            CalendarTime::parse("1bc-01-01", Some("0:00")),
            Some(at(0, 1, 1, 0, 0))
        );
        for (day, time) in [
            ("1969", None),
            ("1969-07", None),
            ("1969-07-20-1", None),
            ("-1969-07-20", None),
            ("0-07-20", None),
            ("0BC-07-20", None),
            ("BC-07-20", None),
            ("é-07-20", None),
            ("1969-07-20", Some("2017")),
            ("1969-07-20", Some("20:-1")),
            ("1969-07-20", Some("999:00")),
            ("1969-+7-20", None),
        ] {
            assert_eq!(CalendarTime::parse(day, time), None, "{day} {time:?}");
        }
    }
}
