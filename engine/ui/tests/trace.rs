//! Where each part of a drawn screen was written (`docs/specs/pack-screens-spec.md`, section 7): the inspector names a part
//! by its place in the file, through the repeats and conditions that made it.

use std::collections::BTreeMap;

use ui::{Data, Node, Origin, Screen, Styles, Trace};

fn text(text: &str) -> Data {
    Data::Text(text.to_owned())
}

fn map(entries: &[(&str, Data)]) -> Data {
    Data::Map(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )
}

fn part(kind: &str, entries: &[(&str, Data)]) -> Data {
    let mut all = vec![("type", text(kind))];
    all.extend_from_slice(entries);
    map(&all)
}

fn value(reference: &str) -> Data {
    map(&[("value", text(reference))])
}

fn label(words: &str) -> Data {
    part("label", &[("text", text(words))])
}

fn list(items: Vec<Data>) -> Data {
    Data::List(items)
}

fn read(children: Vec<Data>) -> Screen {
    Screen::read(&part("screen", &[("children", list(children))]))
        .unwrap_or_else(|error| panic!("{error}"))
}

fn values(entries: &[(&str, Data)]) -> BTreeMap<String, Data> {
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

fn names() -> Data {
    Data::List(
        ["ann", "bo", "cy"]
            .iter()
            .map(|name| map(&[("name", text(name))]))
            .collect(),
    )
}

/// The paths of a trace's children, as they are written, with the rows each is of.
fn described(trace: &Trace) -> Vec<String> {
    trace
        .children
        .iter()
        .map(|child| {
            let rows: Vec<String> = child.origin.rows.iter().map(ToString::to_string).collect();
            format!("{} rows[{}]", child.origin.path, rows.join(","))
        })
        .collect()
}

fn drawn(screen: &Screen) -> ui::Ui {
    screen.drawn(&Styles::default(), &|_| ui::Color::BLACK, &mut |_| 0)
}

/// Whether the trace and the drawn tree have the same shape all the way down.
fn same_shape(trace: &Trace, panel: &ui::Panel) -> bool {
    trace.children.len() == panel.children.len()
        && trace
            .children
            .iter()
            .zip(&panel.children)
            .all(|(trace, node)| match node {
                Node::Panel(inner) => same_shape(trace, inner),
                _ => trace.children.is_empty(),
            })
}

#[test]
fn each_part_is_named_by_its_place_in_the_file() {
    let screen = read(vec![
        label("one"),
        part(
            "panel",
            &[("children", list(vec![label("two"), label("three")]))],
        ),
    ]);
    let (filled, trace) = screen.filled_traced(&values(&[])).unwrap();
    assert_eq!(trace.origin, Origin::default());
    assert_eq!(
        described(&trace),
        ["children[0] rows[]", "children[1] rows[]"]
    );
    assert_eq!(
        described(&trace.children[1]),
        [
            "children[1].children[0] rows[]",
            "children[1].children[1] rows[]"
        ]
    );
    assert!(same_shape(&trace, &drawn(&filled).root));
}

#[test]
fn the_rows_of_a_repeat_each_say_which_row_they_are() {
    let screen = read(vec![
        part(
            "each",
            &[
                ("list", value("people")),
                ("as", text("outer")),
                (
                    "children",
                    list(vec![part(
                        "panel",
                        &[("children", list(vec![label("hi")]))],
                    )]),
                ),
            ],
        ),
        label("after"),
    ]);
    let (filled, trace) = screen
        .filled_traced(&values(&[("people", names())]))
        .unwrap();
    // three rows of the repeat (children[0]), each a panel written at children[0].children[0], then the label after
    assert_eq!(
        described(&trace),
        [
            "children[0].children[0] rows[0]",
            "children[0].children[0] rows[1]",
            "children[0].children[0] rows[2]",
            "children[1] rows[]",
        ]
    );
    assert_eq!(
        described(&trace.children[1]),
        ["children[0].children[0].children[0] rows[1]"]
    );
    assert!(same_shape(&trace, &drawn(&filled).root));
    // (a repeat inside a repeat says both rows)
    let nested = read(vec![part(
        "each",
        &[
            ("list", value("people")),
            ("as", text("outer")),
            ("children", list(vec![inner_over_people()])),
        ],
    )]);
    let (_, trace) = nested
        .filled_traced(&values(&[("people", names())]))
        .unwrap();
    assert_eq!(trace.children.len(), 9);
    assert_eq!(trace.children[5].origin.rows, [1, 2]);
    assert_eq!(
        trace.children[5].origin.path,
        "children[0].children[0].children[0]"
    );
}

/// A repeat over the same list, with a label.
fn inner_over_people() -> Data {
    part(
        "each",
        &[
            ("list", value("people")),
            ("as", text("inner")),
            ("children", list(vec![label("x")])),
        ],
    )
}

#[test]
fn what_a_condition_leaves_out_has_no_trace_and_what_it_keeps_is_named_where_it_was_written() {
    let shown = part("label", &[("text", text("kept")), ("if", value("yes"))]);
    let left_out = part("label", &[("text", text("gone")), ("if", value("no"))]);
    let screen = read(vec![left_out, shown, label("last")]);
    let (_, trace) = screen
        .filled_traced(&values(&[
            ("yes", Data::Truth(true)),
            ("no", Data::Truth(false)),
        ]))
        .unwrap();
    assert_eq!(
        described(&trace),
        ["children[1] rows[]", "children[2] rows[]"]
    );
}

#[test]
fn an_empty_repeat_shows_what_it_says_for_empty_and_names_where_that_was_written() {
    let screen = read(vec![part(
        "each",
        &[
            ("list", value("people")),
            ("as", text("one")),
            ("children", list(vec![label("x")])),
            ("empty", list(vec![label("nobody")])),
        ],
    )]);
    let (_, trace) = screen
        .filled_traced(&values(&[("people", Data::List(Vec::new()))]))
        .unwrap();
    assert_eq!(described(&trace), ["children[0].empty[0] rows[]"]);
}

#[test]
fn the_rows_that_do_not_fit_are_one_line_that_names_the_repeat() {
    let screen = read(vec![part(
        "each",
        &[
            ("list", value("many")),
            ("as", text("one")),
            ("children", list(vec![label("x"), label("y")])),
        ],
    )]);
    let many = Data::List((0..500).map(Data::Integer).collect());
    let (filled, trace) = screen.filled_traced(&values(&[("many", many)])).unwrap();
    let last = trace.children.last().unwrap();
    assert_eq!(last.origin.path, "children[0]");
    assert!(last.origin.rows.is_empty());
    // the trace is as long as the drawn parts, whatever was cut
    assert!(same_shape(&trace, &drawn(&filled).root));
}

#[test]
fn tracing_does_not_change_what_is_filled_in() {
    let screen = read(vec![
        part(
            "each",
            &[
                ("list", value("people")),
                ("as", text("one")),
                (
                    "children",
                    list(vec![part(
                        "label",
                        &[("text", value("one.name")), ("unless", value("no"))],
                    )]),
                ),
            ],
        ),
        label("end"),
    ]);
    let given = values(&[("people", names()), ("no", Data::Truth(false))]);
    let plain = screen.filled(&given).unwrap();
    let (traced, _) = screen.filled_traced(&given).unwrap();
    assert_eq!(plain, traced);
}

#[test]
fn a_screen_whose_own_condition_fails_has_a_trace_of_nothing() {
    let screen = Screen::read(&part(
        "screen",
        &[
            ("if", value("no")),
            ("children", list(vec![label("never")])),
        ],
    ))
    .unwrap();
    let (filled, trace) = screen
        .filled_traced(&values(&[("no", Data::Truth(false))]))
        .unwrap();
    assert!(filled.is_empty());
    assert!(trace.children.is_empty());
}

#[test]
fn rows_that_make_nothing_and_run_out_the_work_allowed_still_name_the_repeat() {
    // 20,000 rows each of a part that is left out: it is the work, and not the parts, that runs out
    let screen = read(vec![part(
        "each",
        &[
            ("list", value("many")),
            ("as", text("one")),
            (
                "children",
                list(vec![part(
                    "label",
                    &[("text", text("x")), ("if", value("no"))],
                )]),
            ),
        ],
    )]);
    let many = Data::List((0..20_000).map(Data::Integer).collect());
    let (filled, trace) = screen
        .filled_traced(&values(&[("many", many), ("no", Data::Truth(false))]))
        .unwrap();
    assert_eq!(described(&trace), ["children[0] rows[]"]);
    assert!(same_shape(&trace, &drawn(&filled).root));
}

#[test]
fn a_place_in_the_drawn_tree_is_followed_down_the_trace() {
    let screen = read(vec![
        label("one"),
        part(
            "panel",
            &[("children", list(vec![label("two"), label("three")]))],
        ),
    ]);
    let (_, trace) = screen.filled_traced(&values(&[])).unwrap();
    assert_eq!(trace.at(&[]), Some(&trace));
    assert_eq!(
        trace.at(&[1, 0]).unwrap().origin.path,
        "children[1].children[0]"
    );
    assert_eq!(trace.at(&[1, 2]), None, "no such part");
    assert_eq!(trace.at(&[0, 0]), None, "a label has no parts");
}
