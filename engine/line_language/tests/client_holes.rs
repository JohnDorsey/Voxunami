//! What the window does with a line: runs the `{.}` holes and puts their results in as text the server will not read as
//! holes, and, where one of those holds a command of the server, asks the server to run it and waits (scripting-spec.md 4.2,
//! 4.3, 4.5 and S11).

use std::collections::HashMap;

use line_language::{
    Call, CommandValue, Failure, HoleName, MAXIMUM_RESULT_LENGTH, Question, Runner, Segment, Sigil,
    Step, WindowLine, scan,
};
use proptest::prelude::*;
use protocol::MAXIMUM_SCRIPT_LENGTH;

/// The window's commands: each answers with the text it was given for it, and the others are refused as the window refuses them.
struct Window {
    answers: HashMap<&'static str, CommandValue>,
    run: Vec<String>,
    /// The same, each with its words.
    calls: Vec<String>,
}

impl Window {
    fn new(answers: &[(&'static str, CommandValue)]) -> Self {
        Self {
            answers: answers.iter().cloned().collect(),
            run: Vec::new(),
            calls: Vec::new(),
        }
    }
}

impl Runner for Window {
    fn command(&mut self, sigil: Sigil, call: &Call) -> Result<CommandValue, String> {
        if sigil != Sigil::Client {
            return Err("the window cannot wait for the server".to_owned());
        }
        self.run.push(call.name.clone());
        let words = call.items.iter().map(|item| item.text.as_str());
        self.calls.push(
            std::iter::once(call.name.as_str())
                .chain(words)
                .collect::<Vec<_>>()
                .join(" "),
        );
        self.answers
            .get(call.name.as_str())
            .cloned()
            .ok_or_else(|| format!("unknown client command .{}", call.name))
    }

    fn code(&mut self, _: &str) -> Result<CommandValue, String> {
        Err("the window cannot run code".to_owned())
    }
}

fn text(value: &str) -> CommandValue {
    CommandValue::Text(value.to_owned())
}

/// The text, without its sigil, that a line of the server with no server hole to wait for is sent as.
fn resolve(sigil: Sigil, source: &str, window: &mut Window) -> Result<String, Failure> {
    match WindowLine::new(sigil, source).unwrap().go_on(window)? {
        Step::Send(line) => Ok(line
            .strip_prefix(sigil.character())
            .expect("a line is sent with its sigil")
            .to_owned()),
        other => panic!("{source} was not ready to send: {other:?}"),
    }
}

/// Goes on with a line that must stop to ask the server.
fn asked(line: &mut WindowLine, window: &mut Window) -> Question {
    match line.go_on(window).unwrap() {
        Step::Ask(question) => question,
        other => panic!("the line did not ask: {other:?}"),
    }
}

#[test]
fn a_line_with_no_client_hole_is_sent_exactly_as_it_was_typed() {
    let mut window = Window::new(&[]);
    for source in [
        "tp 1 2 3",
        r"say \{x\} \\ {hi} } {",
        "a {/b {/c}} d",
        r#"a {>f("}", {1: 2})} é"#,
        "  spaced   out  ",
    ] {
        assert_eq!(resolve(Sigil::Server, source, &mut window).unwrap(), source);
    }
    assert!(window.run.is_empty());
}

#[test]
fn a_client_hole_is_replaced_by_what_the_command_says() {
    let mut window = Window::new(&[("who", text("Alex")), ("n", CommandValue::Integer(7))]);
    assert_eq!(
        resolve(Sigil::Server, "say {.who} has {.n}!", &mut window).unwrap(),
        "say Alex has 7!"
    );
    assert_eq!(window.run, ["who", "n"]);
}

#[test]
fn a_result_goes_in_escaped_so_the_server_reads_it_as_text() {
    let mut window = Window::new(&[("odd", text(r"{/boom} {>1} \ }"))]);
    let sent = resolve(Sigil::Server, "say {.odd}", &mut window).unwrap();
    assert_eq!(sent, r"say \{/boom\} \{>1\} \\ \}");
    // what the server's scanner makes of it is the result, as text
    let layer = scan(Sigil::Server, &sent).unwrap().layer;
    assert_eq!(
        layer.segments,
        [Segment::Text(r"say {/boom} {>1} \ }".to_owned())]
    );
}

#[test]
fn client_holes_inside_server_holes_and_code_are_found_and_the_server_holes_are_left_alone() {
    let mut window = Window::new(&[("who", text("A{b}")), ("n", CommandValue::Integer(3))]);
    let sent = resolve(
        Sigil::Server,
        r#"x {/y {.who} \{ {/z {.n}}} {>f({.who}, {.n}, "{.n}")}"#,
        &mut window,
    )
    .unwrap();
    assert_eq!(
        sent, r#"x {/y A\{b\} \{ {/z 3}} {>f('A{b}', 3, "{.n}")}"#,
        "in commands the result is escaped text, in code it is a Python literal, in a string of code it is not a hole at all"
    );
}

#[test]
fn a_hole_inside_a_client_hole_runs_first_and_only_the_outer_one_is_replaced() {
    let mut window = Window::new(&[("inner", text("who")), ("outer", text("Alex"))]);
    let sent = resolve(Sigil::Server, "say {.outer {.inner}}", &mut window).unwrap();
    assert_eq!(sent, "say Alex");
    assert_eq!(window.run, ["inner", "outer"]);
}

#[test]
fn a_code_line_gets_its_client_holes_as_literals() {
    let mut window = Window::new(&[("who", text("Alex")), ("n", CommandValue::Float(0.5))]);
    assert_eq!(
        resolve(Sigil::Code, "name = {.who}; x = {.n} + 1", &mut window).unwrap(),
        "name = 'Alex'; x = 0.5 + 1"
    );
}

#[test]
fn a_server_hole_inside_a_client_hole_is_asked_of_the_server_and_the_line_waits_for_it() {
    let mut window = Window::new(&[("who", text("Alex"))]);
    let mut line = WindowLine::new(Sigil::Server, "say {.who {/name}}!").unwrap();
    let question = asked(&mut line, &mut window);
    assert_eq!(
        question,
        Question {
            hole: HoleName {
                number: 2,
                column: 12
            },
            line: "/name".to_owned()
        }
    );
    assert!(window.calls.is_empty(), "`.who` waits for what it holds");
    // going on without an answer asks the same again, and runs nothing
    assert_eq!(asked(&mut line, &mut window), question);
    line.answer(Ok(CommandValue::Integer(5))).unwrap();
    assert_eq!(
        line.go_on(&mut window).unwrap(),
        Step::Send("/say Alex!".to_owned())
    );
    assert_eq!(
        window.calls,
        ["who 5"],
        "the command got the server's value"
    );
}

#[test]
fn what_ran_before_a_question_does_not_run_again_and_holes_the_server_can_run_stay_with_it() {
    let mut window = Window::new(&[("a", text("A")), ("b", text("B")), ("d", text("D"))]);
    let mut line = WindowLine::new(Sigil::Server, "x {.a} {.b {/c {.d} {/e}} {/g}} {/f}").unwrap();
    let first = asked(&mut line, &mut window);
    // `.d` is the window's and runs before its server command is asked; `/e` goes with `/c`, which the server can run whole
    assert_eq!(first.line, "/c D {/e}");
    assert_eq!(window.calls, ["a", "d"]);
    line.answer(Ok(text("C"))).unwrap();
    let second = asked(&mut line, &mut window);
    assert_eq!(second.line, "/g");
    assert_eq!(window.calls, ["a", "d"], "nothing ran twice");
    line.answer(Ok(CommandValue::None)).unwrap();
    // `{/f}` is in no hole of the window: it is the server's, and goes with the line
    assert_eq!(
        line.go_on(&mut window).unwrap(),
        Step::Send("/x A B {/f}".to_owned())
    );
    assert_eq!(window.calls, ["a", "d", "b C None"]);
}

#[test]
fn holes_that_wait_inside_holes_that_wait_are_asked_innermost_first() {
    let mut window = Window::new(&[("a", text("A")), ("c", text("C"))]);
    let mut line = WindowLine::new(Sigil::Server, "x {.a {/b {.c {/d}}}}").unwrap();
    assert_eq!(asked(&mut line, &mut window).line, "/d");
    line.answer(Ok(text("D"))).unwrap();
    assert_eq!(asked(&mut line, &mut window).line, "/b C");
    line.answer(Ok(text("B"))).unwrap();
    assert_eq!(
        line.go_on(&mut window).unwrap(),
        Step::Send("/x A".to_owned())
    );
    assert_eq!(window.calls, ["c D", "a B"]);
}

#[test]
fn a_line_of_the_window_waits_the_same_way_and_ends_with_what_its_command_gave() {
    let mut window = Window::new(&[("show", text("done"))]);
    let mut line = WindowLine::new(Sigil::Client, "show {/one} and {/two}").unwrap();
    assert_eq!(asked(&mut line, &mut window).line, "/one");
    line.answer(Ok(CommandValue::Integer(1))).unwrap();
    assert_eq!(asked(&mut line, &mut window).line, "/two");
    line.answer(Ok(CommandValue::Integer(2))).unwrap();
    assert_eq!(line.go_on(&mut window).unwrap(), Step::Show(text("done")));
    assert_eq!(window.calls, ["show 1 and 2"]);
}

#[test]
fn code_waits_for_a_server_hole_inside_a_client_hole_too() {
    let mut window = Window::new(&[("f", text("F"))]);
    let mut line = WindowLine::new(Sigil::Code, "x = {.f {/g}}").unwrap();
    assert_eq!(asked(&mut line, &mut window).line, "/g");
    line.answer(Ok(CommandValue::None)).unwrap();
    assert_eq!(
        line.go_on(&mut window).unwrap(),
        Step::Send(">x = 'F'".to_owned())
    );
}

#[test]
fn a_failure_of_the_server_stops_the_line_names_the_hole_and_says_what_had_run() {
    let mut window = Window::new(&[("a", text("A")), ("b", text("B"))]);
    let mut line = WindowLine::new(Sigil::Server, "x {.a} {.b {/c}}").unwrap();
    asked(&mut line, &mut window);
    let failure = line.answer(Err("there is no c".to_owned())).unwrap_err();
    assert_eq!(
        failure.to_string(),
        "hole 3 (at character 13): there is no c (1 hole before it already ran and is not undone)"
    );
    assert_eq!(window.calls, ["a"], "`.b` did not run");
}

#[test]
fn what_the_server_gives_is_never_read_as_a_hole() {
    let mut window = Window::new(&[("echo", text("{/boom}"))]);
    let mut line = WindowLine::new(Sigil::Server, "say {.echo {/c}}").unwrap();
    asked(&mut line, &mut window);
    line.answer(Ok(text("{/a} {.b} }"))).unwrap();
    // the window's command got the braces as text, and what it says goes in escaped; nothing more was asked or run
    assert_eq!(
        line.go_on(&mut window).unwrap(),
        Step::Send(r"/say \{/boom\}".to_owned())
    );
    assert_eq!(window.calls, ["echo {/a} {.b} }"]);
}

#[test]
fn a_value_too_long_for_a_hole_is_refused_when_it_comes_back() {
    let mut window = Window::new(&[("a", text("A"))]);
    let mut line = WindowLine::new(Sigil::Server, "x {.a {/c}}").unwrap();
    asked(&mut line, &mut window);
    let failure = line
        .answer(Ok(text(&"y".repeat(MAXIMUM_RESULT_LENGTH + 1))))
        .unwrap_err();
    assert!(
        failure.message.contains("1025 bytes"),
        "{}",
        failure.message
    );
}

#[test]
fn a_question_longer_than_a_line_may_be_is_not_asked() {
    let mut window = Window::new(&[("big", text(&"a".repeat(1000))), ("a", text("A"))]);
    let mut line = WindowLine::new(Sigil::Server, "x {.a {/c {.big} {.big}}}").unwrap();
    let failure = line.go_on(&mut window).unwrap_err();
    assert!(failure.message.contains("longer"), "{}", failure.message);
    assert_eq!(
        failure.hole,
        Some(HoleName {
            number: 2,
            column: 8
        })
    );
}

#[test]
fn a_client_command_that_is_unknown_fails_the_line_and_sends_nothing() {
    let mut window = Window::new(&[]);
    let failure = resolve(Sigil::Server, "say {.nope}", &mut window).unwrap_err();
    assert_eq!(
        failure.to_string(),
        "hole 1 (at character 6): unknown client command .nope"
    );
}

#[test]
fn control_characters_in_a_result_are_dropped() {
    let mut window = Window::new(&[("odd", text("a\nb\u{7}c\td"))]);
    assert_eq!(
        resolve(Sigil::Server, "say {.odd}", &mut window).unwrap(),
        "say abcd"
    );
}

#[test]
fn code_may_be_as_long_as_a_script_and_keeps_its_lines() {
    let mut window = Window::new(&[("two", text("2\n3"))]);
    let body = "x = 1\n".repeat(500);
    let sent = resolve(Sigil::Code, &format!("{body}{{.two}}"), &mut window).unwrap();
    let literal = r"'2\n3'";
    assert_eq!(
        sent,
        format!("{body}{literal}"),
        "a result is a literal, which brings no line of its own"
    );
    // the sigil and the code with the result in it: 8,192 bytes are sent and one more is not
    let most = MAXIMUM_SCRIPT_LENGTH - 1 - literal.len();
    let fits = format!("{}{{.two}}", "x".repeat(most));
    assert_eq!(
        resolve(Sigil::Code, &fits, &mut window).unwrap().len() + 1,
        MAXIMUM_SCRIPT_LENGTH
    );
    let longer = format!("{}{{.two}}", "x".repeat(most + 1));
    let failure = resolve(Sigil::Code, &longer, &mut window).unwrap_err();
    assert!(
        failure.message.contains("longer than 8192 bytes"),
        "{}",
        failure.message
    );
}

#[test]
fn the_line_the_holes_make_must_still_fit_in_a_line() {
    let big = text(&"{".repeat(MAXIMUM_RESULT_LENGTH));
    let mut window = Window::new(&[("big", big)]);
    // each brace is escaped, so the line is twice as long as the result: too long
    let failure = resolve(Sigil::Server, "say {.big}", &mut window).unwrap_err();
    assert!(failure.message.contains("longer"), "{}", failure.message);
}

proptest! {
    /// Whatever a client command says, the line the server gets holds no hole that the result made: scanning it finds the
    /// holes that were typed, and the result is text between them, as it was.
    #[test]
    fn a_result_never_becomes_a_hole(result in r#"[ a-z{}()\\\/.>*é#'"]{0,60}"#) {
        let mut window = Window::new(&[("r", text(&result))]);
        let sent = resolve(Sigil::Server, "say {.r} and {/typed}", &mut window).unwrap();
        let line = scan(Sigil::Server, &sent).unwrap();
        prop_assert_eq!(line.holes, 1);
        prop_assert_eq!(&line.layer.segments[0], &Segment::Text(format!("say {result} and ")));
    }
}

#[test]
fn the_longest_line_there_may_be_counts_its_sigil() {
    let mut window = Window::new(&[("a_lot", text(&"a".repeat(1000)))]);
    // the sigil and 23 more characters and the result make 1,024 bytes: allowed, and one byte more is not
    let fits = format!("{}{{.a_lot}}", "b".repeat(23));
    assert_eq!(
        resolve(Sigil::Server, &fits, &mut window).unwrap().len() + 1,
        1024
    );
    let too_long = format!("{}{{.a_lot}}", "b".repeat(24));
    let failure = resolve(Sigil::Server, &too_long, &mut window).unwrap_err();
    assert!(
        failure.message.contains("1025 bytes"),
        "{}",
        failure.message
    );
}

#[test]
fn a_line_that_went_on_after_waiting_still_counts_what_ran_before_it_waited() {
    let mut window = Window::new(&[("a", text("A")), ("b", text("B"))]);
    let mut line = WindowLine::new(Sigil::Server, "x {.a} {.b {/c}} {.nope}").unwrap();
    asked(&mut line, &mut window);
    line.answer(Ok(CommandValue::None)).unwrap();
    // `.a` before the wait, the server's command, and `.b` after it
    assert_eq!(
        line.go_on(&mut window).unwrap_err().to_string(),
        "hole 4 (at character 19): unknown client command .nope (3 holes before it already ran and are not undone)"
    );
}
