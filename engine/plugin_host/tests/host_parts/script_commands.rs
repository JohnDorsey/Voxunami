//! Commands from code: `commands.name(...)`, the same check and the same words as a typed line, and a result that cannot be
//! mistaken for a success when it is a failure (scripting-spec.md S14, scripting-data-review.md D7).

use super::*;

/// Commands to call: some reply, some give a value, one fails, one is for ops, and there is a tree.
fn plugin_to_call() -> Box<dyn Plugin> {
    plugin("test:call", |registrar| {
        let command = |name, summary| CommandSpec::new(name, summary).class(CommandClass::Change);
        registrar.command(command("number", "gives thirty"), |context, client, _| {
            context.reply(client, "counting");
            context.give(CommandValue::Integer(30));
        });
        registrar.command(
            command("add", "adds two numbers")
                .argument(Argument::number("x"))
                .argument(Argument::number("y")),
            |context, client, arguments| {
                let sum = arguments.number(0) + arguments.number(1);
                context.reply(client, &sum.to_string());
                context.give(CommandValue::Float(sum));
            },
        );
        registrar.command(
            command("speed", "sets a speed")
                .argument(Argument::integer("amount").optional())
                .argument(Argument::choice("unit", &["slow", "fast"]).optional()),
            |context, client, arguments| {
                let amount = if arguments.present(0) {
                    arguments.integer(0).to_string()
                } else {
                    "as it was".to_owned()
                };
                let unit = if arguments.present(1) {
                    arguments.word(1)
                } else {
                    "no unit"
                };
                context.reply(client, &format!("speed {amount}, {unit}"));
            },
        );
        registrar.command(
            command("echo", "says its words").argument(Argument::rest("words").optional()),
            |context, client, arguments| context.reply(client, &arguments.rest(0).join("|")),
        );
        registrar.command(command("refuse", "fails"), |context, _, _| {
            context.fail("no")
        });
        registrar.command(
            command("warp", "warps").default_access(DefaultAccess::Ops),
            |context, client, _| context.reply(client, "warped"),
        );
        registrar.command(
            command("level", "says the level")
                .runs_alone()
                .subcommand(CommandSpec::new("list", "lists them"))
                .subcommand(CommandSpec::new("go", "goes to one").argument(Argument::word("name"))),
            |context, client, arguments| {
                let said = match arguments.subcommand() {
                    [] => "here".to_owned(),
                    ["list"] => "all of them".to_owned(),
                    _ => format!("gone to {}", arguments.word(0)),
                };
                context.reply(client, &said);
            },
        );
        registrar.command(
            command("ship", "works with ships").subcommand(
                CommandSpec::new("push", "pushes")
                    .argument(Argument::number("x"))
                    .argument(Argument::number("y"))
                    .argument(Argument::number("z")),
            ),
            |context, client, arguments| {
                let pushed = format!(
                    "pushed {} {} {}",
                    arguments.number(0),
                    arguments.number(1),
                    arguments.number(2)
                );
                context.reply(client, &pushed);
            },
        );
    })
}

/// A server of the commands of [`calling`] in `world`, with these rules; the first player to join is root.
pub(super) fn calling_in(world: world_storage::WorldData, rules: plugin_host::Rules) -> Rig {
    let game = game();
    let host = PluginHost::new(vec![plugin_to_call()], &world)
        .unwrap()
        .with_roots(Roots::of([key_of(1)]))
        .with_rules(rules);
    let (listener, connector) = loopback_listener();
    let layout = world.main().overrides.layout().clone();
    let block = layout.channel_index(&id("core:block")).unwrap();
    let malformed = host.malformed_messages_counter();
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

/// Root (`player`) and `player_2`, who has been allowed to run code.
pub(super) fn calling() -> (Rig, Client, Client) {
    calling_with(plugin_host::Rules::none())
}

/// The same, with these rules.
pub(super) fn calling_with(rules: plugin_host::Rules) -> (Rig, Client, Client) {
    let mut rig = calling_in(sample_world(&game()), rules);
    let mut root = rig.join();
    let mut second = rig.join();
    rig.server.step();
    say(
        &mut rig,
        &mut root,
        "/perm grant everyone engine:script.run",
    );
    let _ = (root.replies(), second.replies());
    (rig, root, second)
}

pub(super) fn said(rig: &mut Rig, client: &mut Client, line: &str) -> Vec<String> {
    say(rig, client, line)
}

/// A line that must say nothing.
pub(super) fn quietly(rig: &mut Rig, client: &mut Client, line: &str) {
    assert_eq!(said(rig, client, line), Vec::<String>::new(), "{line}");
}

// === calling ===

#[test]
fn a_call_does_what_the_typed_command_does_and_gives_a_result() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(&mut rig, &mut root, ">commands.number()"),
        ["counting", "NumberSuccess(value=30)"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">commands.number().value + 12"),
        ["counting", "42"]
    );
}

#[test]
fn a_result_says_whether_it_worked_what_it_gave_and_what_was_said() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.add(1, 2.5)"),
        ["3.5"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">(r.ok, r.value, r.message, r.command)"
        ),
        ["(True, 3.5, '3.5', 'add')"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">(r.unwrap(), r.unwrap_or(0))"),
        ["(3.5, 3.5)"]
    );
    assert_eq!(said(&mut rig, &mut root, ">f'{r}'"), ["'3.5'"]);
    // a command that gives nothing: the result's text is what it said
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.warp()"),
        ["warped"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">(r.value, str(r))"),
        ["(None, 'warped')"]
    );
    assert_eq!(said(&mut rig, &mut root, ">r"), ["WarpSuccess()"]);
}

#[test]
fn arguments_go_by_position_and_by_the_name_in_the_usage_line() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.ship.push(1, 2, 3)"),
        ["pushed 1 2 3"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.ship.push(z=3, x=1, y=2)"
        ),
        ["pushed 1 2 3"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.ship.push(1, z=3, y=2)"),
        ["pushed 1 2 3"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.speed(unit='fast', amount=4)"
        ),
        ["speed 4, fast"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.speed()"),
        ["speed as it was, no unit"]
    );
}

#[test]
fn a_command_that_takes_the_rest_of_the_words_takes_them_by_position_or_as_a_list() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.echo('a', 'b c', 5, 0.5)"
        ),
        ["a|b|c|5|0.5"]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.echo(words=['x', 'y z'])"
        ),
        ["x|y|z"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.echo(words='p q')"),
        ["p|q"]
    );
}

#[test]
fn subcommands_are_attributes_and_a_command_that_runs_alone_is_also_called() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(said(&mut rig, &mut root, ">r = commands.level()"), ["here"]);
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.level.list()"),
        ["all of them"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.level.go('test:cave')"),
        ["gone to test:cave"]
    );
    assert_eq!(said(&mut rig, &mut root, ">r.command"), ["'level go'"]);
    assert_eq!(
        said(&mut rig, &mut root, ">type(r).__name__"),
        ["'LevelGoSuccess'"]
    );
    let refused = said(&mut rig, &mut root, ">commands.ship()");
    assert!(refused[0].starts_with("TypeError"), "{refused:?}");
    let refused = said(&mut rig, &mut root, ">commands.nothing()");
    assert!(refused[0].starts_with("AttributeError"), "{refused:?}");
}

#[test]
fn the_commands_show_themselves() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(said(&mut rig, &mut root, ">commands"), ["commands"]);
    assert_eq!(
        said(&mut rig, &mut root, ">commands.ship"),
        ["commands.ship"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">commands.level.go"),
        ["commands.level.go"]
    );
}

#[test]
fn help_and_perm_are_commands_too() {
    let (mut rig, mut root, _second) = calling();
    let help = said(&mut rig, &mut root, ">commands.help('add')");
    assert_eq!(help[0], "/add X Y: adds two numbers");
    assert!(help[1].starts_with("HelpSuccess"), "{help:?}");
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.perm.group.create('friends')"
        ),
        ["there is now a group friends"]
    );
}

// === failures ===

#[test]
fn a_command_that_fails_gives_a_failure_with_its_reason() {
    let (mut rig, mut root, _second) = calling();
    quietly(&mut rig, &mut root, ">r = commands.refuse()");
    assert_eq!(
        said(&mut rig, &mut root, ">(r.ok, r.reason, r.message)"),
        ["(False, 'engine:command_failed', 'no')"]
    );
    assert_eq!(
        said(&mut rig, &mut root, ">r"),
        ["RefuseFailure(reason='engine:command_failed', message='no')"]
    );
    assert_eq!(said(&mut rig, &mut root, ">r.unwrap_or(7)"), ["7"]);
    let refused = said(&mut rig, &mut root, ">r.value");
    assert!(refused[0].starts_with("AttributeError"), "{refused:?}");
}

#[test]
fn a_failure_used_as_a_success_raises() {
    let (mut rig, mut root, _second) = calling();
    quietly(&mut rig, &mut root, ">r = commands.refuse()");
    for line in [
        ">r.unwrap()",
        ">str(r)",
        ">f'{r}'",
        ">print(r)",
        ">'%s' % r",
        ">if r: pass",
        ">not r",
        ">r or 3",
    ] {
        let raised = said(&mut rig, &mut root, line);
        assert_eq!(raised.len(), 1, "{line}: {raised:?}");
        assert!(
            raised[0].starts_with("RuntimeError")
                && raised[0].contains("engine:command_failed: no"),
            "{line}: {raised:?}"
        );
    }
    let raised = said(&mut rig, &mut root, ">r + 1");
    assert!(raised[0].starts_with("TypeError"), "{raised:?}");
}

#[test]
fn results_can_be_told_apart_by_matching() {
    let (mut rig, mut root, _second) = calling();
    let code = ">for r in [commands.number(), commands.refuse()]:
    match r:
        case CommandSuccess(value=v):
            print('gave', v)
        case CommandFailure(reason=why):
            print('failed', why)";
    assert_eq!(
        said(&mut rig, &mut root, code),
        ["counting", "gave 30", "failed engine:command_failed"]
    );
}

#[test]
fn the_permission_check_is_that_of_a_typed_line_and_is_remembered() {
    let (mut rig, mut root, mut second) = calling();
    quietly(&mut rig, &mut second, ">r = commands.warp()");
    assert_eq!(
        said(&mut rig, &mut second, ">(r.ok, r.reason, r.message)"),
        ["(False, 'engine:not_permitted', 'you may not use /warp: it is for ops')"]
    );
    let why = said(&mut rig, &mut root, "/perm why player_2");
    assert!(why.iter().any(|line| line.contains("/warp")), "{why:?}");
    run_as_op(&mut rig, &mut root, &mut second);
    assert_eq!(
        said(&mut rig, &mut second, ">r = commands.warp()"),
        ["warped"]
    );
}

pub(super) fn run_as_op(rig: &mut Rig, root: &mut Client, other: &mut Client) {
    say(rig, root, "/perm group add op player_2");
    let _ = other.replies();
}

#[test]
fn arguments_that_do_not_fit_make_a_failure_that_says_how_the_command_is_called() {
    let (mut rig, mut root, _second) = calling();
    let cases = [
        (
            "commands.add('a', 2)",
            "usage: /add X Y; X must be a number, and the call gave text",
        ),
        (
            "commands.add(True, 2)",
            "usage: /add X Y; X must be a number, and the call gave a truth value (True or False)",
        ),
        (
            "commands.add(None, 2)",
            "usage: /add X Y; X must be a number, and the call gave nothing (None)",
        ),
        ("commands.add(1)", "usage: /add X Y"),
        ("commands.add(1, 2, 3)", "usage: /add X Y"),
        (
            "commands.add(1, 2, x=3)",
            "usage: /add X Y; X is given twice",
        ),
        (
            "commands.add(1, z=3)",
            "usage: /add X Y; there is no argument Z",
        ),
        (
            "commands.speed(unit='fast')",
            "usage: /speed [AMOUNT] [slow|fast]; UNIT cannot be given without AMOUNT",
        ),
        (
            "commands.speed(2.5)",
            "usage: /speed [AMOUNT] [slow|fast]; AMOUNT must be a whole number, and the call gave a number with a fraction",
        ),
        (
            "commands.level.go('two words')",
            "usage: /level go NAME; NAME must be a word, and the call gave text that is empty or holds a blank or control character",
        ),
        (
            "commands.level(name='x')",
            "usage: /level, /level list, /level go NAME; there is no argument NAME",
        ),
    ];
    for (call, message) in cases {
        quietly(&mut rig, &mut root, &format!(">r = {call}"));
        assert_eq!(
            said(&mut rig, &mut root, ">print(r.reason)\nprint(r.message)"),
            ["engine:bad_arguments".to_owned(), message.to_owned()],
            "{call}"
        );
    }
}

#[test]
fn only_plain_values_and_things_of_the_game_are_arguments() {
    let (mut rig, mut root, _second) = calling();
    for line in [
        ">commands.echo({'a': 1})",
        ">commands.echo(words={'a': 1})",
        ">commands.echo(lambda: 1)",
    ] {
        let refused = said(&mut rig, &mut root, line);
        assert!(refused[0].starts_with("TypeError"), "{line}: {refused:?}");
    }
}

#[test]
fn a_player_given_to_a_command_is_their_key() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.echo(get_calling_player())"
        ),
        [key_of(1).to_string()]
    );
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">r = commands.echo(words=server.players.get_all())"
        ),
        [format!("{}|{}", key_of(1), key_of(2))]
    );
}

#[test]
fn the_console_calls_commands_and_a_command_that_needs_a_player_fails() {
    let (mut rig, _root, _second) = calling();
    assert_eq!(
        rig.server.run_console_command(">commands.add(1, 2)"),
        [
            "AddFailure(reason='engine:needs_player', message='/add needs a player: the console is not one')"
        ]
    );
    let help = rig.server.run_console_command(">r = commands.help('add')");
    assert_eq!(help, ["/add X Y: adds two numbers"]);
    assert_eq!(
        rig.server.run_console_command(">r.message"),
        ["'/add X Y: adds two numbers'"]
    );
}

// === order, holes and limits ===

#[test]
fn what_the_code_prints_and_what_commands_reply_come_in_the_order_they_happen() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(
            &mut rig,
            &mut root,
            ">print('a')\nx = commands.echo('b')\nprint('c', end='')\nx = commands.echo('d')\nprint('e')"
        ),
        ["a", "b", "c", "d", "e"]
    );
}

#[test]
fn a_code_hole_takes_the_value_of_a_success_and_stops_at_a_failure() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(&mut rig, &mut root, "/echo {>commands.number()}"),
        ["counting", "30"]
    );
    // a number stays a number in a typed argument
    assert_eq!(
        said(&mut rig, &mut root, "/add {>commands.number()} 1"),
        ["counting", "31"]
    );
    // one that gives nothing is worth what it said
    assert_eq!(
        said(&mut rig, &mut root, "/echo {>commands.warp()}"),
        ["warped", "warped"]
    );
    assert_eq!(
        said(&mut rig, &mut root, "/echo x {>commands.refuse()}"),
        ["hole 1 (at character 9): RuntimeError: engine:command_failed: no"]
    );
}

#[test]
fn a_run_may_call_only_so_many_commands() {
    let (mut rig, mut root, _second) = calling();
    let replies = said(
        &mut rig,
        &mut root,
        ">for i in range(500):\n    commands.number()",
    );
    assert_eq!(replies.len(), 101, "{:?}", replies.last());
    assert!(replies[..100].iter().all(|line| line == "counting"));
    assert_eq!(
        replies[100],
        "line 2: RuntimeError: a run may call at most 100 commands"
    );
    // the next line has its own
    assert_eq!(
        said(&mut rig, &mut root, ">r = commands.number()"),
        ["counting"]
    );
}

#[test]
fn a_command_nobody_registered_cannot_be_reached_by_the_function_behind_the_tree() {
    let (mut rig, mut root, _second) = calling();
    assert_eq!(
        said(&mut rig, &mut root, ">_run_command('nonsense')[3]"),
        ["'engine:no_such_command'"]
    );
    // and what the function does is checked like any call
    let refused = said(&mut rig, &mut root, ">_run_command(5)");
    assert!(refused[0].starts_with("TypeError"), "{refused:?}");
}

#[test]
fn a_script_that_changes_the_names_it_was_given_hurts_only_itself() {
    let (mut rig, mut root, mut second) = calling();
    quietly(&mut rig, &mut root, ">commands = None");
    assert_eq!(
        said(&mut rig, &mut second, ">r = commands.number()"),
        ["counting"]
    );
}
