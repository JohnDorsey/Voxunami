//! Groups, rules, bans, delegation, the log and the questions (scripting-spec.md 7), through a server as a player types them.

use plugin_host::{RuleKeeper, Rules};

use super::*;

/// What a program that runs a server is handed of the rules and the log.
#[derive(Clone, Default)]
struct KeptRules {
    texts: Log,
    records: Log,
    notes: Log,
    /// Why the rules cannot be written, if they cannot.
    failure: Option<&'static str>,
    /// The same of the log.
    log_failure: Option<&'static str>,
}

impl RuleKeeper for KeptRules {
    fn keep(&mut self, rules: &str) -> Result<(), String> {
        note(&self.texts, rules.to_owned());
        self.failure.map_or(Ok(()), |why| Err(why.to_owned()))
    }

    fn record(&mut self, line: &str) -> Result<(), String> {
        note(&self.records, line.to_owned());
        self.log_failure.map_or(Ok(()), |why| Err(why.to_owned()))
    }

    fn keep_function_powers(&mut self, _text: &str) -> Result<(), String> {
        Ok(())
    }

    fn note(&mut self, line: &str) {
        note(&self.notes, line.to_owned());
    }
}

/// `/build` and `/ship push|hold` are for everyone, `/warp` for ops, `/vault` for nobody.
fn plugin_to_rule() -> Box<dyn Plugin> {
    plugin("test:ruled", |registrar| {
        let command = |name| CommandSpec::new(name, "does").class(CommandClass::Change);
        registrar.command(command("build"), |context, client, _| {
            context.reply(client, "built");
        });
        registrar.command(
            command("ship")
                .subcommand(CommandSpec::new("push", "pushes"))
                .subcommand(CommandSpec::new("hold", "holds")),
            |context, client, arguments| context.reply(client, arguments.subcommand()[0]),
        );
        registrar.command(
            command("warp").default_access(DefaultAccess::Ops),
            |context, client, _| context.reply(client, "warped"),
        );
        registrar.command(
            command("vault").default_access(DefaultAccess::Nobody),
            |context, client, _| context.reply(client, "opened"),
        );
    })
}

/// A server whose root is the first to join, with these rules.
fn ruled(rules: Rules, ops: Ops) -> Rig {
    ruled_at(0, rules, ops)
}

/// The same, in a world whose clock has gone `clock` ticks already.
fn ruled_at(clock: u64, rules: Rules, ops: Ops) -> Rig {
    let game = game();
    let mut world = sample_world(&game);
    world.set_clock(clock);
    let layout = world.main().overrides.layout().clone();
    let block = layout.channel_index(&id("core:block")).unwrap();
    let host = PluginHost::new(vec![plugin_to_rule()], &world)
        .unwrap()
        .with_roots(Roots::of([key_of(1)]))
        .with_ops(ops)
        .with_rules(rules);
    let malformed = host.malformed_messages_counter();
    let (listener, connector) = loopback_listener();
    let server = Server::new(
        ServerConfig::new(id("test_game:game")),
        world,
        &game.registries(),
        Box::new(host),
        Box::new(listener),
    )
    .unwrap();
    Rig {
        server,
        connector,
        block,
        malformed,
        declared: Vec::new(),
        checked: Ok(()),
        joined: 0,
    }
}

/// Root, `player_2` and `player_3`.
fn three() -> (Rig, Client, Client, Client) {
    three_with(Rules::none())
}

fn three_with(rules: Rules) -> (Rig, Client, Client, Client) {
    let mut rig = ruled(rules, Ops::none());
    let mut root = rig.join();
    let mut second = rig.join();
    let mut third = rig.join();
    rig.server.step();
    let _ = (root.replies(), second.replies(), third.replies());
    (rig, root, second, third)
}

fn name(ordinal: u8) -> String {
    let nickname = if ordinal == 1 {
        "player".to_owned()
    } else {
        format!("player_{ordinal}")
    };
    format!("{nickname} ({})", short_key_of(ordinal))
}

/// Each command and the one line it is answered with.
fn script(rig: &mut Rig, client: &mut Client, lines: &[(&str, &str)]) {
    for (command, reply) in lines {
        assert_eq!(say(rig, client, command), [*reply], "{command}");
    }
}

#[test]
fn a_group_given_and_denied_commands_gives_and_takes_them_from_its_members() {
    let (mut rig, mut root, mut second, mut third) = three();
    let second_name = name(2);
    script(
        &mut rig,
        &mut root,
        &[
            (
                "/perm group create Builders",
                "there is now a group builders",
            ),
            (
                "/perm group create builders",
                "there is a group builders already",
            ),
            ("/perm group members builders", "builders has no members"),
            (
                "/perm group add builders player_2",
                &format!("{second_name} is now in builders"),
            ),
            (
                "/perm group add builders player_2",
                &format!("{second_name} is in builders already"),
            ),
            ("/perm group list", "the groups: everyone, op, builders"),
            (
                "/perm grant builders warp",
                "group builders is now allowed test:warp",
            ),
            (
                "/perm grant builders test:warp",
                "group builders is allowed test:warp already",
            ),
            (
                "/perm deny everyone ship",
                "everyone is now denied test:ship",
            ),
            (
                "/perm grant builders ship.hold",
                "group builders is now allowed test:ship.hold",
            ),
        ],
    );
    assert_eq!(second.replies(), ["you are now in builders"]);
    script(
        &mut rig,
        &mut second,
        &[
            ("/warp", "warped"),
            ("/ship hold", "hold"),
            (
                "/ship push",
                "you may not use /ship push: a rule denies it to everyone",
            ),
        ],
    );
    script(
        &mut rig,
        &mut third,
        &[
            ("/warp", "you may not use /warp: it is for ops"),
            (
                "/ship hold",
                "you may not use /ship hold: a rule denies it to everyone",
            ),
        ],
    );
    script(
        &mut rig,
        &mut root,
        &[
            // root is bound by none of it
            ("/ship push", "push"),
            (
                "/perm revoke builders warp",
                "taken back from group builders: the allow of test:warp",
            ),
            (
                "/perm revoke builders warp",
                "group builders has no rule on test:warp",
            ),
            (
                "/perm group delete builders",
                "the group builders is gone, with 1 rule about it",
            ),
        ],
    );
    script(
        &mut rig,
        &mut second,
        &[
            ("/warp", "you may not use /warp: it is for ops"),
            (
                "/ship hold",
                "you may not use /ship hold: a rule denies it to everyone",
            ),
        ],
    );
}

#[test]
fn a_player_who_is_an_exception_takes_one_rule_and_a_conflict_in_both_ways_refuses_and_why_says_so()
{
    let (mut rig, mut root, mut second, _third) = three();
    let second_name = name(2);
    script(
        &mut rig,
        &mut root,
        &[
            ("/perm group create red", "there is now a group red"),
            (
                "/perm group add red player_2",
                &format!("{second_name} is now in red"),
            ),
            ("/perm deny red build", "group red is now denied test:build"),
            // everything of the pack, to the one player: not narrower than the deny in what it covers
            (
                "/perm grant player_2 test:*",
                &format!("{second_name} is now allowed test:*"),
            ),
        ],
    );
    let _ = second.replies();
    assert_eq!(
        say(&mut rig, &mut second, "/build"),
        ["you may not use /build: a rule denies it to group red"]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm why player_2 /build"),
        [
            format!("{second_name} may not use /build"),
            "decided by: group red may not use test:build".to_owned(),
            format!("not narrower, so the deny wins over: {second_name} may use test:*"),
            "A rule beats another when it is at least as narrow both in what it covers and in whom it is about, and narrower in one; of the rules that none beats, a deny wins.".to_owned(),
        ]
    );
    // the same command said for the player is narrower in whom, and as narrow in what
    say(&mut rig, &mut root, "/perm grant player_2 build");
    assert_eq!(say(&mut rig, &mut second, "/build"), ["built"]);
    let why = say(&mut rig, &mut root, "/perm why player_2 build");
    assert_eq!(why[0], format!("{second_name} may use /build"));
    assert_eq!(
        why[1],
        format!("decided by: {second_name} may use test:build")
    );
    assert!(
        why.contains(&"beaten by a narrower rule: group red may not use test:build".to_owned()),
        "{why:?}"
    );
}

#[test]
fn a_deny_of_a_command_covers_its_subcommands_and_an_allow_does_not() {
    let (mut rig, mut root, mut second, _third) = three();
    let second_name = name(2);
    script(
        &mut rig,
        &mut root,
        &[
            (
                "/perm deny player_2 ship",
                &format!("{second_name} is now denied test:ship"),
            ),
            (
                "/perm grant player_2 ship",
                "/ship does nothing by itself: name one of its subcommands, or test:ship.* for all of them",
            ),
        ],
    );
    assert_eq!(
        say(&mut rig, &mut second, "/ship push"),
        ["you may not use /ship push: a rule denies it to you"]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm why player_2 /ship push")[3],
        "A deny of a command covers its subcommands; an allow does not."
    );
}

#[test]
fn a_ban_wins_over_every_allow_stands_under_a_new_name_and_only_root_writes_or_lifts_one() {
    let (mut rig, mut root, mut second, mut third) = three();
    let second_name = name(2);
    script(
        &mut rig,
        &mut root,
        &[
            (
                "/perm grant player_2 build",
                &format!("{second_name} is now allowed test:build"),
            ),
            (
                "/perm ban player_2",
                &format!("{second_name} is now banned from every command"),
            ),
            ("/perm ban player", "root cannot be banned"),
            (
                "/perm grant everyone perm.ban",
                "/perm ban is only ever root's: it cannot be granted",
            ),
        ],
    );
    assert_eq!(second.replies(), ["you are now banned from every command"]);
    assert_eq!(
        say(&mut rig, &mut second, "/build"),
        ["you may not use /build: you are banned from it"]
    );
    // what one is, and help, are anyone's
    assert_eq!(
        say(&mut rig, &mut second, "/perm"),
        [
            "you may use what everyone may".to_owned(),
            format!("{second_name} is banned from every command"),
        ]
    );
    assert_eq!(
        say(&mut rig, &mut second, "/help"),
        ["/help [COMMAND]: lists the commands; /help NAME says what one does"]
    );
    // a ban is of the key: leaving and coming back under another name changes nothing
    assert_eq!(
        say(&mut rig, &mut root, "/perm why player_2 build")[1],
        format!("decided by: {second_name} is banned from every command")
    );
    assert_eq!(
        say(&mut rig, &mut third, "/perm unban player_2"),
        ["you may not use /perm unban: only root may"]
    );
    script(
        &mut rig,
        &mut root,
        &[
            (
                "/perm revoke player_2 *",
                &format!("taken back from {second_name}: the allow of test:build"),
            ),
            (
                "/perm revoke player_2 *",
                &format!(
                    "{second_name} has no rule (what is banned is taken back with /perm unban)"
                ),
            ),
            (
                "/perm unban player_2",
                &format!("{second_name} is no longer banned from every command"),
            ),
            (
                "/perm unban player_2",
                &format!("{second_name} has no such ban"),
            ),
            (
                "/perm ban everyone ship.push",
                "everyone is now banned from test:ship.push",
            ),
        ],
    );
    assert_eq!(
        second.replies(),
        ["you are no longer banned from every command"]
    );
    assert_eq!(
        say(&mut rig, &mut second, "/ship push"),
        ["you may not use /ship push: it is banned for everyone"]
    );
    assert_eq!(say(&mut rig, &mut second, "/build"), ["built"]);
}

#[test]
fn a_rule_given_for_a_time_ends_when_the_worlds_clock_has_gone_that_far() {
    let (mut rig, mut root, mut second, _third) = three();
    let second_name = name(2);
    assert_eq!(
        say(&mut rig, &mut root, "/perm grant player_2 warp for 3s"),
        [format!(
            "{second_name} is now allowed test:warp for 3s of the server running"
        )]
    );
    assert_eq!(say(&mut rig, &mut second, "/warp"), ["warped"]);
    assert_eq!(
        say(&mut rig, &mut root, "/perm rules player_2"),
        [format!("{second_name} may use test:warp (for another 3s)")]
    );
    // 60 ticks at 20 a second, of which the commands above have used a few
    for _ in 0..60 {
        rig.server.step();
    }
    assert_eq!(
        say(&mut rig, &mut second, "/warp"),
        ["you may not use /warp: it is for ops"]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm rules"),
        ["there are no rules"]
    );
    for (wrong, why) in [
        (
            "/perm grant player_2 warp for ever",
            "a time is a whole number and s, m, h or d, like 30m: not ever",
        ),
        (
            "/perm grant player_2 warp 3s",
            "usage: /perm grant WHO WHAT [for TIME]",
        ),
        (
            "/perm deny player_2 warp for",
            "usage: /perm deny WHO WHAT [for TIME]",
        ),
    ] {
        assert_eq!(say(&mut rig, &mut root, wrong), [why], "{wrong}");
    }
}

#[test]
fn one_given_the_commands_of_rules_gives_and_takes_only_what_they_hold_and_no_longer_than_they_do()
{
    let (mut rig, mut root, mut second, mut third) = three();
    let (second_name, third_name) = (name(2), name(3));
    assert_eq!(
        say(&mut rig, &mut second, "/perm grant player_3 build"),
        ["you may not use /perm grant: only root may"]
    );
    for command in [
        "/perm grant player_2 perm.grant",
        "/perm grant player_2 perm.revoke",
        "/perm grant player_2 perm.deny",
        "/perm grant player_2 warp for 1h",
        "/perm deny player_3 ship.push",
    ] {
        say(&mut rig, &mut root, command);
    }
    let _ = second.replies();
    script(
        &mut rig,
        &mut second,
        &[
            (
                "/perm grant player_3 vault",
                "you may not use /vault yourself, so you may not change who does",
            ),
            // a pack holds commands this one does not hold
            (
                "/perm grant player_3 test:*",
                "you may not use /vault yourself, so you may not change who does",
            ),
            (
                "/perm grant player_3 warp",
                "you may use /warp only for another 1h: give a time no longer than that",
            ),
            (
                "/perm grant player_3 warp for 2h",
                "you may use /warp only for another 1h: give a time no longer than that",
            ),
            (
                "/perm grant player_3 warp for 30m",
                &format!("{third_name} is now allowed test:warp for 30m of the server running"),
            ),
            // what refuses a command they hold is theirs to take back
            (
                "/perm revoke player_3 ship.push",
                &format!("taken back from {third_name}: the deny of test:ship.push"),
            ),
            (
                "/perm grant player_3 gone:thing",
                "there is no command /thing",
            ),
            (
                "/perm revoke player_3 gone:thing",
                &format!("{third_name} has no rule on gone:thing"),
            ),
        ],
    );
    assert_eq!(say(&mut rig, &mut third, "/warp"), ["warped"]);
    // a deny of their own stops them handing it on
    say(&mut rig, &mut root, "/perm deny player_2 build");
    let _ = second.replies();
    assert_eq!(
        say(&mut rig, &mut second, "/perm grant player_3 build"),
        ["you may not use /build yourself, so you may not change who does"]
    );
    assert_eq!(
        say(&mut rig, &mut second, "/perm revoke player_2 build"),
        ["you may not use /build yourself, so you may not change who does"],
        "nor lift it from themselves"
    );
    assert!(
        say(&mut rig, &mut root, "/perm rules player_2")
            .contains(&format!("{second_name} may not use test:build")),
        "it stands"
    );
}

#[test]
fn a_manager_says_who_is_in_their_group_and_nothing_else() {
    let (mut rig, mut root, mut second, mut third) = three();
    let (second_name, third_name) = (name(2), name(3));
    for command in [
        "/perm group create red",
        "/perm group create blue",
        "/perm group manage red player_2",
    ] {
        say(&mut rig, &mut root, command);
    }
    script(
        &mut rig,
        &mut root,
        &[
            (
                "/perm group manage red player_2",
                &format!("{second_name} does already say who is in red"),
            ),
            (
                "/perm group manage op player_2",
                "only root says who is an op",
            ),
            (
                "/perm group manage red everyone",
                "a group that everyone manages has no manager: name a player or a group",
            ),
        ],
    );
    assert_eq!(
        say(&mut rig, &mut second, "/perm"),
        ["you may use what everyone may", "you say who is in: red"]
    );
    assert_eq!(
        say(&mut rig, &mut second, "/help perm")
            .iter()
            .take(2)
            .collect::<Vec<_>>(),
        [
            "/perm [group]: says what you may use",
            "/perm group add|remove|members: says and changes who is in a group",
        ]
    );
    script(
        &mut rig,
        &mut second,
        &[
            (
                "/perm group add red player_3",
                &format!("{third_name} is now in red"),
            ),
            (
                "/perm group members red",
                &format!("the members of red: {third_name}"),
            ),
            (
                "/perm group add blue player_3",
                "you may not use /perm group add: you do not manage blue",
            ),
            (
                "/perm group members blue",
                "you may not use /perm group members: you do not manage blue",
            ),
            (
                "/perm group add op player_2",
                "you may not use /perm group add: only root says who is an op",
            ),
            (
                "/perm group delete red",
                "you may not use /perm group delete: only root may",
            ),
            (
                "/perm grant red warp",
                "you may not use /perm grant: only root may",
            ),
            (
                "/perm group remove red player_3",
                &format!("{third_name} is no longer in red"),
            ),
        ],
    );
    assert_eq!(
        third.replies(),
        ["you are now in red", "you are no longer in red"]
    );
    // a group may manage too, and a ban stops a manager
    say(&mut rig, &mut root, "/perm group manage blue group:red");
    say(&mut rig, &mut root, "/perm group add red player_3");
    let _ = third.replies();
    assert_eq!(
        say(&mut rig, &mut third, "/perm group add blue player_3"),
        [format!("{third_name} is now in blue")]
    );
    say(&mut rig, &mut root, "/perm ban player_2 perm.group");
    let _ = second.replies();
    assert_eq!(
        say(&mut rig, &mut second, "/perm group add red player_3"),
        ["you may not use /perm group add: you are banned from it"]
    );
}

#[test]
fn the_questions_say_who_may_what_a_player_may_and_what_was_refused_them() {
    let (mut rig, mut root, mut second, _third) = three();
    let (second_name, third_name) = (name(2), name(3));
    for command in [
        "/perm group create pilots",
        "/perm group add pilots player_2",
        "/perm grant pilots warp",
        "/perm deny player_3 build",
    ] {
        say(&mut rig, &mut root, command);
    }
    let _ = second.replies();
    assert_eq!(
        say(&mut rig, &mut root, "/perm who warp"),
        [
            "a new player may not use /warp: no rule, and it is for ops only".to_owned(),
            format!("root may: {}", name(1)),
            "the ops may: no rule, and it is for ops".to_owned(),
            "group pilots may: group pilots may use test:warp".to_owned(),
            format!("{second_name} may: group pilots may use test:warp"),
        ]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm who /build"),
        [
            "a new player may use /build: no rule, and it is for everyone".to_owned(),
            format!("root may: {}", name(1)),
            format!("{third_name} may not: {third_name} may not use test:build"),
        ]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm what player_3"),
        [
            format!(
                "{third_name} may use: /help, /perm, /perm become_root, /screen dismiss, /shared_function call, /shared_function grant, /shared_function revoke, /shared_function mark, /shared_function unmark, /shared_function lend, /shared_function take_back, /shared_function list, /shared_function rules, /shared_function why, /shared_function calls, /shared_variable grant, /shared_variable revoke, /shared_variable list, /shared_variable rules, /shared_variable why, /ship push, /ship hold, create_shared_variables, create_shared_functions"
            ),
            format!(
                "{third_name} may not use: /build, /perm group add, /perm group remove, /perm group members, /perm group list, /perm group create, /perm group delete, /perm group manage, /perm group unmanage, /perm grant, /perm deny, /perm revoke, /perm ban, /perm unban, /perm why, /perm what, /perm who, /perm rules, /perm log, /vault, /warp, code, observe_other_players, show_screens_to_others"
            ),
        ]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm what player"),
        [format!("{} is root and may use everything", name(1))]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm why player_2"),
        [format!("{second_name} has been refused nothing lately")]
    );
    say(&mut rig, &mut second, "/vault");
    for _ in 0..40 {
        rig.server.step();
    }
    assert_eq!(
        say(&mut rig, &mut root, "/perm why player_2"),
        [format!(
            "3s ago {second_name} was refused /vault: only root may"
        )]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm why player_2 vault"),
        [
            format!("{second_name} may not use /vault"),
            "no rule, and only root may".to_owned(),
        ]
    );
    for (wrong, why) in [
        (
            "/perm who ship",
            "/ship does nothing by itself: name one of its subcommands",
        ),
        (
            "/perm who nothing",
            "there is no command nothing; /help lists them",
        ),
        (
            "/perm who ship.*",
            "ship.* is not one command: name one, like /ship push",
        ),
        (
            "/perm rules nobody_here",
            "there is no group or player nobody_here here: name a group, a connected player or a key",
        ),
    ] {
        assert_eq!(say(&mut rig, &mut root, wrong), [why], "{wrong}");
    }
}

#[test]
fn each_change_is_written_with_who_made_it_and_the_rules_are_handed_back_to_be_kept() {
    let kept = KeptRules::default();
    let (mut rig, mut root, _second, _third) =
        three_with(Rules::none().kept_by(Box::new(kept.clone())));
    let second = key_of(2);
    script(
        &mut rig,
        &mut root,
        &[("/perm log", "nothing has been changed")],
    );
    for command in [
        "/perm group create red",
        "/perm group add red player_2",
        "/perm grant red warp",
        // what changes nothing is written nowhere
        "/perm grant red warp",
        "/perm revoke red build",
    ] {
        say(&mut rig, &mut root, command);
    }
    assert_eq!(
        lines(&kept.texts).last().unwrap(),
        &format!("group red\nmember red {second}\nallow group red test:warp\n")
    );
    assert_eq!(lines(&kept.texts).len(), 3);
    let records = lines(&kept.records);
    assert_eq!(records.len(), 3, "{records:?}");
    assert!(
        records[2].ends_with(&format!(
            "\t{}\tgroup red is now allowed test:warp",
            name(1)
        )),
        "{records:?}"
    );
    let log = say(&mut rig, &mut root, "/perm log 2");
    assert_eq!(log.len(), 2, "{log:?}");
    assert!(
        log[0].ends_with(&format!("ago, {}: {} is now in red", name(1), name(2))),
        "{log:?}"
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm log 0"),
        ["say how many changes: 1 or more"]
    );
}

#[test]
fn rules_a_server_starts_with_hold_and_one_about_a_plugin_that_is_away_is_kept_and_said_to_be() {
    let kept = KeptRules::default();
    let written = "deny everyone test:build\nallow everyone away:thing.*\n";
    let rules = Rules::read(written, "5\tconsole\tbefore\n")
        .unwrap()
        .kept_by(Box::new(kept.clone()));
    let (mut rig, mut root, mut second, _third) = three_with(rules);
    assert_eq!(
        say(&mut rig, &mut second, "/build"),
        ["you may not use /build: a rule denies it to everyone"]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm rules everyone"),
        [
            "everyone may use away:thing.* (no command here is called that)",
            "everyone may not use test:build",
        ]
    );
    assert!(say(&mut rig, &mut root, "/perm log")[0].ends_with("console: before"));
    say(&mut rig, &mut root, "/perm revoke everyone build");
    assert_eq!(lines(&kept.texts), ["allow everyone away:thing.*\n"]);
}

#[test]
fn a_change_that_cannot_be_written_stands_until_the_server_stops_and_that_is_said() {
    let kept = KeptRules {
        failure: Some("the disk is full"),
        ..KeptRules::default()
    };
    let (mut rig, mut root, mut second, _third) =
        three_with(Rules::none().kept_by(Box::new(kept.clone())));
    assert_eq!(
        say(&mut rig, &mut root, "/perm deny everyone build"),
        [
            "everyone is now denied test:build until the server stops, but the rules could not be written: the disk is full"
        ]
    );
    assert_eq!(
        say(&mut rig, &mut second, "/build"),
        ["you may not use /build: a rule denies it to everyone"]
    );
    assert_eq!(
        lines(&kept.notes),
        ["the rules could not be written: the disk is full"]
    );
    assert_eq!(lines(&kept.records).len(), 1, "the log is written still");
}

#[test]
fn help_of_perm_says_how_rules_decide_to_one_who_deals_in_them() {
    let (mut rig, mut root, mut second, _third) = three();
    let help = say(&mut rig, &mut root, "/help perm");
    assert_eq!(
        help[help.len() - 3..],
        [
            "A ban always wins.",
            "A rule beats another when it is at least as narrow both in what it covers and in whom it is about, and narrower in one; of the rules that none beats, a deny wins.",
            "A deny of a command covers its subcommands; an allow does not.",
        ]
    );
    assert_eq!(
        say(&mut rig, &mut second, "/help perm"),
        ["/perm: says what you may use"]
    );
}

#[test]
fn the_end_of_a_rule_is_a_time_of_the_world_which_a_restart_does_not_set_back() {
    // a world that has run for a long while, on a server that has just started
    let rules = Rules::read(
        "allow everyone test:warp until 1000040\nallow everyone test:vault until 999999\n",
        "",
    )
    .unwrap();
    let mut rig = ruled_at(1_000_000, rules, Ops::none());
    let _root = rig.join();
    let mut second = rig.join();
    rig.server.step();
    let _ = second.replies();
    assert_eq!(say(&mut rig, &mut second, "/warp"), ["warped"]);
    assert_eq!(
        say(&mut rig, &mut second, "/vault"),
        ["you may not use /vault: only root may"],
        "ended before the server started"
    );
    for _ in 0..40 {
        rig.server.step();
    }
    assert_eq!(
        say(&mut rig, &mut second, "/warp"),
        ["you may not use /warp: it is for ops"]
    );
}

#[test]
fn a_date_that_is_set_a_thousand_years_ahead_ends_no_ban() {
    let (mut rig, mut root, mut second, _third) = three();
    say(&mut rig, &mut root, "/perm ban player_2 vault for 1h");
    // (What the one banned was told of it is not what a command is answered with.)
    rig.server.step();
    let _ = second.replies();
    let banned = say(&mut rig, &mut second, "/vault");
    assert!(banned[0].contains("ban"), "{banned:?}");
    let thousand_years = 20 * 60 * 60 * 24 * 365 * 1000;
    let date = rig.server.world().sky_date() + thousand_years;
    rig.server.set_date(date);
    rig.server.step();
    assert!(rig.server.world().elapsed_time() >= thousand_years.cast_unsigned());
    assert_eq!(say(&mut rig, &mut second, "/vault"), banned);
}

#[test]
fn a_timed_rule_or_ban_never_takes_the_place_of_one_that_lasts_longer() {
    let (mut rig, mut root, _second, _third) = three();
    let second_name = name(2);
    let denied = format!(
        "{second_name} is denied test:build for longer than that already: take it back first with /perm revoke"
    );
    let banned = format!(
        "{second_name} is banned from test:vault for longer than that already: take it back first with /perm unban"
    );
    say(&mut rig, &mut root, "/perm deny player_2 build");
    say(&mut rig, &mut root, "/perm ban player_2 vault for 1h");
    for (command, refused) in [
        // when the second ended, the deny would be gone for good
        ("/perm grant player_2 build for 1s", &denied),
        ("/perm deny player_2 build for 1s", &denied),
        ("/perm ban player_2 vault for 1s", &banned),
    ] {
        assert_eq!(
            say(&mut rig, &mut root, command),
            [refused.as_str()],
            "{command}"
        );
    }
    // longer, and for good, may take the place of what ends sooner
    assert_eq!(
        say(&mut rig, &mut root, "/perm ban player_2 vault for 2h"),
        [format!(
            "{second_name} is now banned from test:vault for 2h of the server running"
        )]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm ban player_2 vault"),
        [format!("{second_name} is now banned from test:vault")]
    );
    // and one that has ended stands in nothing's way
    say(&mut rig, &mut root, "/perm grant player_2 warp for 1s");
    for _ in 0..30 {
        rig.server.step();
    }
    assert_eq!(
        say(&mut rig, &mut root, "/perm deny player_2 warp for 1s"),
        [format!(
            "{second_name} is now denied test:warp for 1s of the server running"
        )]
    );
}

#[test]
fn a_time_is_counted_at_the_rate_the_host_is_told_the_server_ticks_at() {
    let game = game();
    let world = sample_world(&game);
    for (rate, ticks) in [(None, 200), (Some(7), 70)] {
        let host = PluginHost::new(vec![plugin_to_rule()], &world)
            .unwrap()
            .with_rules(Rules::none());
        let host = match rate {
            Some(rate) => host.with_ticks_per_second(rate),
            None => host,
        };
        let (listener, connector) = loopback_listener();
        let mut server = Server::new(
            ServerConfig::new(id("test_game:game")),
            sample_world(&game),
            &game.registries(),
            Box::new(host),
            Box::new(listener),
        )
        .unwrap();
        // (the console is root, and writes where the end can be read)
        let said = server.run_console_command("perm deny everyone build for 10s");
        assert_eq!(
            said,
            ["everyone is now denied test:build for 10s of the server running"]
        );
        let rules = server.run_console_command("perm rules");
        assert_eq!(rules, ["everyone may not use test:build (for another 10s)"]);
        for _ in 0..ticks - 1 {
            server.step();
        }
        assert_ne!(
            server.run_console_command("perm rules"),
            ["there are no rules"],
            "{rate:?}: one tick before the end"
        );
        server.step();
        assert_eq!(
            server.run_console_command("perm rules"),
            ["there are no rules"],
            "{rate:?}"
        );
        drop(connector);
    }
}

#[test]
fn a_rule_that_has_ended_is_left_out_of_what_is_written_next() {
    let kept = KeptRules::default();
    let (mut rig, mut root, _second, _third) =
        three_with(Rules::none().kept_by(Box::new(kept.clone())));
    say(&mut rig, &mut root, "/perm deny everyone build for 1s");
    say(&mut rig, &mut root, "/perm ban everyone vault for 1s");
    for _ in 0..30 {
        rig.server.step();
    }
    say(&mut rig, &mut root, "/perm grant everyone warp");
    assert_eq!(
        lines(&kept.texts).last().unwrap(),
        "allow everyone test:warp\n"
    );
}

#[test]
fn a_log_that_cannot_be_written_is_said_and_the_change_is_not_called_a_passing_one() {
    let kept = KeptRules {
        log_failure: Some("the disk is full"),
        ..KeptRules::default()
    };
    let (mut rig, mut root, _second, _third) =
        three_with(Rules::none().kept_by(Box::new(kept.clone())));
    let tail = ", but the log of changes could not be written: the disk is full";
    assert_eq!(
        say(&mut rig, &mut root, "/perm deny everyone build"),
        [format!("everyone is now denied test:build{tail}")]
    );
    assert_eq!(
        say(&mut rig, &mut root, "/perm group add op player_2"),
        [format!("{} is now an op{tail}", name(2))]
    );
    assert_eq!(
        lines(&kept.texts),
        ["deny everyone test:build\n"],
        "the rules were written"
    );
}

#[test]
fn who_says_so_when_no_group_or_player_known_is_otherwise() {
    let (mut rig, mut root, _second, _third) = three();
    let root_line = format!("root may: {}", name(1));
    assert_eq!(
        say(&mut rig, &mut root, "/perm who build"),
        [
            "a new player may use /build: no rule, and it is for everyone",
            root_line.as_str(),
            "and so may every group and player known here",
        ]
    );
    say(&mut rig, &mut root, "/perm deny everyone vault");
    assert_eq!(
        say(&mut rig, &mut root, "/perm who vault"),
        [
            "a new player may not use /vault: everyone may not use test:vault",
            root_line.as_str(),
            "and no group or player known here may either",
        ]
    );
}
