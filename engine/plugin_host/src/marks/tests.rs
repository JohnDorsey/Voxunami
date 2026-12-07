use super::*;

fn mark(owner: Owner, source: &str, ceiling: &[&str]) -> Mark {
    Mark {
        owner,
        source: source.to_owned(),
        ceiling: ceiling
            .iter()
            .map(|target| Target::read(target).unwrap())
            .collect(),
    }
}

#[test]
fn marks_are_read_back_as_written_whatever_the_source_holds() {
    let mut marks = Marks::default();
    marks.set(
        "home",
        mark(
            Owner::Player(PlayerKey::new([7; 32])),
            "def home():\n\treturn 'a\\n\tb\\\\' # \u{e9}\r\n",
            &["cave:tp", "cave:ship.*"],
        ),
    );
    marks.set(
        "ours",
        mark(Owner::Console, "def ours(): pass", &["cave:tp"]),
    );
    let text = marks.to_text();
    assert_eq!(text.lines().count(), 2, "{text:?}");
    assert_eq!(Marks::read(&text), Ok(marks.clone()));
    assert_eq!(Marks::read(&format!("# said by hand\n\n{text}")), Ok(marks));
}

#[test]
fn a_line_that_is_not_a_mark_is_refused_with_its_number() {
    for bad in [
        "home",
        "home\tconsole\tcave:tp",
        "home\tnobody\tcave:tp\tdef home(): pass",
        "home\tconsole\ttp\tdef home(): pass",
        "home\tconsole\tcave:tp\tbad \\q escape",
        "home\tconsole\tcave:tp\tends in \\",
        "home\tconsole\tcave:tp\tx\tmore",
        "\tconsole\tcave:tp\tx",
    ] {
        let error = Marks::read(&format!("# marks\n{bad}\n")).expect_err(bad);
        assert!(error.contains("line 2"), "{bad}: {error}");
    }
}

#[test]
fn a_mark_is_of_one_owner_and_one_source() {
    let owner = Owner::Player(PlayerKey::new([1; 32]));
    let mut marks = Marks::default();
    marks.set("home", mark(owner, "one", &["cave:tp"]));
    assert!(marks.of("home", owner, "one").is_some());
    assert!(marks.of("home", owner, "two").is_none());
    assert!(marks.of("home", Owner::Console, "one").is_none());
    assert!(marks.of("away", owner, "one").is_none());
    assert_eq!(marks.keep_only(|_, mark| mark.source == "two"), ["home"]);
    assert!(marks.of("home", owner, "one").is_none());
    assert!(!marks.remove("home"));
}

#[test]
fn only_so_many_calls_are_remembered() {
    let mut marks = Marks::default();
    for when in 0..(CALLS_KEPT as u64 + 3) {
        marks.remember(MarkedCall {
            function: "home".to_owned(),
            when,
            caller: "console".to_owned(),
        });
    }
    assert_eq!(marks.calls_of("home").count(), CALLS_KEPT);
    assert_eq!(marks.calls_of("home").next().map(|call| call.when), Some(3));
    assert_eq!(marks.calls_of("away").count(), 0);
    marks.forget_calls("home");
    assert_eq!(marks.calls_of("home").count(), 0);
}
