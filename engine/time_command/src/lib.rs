//! `/time` (`docs/specs/time-warp-spec.md`, phase 4): shows the date of the sky and the rate of time, sets the rate, and sets or moves the date. Setting is for ops until an
//! administrator says otherwise (the permission is `engine:time`, with `.rate`, `.set` and `.skip`).
//!
//! **A date is counted from the day the world began** and says nothing of a calendar: until the sky has the real dates of history (phase 6) the command does not pretend
//! to. The rate is a whole number of ticks of the sky for each tick of play, up to what the server allows; 1 is the pace of play and 0 stops the sky.

use namespaced_id::NamespacedId;
use plugin_host::{Argument, CommandClass, CommandSpec, DefaultAccess, Plugin, Registrar};
use server::ServerWorld;
use world_storage::describe_sky_date;

/// The command `/time`.
#[derive(Debug, Default)]
pub struct TimePlugin;

impl Plugin for TimePlugin {
    fn id(&self) -> NamespacedId {
        "engine:time".parse().expect("constant identifier is valid")
    }

    fn register(&self, registrar: &mut Registrar<'_>) {
        registrar.command(
            CommandSpec::new("time", "the date of the sky and the rate of time")
                .class(CommandClass::Read)
                .runs_alone()
                .subcommand(CommandSpec::new(
                    "show",
                    "tells the date and the rate (the same as /time alone)",
                ))
                .subcommand(
                    CommandSpec::new(
                        "rate",
                        "sets how many ticks of the sky go in a tick of play: 1 is the pace of play, 0 stops the sky",
                    )
                    .class(CommandClass::Change)
                    .default_access(DefaultAccess::Ops)
                    .argument(Argument::word("rate")),
                )
                .subcommand(
                    CommandSpec::new(
                        "set",
                        "sets the date to an amount of time after the world began (before it if negative), in seconds, minutes, hours, days or years",
                    )
                    .class(CommandClass::Change)
                    .default_access(DefaultAccess::Ops)
                    .argument(Argument::word("amount"))
                    .argument(Argument::word("unit").optional()),
                )
                .subcommand(
                    CommandSpec::new(
                        "skip",
                        "moves the date on by an amount of time (back if negative), in seconds, minutes, hours, days or years",
                    )
                    .class(CommandClass::Change)
                    .default_access(DefaultAccess::Ops)
                    .argument(Argument::word("amount"))
                    .argument(Argument::word("unit").optional()),
                ),
            |context, client, arguments| {
                let who = context
                    .world()
                    .nickname(client)
                    .map_or_else(|| "someone".to_owned(), ToString::to_string);
                let world = context.world();
                let outcome = match arguments.subcommand() {
                    ["rate"] => set_the_rate(world, arguments.word(0), &who),
                    ["set"] | ["skip"] => {
                        let unit = arguments.present(1).then(|| arguments.word(1));
                        let moving = arguments.subcommand() == ["skip"];
                        move_the_date(world, arguments.word(0), unit, moving, &who)
                    }
                    _ => Ok(describe(world)),
                };
                context.answer(client, outcome);
            },
        );
    }
}

/// How many seconds a unit is, or `None` for a word that is no unit. A year is a Julian year of 365.25 days.
pub fn seconds_in(unit: &str) -> Option<f64> {
    Some(match unit {
        "s" | "second" | "seconds" => 1.0,
        "min" | "minute" | "minutes" => 60.0,
        "h" | "hour" | "hours" => 3_600.0,
        "d" | "day" | "days" => 86_400.0,
        "y" | "year" | "years" => 31_557_600.0,
        _ => return None,
    })
}

/// An amount of time, `amount` of `unit` (seconds if none), as ticks of the sky at `ticks_per_second`, or why it is not one.
pub fn ticks_of(amount: &str, unit: Option<&str>, ticks_per_second: u32) -> Result<i64, String> {
    let number: f64 = amount
        .parse()
        .ok()
        .filter(|number: &f64| number.is_finite())
        .ok_or_else(|| format!("\"{amount}\" is not an amount of time"))?;
    let seconds = match unit {
        None => 1.0,
        Some(unit) => seconds_in(unit).ok_or_else(|| {
            format!("\"{unit}\" is not a unit of time: use seconds, minutes, hours, days or years")
        })?,
    };
    let ticks = number * seconds * f64::from(ticks_per_second);
    // (Within what a date can be, with room for it to be added to.)
    if ticks.abs() > 4.0e18 {
        return Err("that is more time than the sky can hold".to_owned());
    }
    Ok(ticks.round() as i64)
}

/// Said where a rate above 1 is set (the spec's rule while encounters are not computed, `docs/specs/time-warp-spec.md` section 4): at a high rate a tick is long, and a ship on a
/// rail that goes through the reach of a moon between two ticks is not pulled by it, though it would be at another rate.
pub const ENCOUNTERS_ARE_NOT_COMPUTED: &str = " (not yet built: a ship that passes through the reach of a moon between two ticks is not pulled by it, and what happens to it depends on the rate)";

fn describe(world: &ServerWorld) -> String {
    let ticks_per_second = world.ticks_per_second();
    let date = describe_sky_date(world.data().sky_date(), ticks_per_second);
    let asked = world.time_rate();
    let going = world.time_rate_in_force();
    let rate = match (asked, going) {
        (1, _) => "the rate is 1, the pace of play".to_owned(),
        (0, 0) => "the sky stands (rate 0)".to_owned(),
        (_, now) if now == asked => {
            format!("the rate is {asked}, {asked} ticks of the sky for each of play")
        }
        _ => format!(
            "the rate asked for is {asked}, held at 1 for now by something that is free in the world"
        ),
    };
    format!("the date is {date}; {rate}")
}

fn set_the_rate(world: &mut ServerWorld, word: &str, who: &str) -> Result<String, String> {
    let rate: u64 = word
        .parse()
        .map_err(|_| format!("\"{word}\" is not a rate: use a whole number, 0 to stop the sky"))?;
    let most = world.max_time_rate();
    if rate > most {
        return Err(format!("this server allows a rate of at most {most}"));
    }
    if rate == world.time_rate() {
        return Ok(describe(world));
    }
    world.set_time_rate(rate);
    let line = match rate {
        1 => format!("{who} set time to the pace of play"),
        0 => format!("{who} stopped the sky"),
        _ => format!(
            "{who} set the rate of time to {rate}: {rate} ticks of the sky for each tick of play"
        ),
    };
    world.say_to_everyone(&line);
    let warning = if rate > 1 {
        ENCOUNTERS_ARE_NOT_COMPUTED
    } else {
        ""
    };
    Ok(format!("the rate is {rate} from the next tick{warning}"))
}

fn move_the_date(
    world: &mut ServerWorld,
    amount: &str,
    unit: Option<&str>,
    relative: bool,
    who: &str,
) -> Result<String, String> {
    let ticks = ticks_of(amount, unit, world.ticks_per_second())?;
    let now = world.data().sky_date();
    let date = if relative {
        now.checked_add(ticks)
            .ok_or_else(|| "that is more time than the sky can hold".to_owned())?
    } else {
        ticks
    };
    world.set_date(date);
    world.say_to_everyone(&format!(
        "{who} set the date to {}",
        describe_sky_date(date, world.ticks_per_second())
    ));
    Ok(format!(
        "the date is {}",
        describe_sky_date(date, world.ticks_per_second())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_of_time_is_ticks_of_the_sky_in_the_unit_it_is_given_in() {
        assert_eq!(ticks_of("1", None, 20), Ok(20));
        assert_eq!(ticks_of("1.5", Some("minutes"), 20), Ok(1_800));
        assert_eq!(ticks_of("-2", Some("h"), 20), Ok(-144_000));
        assert_eq!(ticks_of("1", Some("year"), 20), Ok(631_152_000));
        assert_eq!(ticks_of("0.0", Some("days"), 20), Ok(0));
        // A tenth of a tick is none, and half is rounded away.
        assert_eq!(ticks_of("0.04", None, 20), Ok(1));
        assert_eq!(ticks_of("0.02", None, 20), Ok(0));
    }

    #[test]
    fn an_amount_that_is_no_amount_or_too_much_is_refused_with_words() {
        for (amount, unit) in [
            ("soon", None),
            ("nan", None),
            ("inf", None),
            ("1", Some("fortnights")),
        ] {
            let error = ticks_of(amount, unit, 20).unwrap_err();
            assert!(
                error.contains(amount) || error.contains("fortnights"),
                "{error}"
            );
        }
        assert!(
            ticks_of("1e30", Some("years"), 20)
                .unwrap_err()
                .contains("more time")
        );
    }
}
