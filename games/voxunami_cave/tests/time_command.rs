//! `/time` (`docs/specs/time-warp-spec.md`, phase 4): who may set the rate and the date, what it says, what the rate does to the world of Cave, and what holds it back.

mod common;

use common::{Player, Rig};
use plugin_host::Roots;

fn key_of(who: u8) -> protocol::PlayerKey {
    game_shell::Identity::from_secret([who; 32]).player_key()
}

fn say(rig: &mut Rig, player: &mut Player, line: &str) -> Vec<String> {
    player.send_command(line);
    rig.step();
    rig.step();
    rig.settle(&mut [player]);
    player.take_command_replies()
}

fn joined(rig: &mut Rig) -> Player {
    let mut player = rig.join([16.5, 110.0, 16.5], 0.0, 0.0);
    rig.settle(&mut [&mut player]);
    player.take_command_replies();
    player
}

#[test]
fn anyone_may_ask_the_time_and_only_an_op_may_set_it() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    let mut other = joined(&mut rig);
    let shown = say(&mut rig, &mut other, "/time");
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        shown[0].starts_with("the date is ")
            && shown[0].contains("the rate is 1, the pace of play"),
        "{shown:?}"
    );
    for command in ["/time rate 10", "/time set 1 day", "/time skip 5"] {
        let refused = say(&mut rig, &mut other, command);
        assert_eq!(refused.len(), 1, "{command}: {refused:?}");
        assert!(
            refused[0].starts_with("you may not use /time ")
                && refused[0].ends_with("it is for ops"),
            "{command}: {refused:?}"
        );
    }
    assert_eq!(rig.server.time_rate(), 1);
    // The root may; a player the root makes an op may too.
    let set = say(&mut rig, &mut root, "/time rate 10");
    assert_eq!(set.len(), 1);
    assert!(
        set[0].starts_with("the rate is 10 from the next tick"),
        "{set:?}"
    );
    // It is said where the rate is set that a ship may pass through the reach of a moon between two ticks and not be pulled by it.
    assert!(
        set[0].contains("passes through the reach of a moon"),
        "{set:?}"
    );
    assert_eq!(rig.server.time_rate(), 10);
    let added = say(&mut rig, &mut root, "/perm group add op player_2");
    assert!(added[0].ends_with(" is now an op"), "{added:?}");
    let by_the_op = say(&mut rig, &mut other, "/time rate 1");
    assert!(
        by_the_op.contains(&"the rate is 1 from the next tick".to_owned()),
        "{by_the_op:?}"
    );
    assert_eq!(rig.server.time_rate(), 1);
}

#[test]
fn a_rate_takes_the_sky_on_by_as_many_ticks_a_tick_and_leaves_the_time_of_play_alone() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    let set = say(&mut rig, &mut root, "/time rate 1000");
    assert!(
        set[0].starts_with("the rate is 1000 from the next tick"),
        "{set:?}"
    );
    let before = rig.server.world().times();
    for _ in 0..10 {
        rig.step();
    }
    let after = rig.server.world().times();
    assert_eq!(after.play - before.play, 10);
    assert_eq!(after.sky_date - before.sky_date, 10_000);
    assert_eq!(after.elapsed - before.elapsed, 10_000);
    assert_eq!(rig.server.time_rate_in_force(), 1_000);
    let shown = say(&mut rig, &mut root, "/time");
    assert!(shown[0].contains("the rate is 1000"), "{shown:?}");
    // And back: the sky goes a tick a tick.
    say(&mut rig, &mut root, "/time rate 1");
    let before = rig.server.world().times();
    rig.step();
    assert_eq!(rig.server.world().times().sky_date - before.sky_date, 1);
}

#[test]
fn a_rate_beyond_what_the_server_allows_or_that_is_no_rate_is_refused_with_words() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    for (command, said) in [
        (
            "/time rate 1000000001",
            "this server allows a rate of at most 1000000000",
        ),
        ("/time rate fast", "\"fast\" is not a rate"),
        ("/time rate -5", "\"-5\" is not a rate"),
        ("/time rate 2.5", "\"2.5\" is not a rate"),
    ] {
        let replies = say(&mut rig, &mut root, command);
        assert!(
            replies.iter().any(|reply| reply.contains(said)),
            "{command}: {replies:?}"
        );
    }
    assert_eq!(rig.server.time_rate(), 1);
    let largest = say(&mut rig, &mut root, "/time rate 1000000000");
    assert!(
        largest[0].starts_with("the rate is 1000000000 from the next tick"),
        "{largest:?}"
    );
}

#[test]
fn the_date_is_set_and_moved_in_the_unit_given_and_the_world_goes_on_from_it() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    let play = rig.server.world().clock();
    let set = say(&mut rig, &mut root, "/time set 2 days");
    assert_eq!(set, ["the date is 2.0 days after the day the world began"]);
    // (And the few ticks that went by while the player was settled.)
    let date = rig.server.world().sky_date();
    assert!(
        (2 * 86_400 * 20..2 * 86_400 * 20 + 100).contains(&date),
        "{date}"
    );
    // A skip moves the date from where it is; a set puts it somewhere.
    let on = say(&mut rig, &mut root, "/time skip 1 day");
    assert_eq!(on, ["the date is 3.0 days after the day the world began"]);
    let skipped = say(&mut rig, &mut root, "/time skip -6 days");
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0].contains("before the day the world began"),
        "{skipped:?}"
    );
    // Play time was not touched by either (it is the ticks that were run).
    assert!(rig.server.world().clock() - play < 100);
    let bad = say(&mut rig, &mut root, "/time set 3 fortnights");
    assert!(
        bad.iter().any(|reply| reply.contains("fortnights")),
        "{bad:?}"
    );
}

#[test]
fn the_screen_says_the_rate_and_the_date_while_the_sky_does_not_go_at_the_pace_of_play() {
    let mut rig = Rig::with_roots(Roots::of([key_of(1)]));
    let mut root = joined(&mut rig);
    assert_eq!(root.time_line(), None);
    say(&mut rig, &mut root, "/time rate 20");
    rig.step();
    rig.settle(&mut [&mut root]);
    let line = root.time_line().expect("a line while the rate is not 1");
    assert!(line.starts_with("time x20 | "), "{line}");
    say(&mut rig, &mut root, "/time rate 0");
    rig.step();
    rig.settle(&mut [&mut root]);
    assert!(root.time_line().unwrap().starts_with("the sky stands | "));
    say(&mut rig, &mut root, "/time rate 1");
    rig.step();
    rig.settle(&mut [&mut root]);
    assert_eq!(root.time_line(), None);
}
