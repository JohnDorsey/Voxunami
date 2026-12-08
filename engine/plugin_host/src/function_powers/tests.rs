use super::*;

fn ceiling(targets: &[&str]) -> BTreeSet<Target> {
    targets
        .iter()
        .map(|target| Target::read(target).unwrap())
        .collect()
}

fn loan(variable: &str, serial: u64, verb: Verb) -> Loan {
    Loan {
        variable: variable.to_owned(),
        serial,
        verb,
    }
}

const ALICE: Owner = Owner::Player(PlayerKey::new([1; 32]));

#[test]
fn what_was_given_is_read_back_as_written_whatever_the_source_holds() {
    let mut powers = FunctionPowers::default();
    let source = "def home():\n\treturn 'a\\n\tb\\\\' # \u{e9}\r\n";
    powers.mark("home", ALICE, source, ceiling(&["cave:tp", "cave:ship.*"]));
    powers.lend("home", ALICE, source, loan("score", 3, Verb::Read));
    powers.lend("home", ALICE, source, loan("score", 3, Verb::Write));
    powers.mark(
        "ours",
        Owner::Console,
        "def ours(): pass",
        ceiling(&["cave:tp"]),
    );
    powers.lend("lent_only", ALICE, "x", loan("score", 3, Verb::Read));
    let text = powers.to_text();
    assert_eq!(text.lines().count(), 3, "{text:?}");
    assert_eq!(FunctionPowers::read(&text), Ok(powers.clone()));
    assert_eq!(
        FunctionPowers::read(&format!("# said by hand\n\n{text}")),
        Ok(powers)
    );
}

#[test]
fn a_line_that_is_not_what_a_function_was_given_is_refused_with_its_number() {
    for bad in [
        "home",
        "home\tconsole\tcave:tp\t",
        "home\tnobody\tcave:tp\t\tdef home(): pass",
        "home\tconsole\ttp\t\tdef home(): pass",
        "home\tconsole\tcave:tp\t\tbad \\q escape",
        "home\tconsole\tcave:tp\t\tends in \\",
        "home\tconsole\tcave:tp\t\tx\tmore",
        "\tconsole\tcave:tp\t\tx",
        "home\tconsole\t\t\tx",
        "home\tconsole\t\tshare:score:1\tx",
        "home\tconsole\t\tread:score\tx",
        "home\tconsole\t\tread::1\tx",
        "home\tconsole\t\tread:score:one\tx",
        "home\tconsole\t\tread:score:1:2\tx",
    ] {
        let error = FunctionPowers::read(&format!("# given\n{bad}\n")).expect_err(bad);
        assert!(error.contains("line 2"), "{bad}: {error}");
    }
}

#[test]
fn what_is_given_is_of_one_owner_and_one_source_and_is_never_carried_over_to_another() {
    let mut powers = FunctionPowers::default();
    powers.mark("home", ALICE, "one", ceiling(&["cave:tp"]));
    assert!(powers.of("home", ALICE, "one").is_some());
    assert!(powers.of("home", ALICE, "two").is_none());
    assert!(powers.of("home", Owner::Console, "one").is_none());
    assert!(powers.of("away", ALICE, "one").is_none());
    // a loan to another source under the name does not bring the old mark with it
    powers.lend("home", ALICE, "two", loan("score", 1, Verb::Read));
    assert!(powers.of("home", ALICE, "two").unwrap().ceiling.is_none());
}

#[test]
fn a_mark_and_loans_go_each_on_their_own_and_a_record_with_neither_is_gone() {
    let mut powers = FunctionPowers::default();
    powers.mark("home", ALICE, "x", ceiling(&["cave:tp"]));
    powers.lend("home", ALICE, "x", loan("score", 1, Verb::Read));
    powers.lend("home", ALICE, "x", loan("score", 1, Verb::Write));
    powers.unmark("home");
    assert_eq!(powers.of("home", ALICE, "x").unwrap().loans.len(), 2);
    assert_eq!(
        powers.take_back("home", "score", &[Verb::Write]),
        [Verb::Write]
    );
    assert_eq!(powers.take_back("home", "other", &[Verb::Read]), []);
    assert_eq!(powers.take_back("home", "score", &Verb::LENT), [Verb::Read]);
    assert!(!powers.has_any("home"));
    // a loan of a variable made anew under the name takes the place of the loans of the old one
    powers.lend("home", ALICE, "x", loan("score", 1, Verb::Read));
    powers.lend("home", ALICE, "x", loan("score", 2, Verb::Write));
    let loans = &powers.of("home", ALICE, "x").unwrap().loans;
    assert_eq!(
        loans.iter().collect::<Vec<_>>(),
        [&loan("score", 2, Verb::Write)]
    );
    powers.tie_to("home", "y");
    assert!(powers.of("home", ALICE, "y").is_some());
    powers.lose("home");
    assert!(!powers.has_any("home"));
}

#[test]
fn what_does_not_stand_is_dropped_and_said() {
    let mut powers = FunctionPowers::default();
    powers.mark("gone", ALICE, "x", ceiling(&["cave:tp"]));
    powers.lend("kept", ALICE, "x", loan("here", 1, Verb::Read));
    powers.lend("kept", ALICE, "x", loan("away", 2, Verb::Read));
    powers.lend("kept", ALICE, "x", loan("away", 2, Verb::Write));
    powers.lend("emptied", ALICE, "x", loan("here", 7, Verb::Read));
    let said = powers.keep_only(
        |name, _| name != "gone",
        |variable, serial| (variable, serial) == ("here", 1),
    );
    assert_eq!(
        said,
        (
            vec!["gone".to_owned()],
            vec![
                ("emptied".to_owned(), "here".to_owned()),
                ("kept".to_owned(), "away".to_owned())
            ]
        )
    );
    assert_eq!(
        powers.all().map(|(name, _)| name).collect::<Vec<_>>(),
        ["kept"]
    );
}

#[test]
fn only_so_many_calls_are_remembered() {
    let mut powers = FunctionPowers::default();
    for when in 0..(CALLS_KEPT as u64 + 3) {
        powers.remember(MarkedCall {
            function: "home".to_owned(),
            when,
            caller: "console".to_owned(),
        });
    }
    assert_eq!(powers.calls_of("home").count(), CALLS_KEPT);
    assert_eq!(
        powers.calls_of("home").next().map(|call| call.when),
        Some(3)
    );
    assert_eq!(powers.calls_of("away").count(), 0);
    powers.forget_calls("home");
    assert_eq!(powers.calls_of("home").count(), 0);
}
