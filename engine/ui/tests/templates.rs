//! What a written screen may do beyond holding values: repeat parts for each item of a list, show a part only if a value
//! says so, and reach into a value by field (`docs/specs/pack-screens-spec.md`, section 3).

use std::collections::BTreeMap;

use binary_codec::{ByteReader, ByteWriter};
use namespaced_id::NamespacedId;
use proptest::prelude::*;
use ui::{Color, Data, MAXIMUM_NODES, Node, Screen};

fn text(text: &str) -> Data {
    Data::Text(text.to_owned())
}

fn number(number: i64) -> Data {
    Data::Integer(number)
}

fn map(entries: &[(&str, Data)]) -> Data {
    Data::Map(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )
}

fn list(items: Vec<Data>) -> Data {
    Data::List(items)
}

/// `{"value": reference}`
fn value(reference: &str) -> Data {
    map(&[("value", text(reference))])
}

fn part(kind: &str, entries: &[(&str, Data)]) -> Data {
    let mut all = vec![("type", text(kind))];
    all.extend_from_slice(entries);
    map(&all)
}

fn label(reference: &str) -> Data {
    part("label", &[("text", value(reference))])
}

fn each(reference: &str, name: &str, children: Vec<Data>) -> Data {
    part(
        "each",
        &[
            ("list", value(reference)),
            ("as", text(name)),
            ("children", list(children)),
        ],
    )
}

fn of(children: Vec<Data>) -> Data {
    part("screen", &[("children", list(children))])
}

fn read(data: &Data) -> Screen {
    Screen::read(data).unwrap_or_else(|error| panic!("{error}"))
}

fn values(entries: &[(&str, Data)]) -> BTreeMap<String, Data> {
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

/// The screen filled, drawn, and its labels' texts in order, going down the tree.
fn labels(screen: &Screen, given: &[(&str, Data)]) -> Vec<String> {
    let filled = screen
        .filled(&values(given))
        .unwrap_or_else(|error| panic!("{error}"));
    fn collect(panel: &ui::Panel, found: &mut Vec<String>) {
        for node in &panel.children {
            match node {
                Node::Label { text, .. } => found.push(text.clone()),
                Node::Panel(inner) => collect(inner, found),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    collect(
        &filled
            .drawn(&ui::Styles::default(), &|_| Color::BLACK, &mut |_| 0)
            .root,
        &mut found,
    );
    found
}

fn survives_the_wire(screen: &Screen) {
    let mut writer = ByteWriter::new();
    screen.encode(&mut writer);
    let bytes = writer.into_bytes();
    let mut reader = ByteReader::new(&bytes);
    assert_eq!(Screen::decode(&mut reader).as_ref(), Ok(screen));
    reader.finish().unwrap();
}

fn names(items: &[&str]) -> Data {
    list(
        items
            .iter()
            .map(|name| map(&[("name", text(name))]))
            .collect(),
    )
}

#[test]
fn each_repeats_its_parts_for_every_item_and_a_value_reaches_into_it_by_field() {
    let screen = read(&of(vec![
        label("title"),
        each("ships", "ship", vec![label("ship.name"), label("title")]),
        label("title"),
    ]));
    assert_eq!(
        screen.wanted_values().into_iter().collect::<Vec<_>>(),
        ["ships", "title"],
        "the item's own name is not asked for"
    );
    assert_eq!(
        labels(
            &screen,
            &[("title", text("T")), ("ships", names(&["Ark", "Bee"]))]
        ),
        ["T", "Ark", "T", "Bee", "T", "T"]
    );
    survives_the_wire(
        &screen
            .filled(&values(&[("title", text("T")), ("ships", names(&["Ark"]))]))
            .unwrap(),
    );
}

#[test]
fn an_empty_list_or_none_shows_what_is_for_that() {
    let screen = read(&of(vec![part(
        "each",
        &[
            ("list", value("ships")),
            ("as", text("ship")),
            ("children", list(vec![label("ship.name")])),
            (
                "empty",
                list(vec![part("label", &[("text", text("nothing"))])]),
            ),
        ],
    )]));
    assert_eq!(labels(&screen, &[("ships", list(vec![]))]), ["nothing"]);
    assert_eq!(labels(&screen, &[("ships", Data::Nothing)]), ["nothing"]);
    assert_eq!(labels(&screen, &[("ships", names(&["Ark"]))]), ["Ark"]);
}

#[test]
fn a_repeat_inside_a_repeat_sees_both_items_and_the_nearer_name_wins() {
    let screen = read(&of(vec![each(
        "fleets",
        "fleet",
        vec![each(
            "fleet.ships",
            "ship",
            vec![label("fleet.name"), label("ship.name")],
        )],
    )]));
    let fleets = list(vec![
        map(&[("name", text("North")), ("ships", names(&["Ark", "Bee"]))]),
        map(&[("name", text("South")), ("ships", names(&["Cat"]))]),
    ]);
    assert_eq!(
        labels(&screen, &[("fleets", fleets)]),
        ["North", "Ark", "North", "Bee", "South", "Cat"]
    );
    let shadowed = read(&of(vec![each(
        "outer",
        "x",
        vec![each("x", "x", vec![label("x")])],
    )]));
    assert_eq!(
        labels(&shadowed, &[("outer", list(vec![list(vec![number(7)])]))]),
        ["7"]
    );
}

#[test]
fn if_and_unless_show_a_part_by_a_truth_and_none_counts_as_false() {
    let shown = |key: &str, truth: Data| {
        let screen = read(&of(vec![part(
            "label",
            &[("text", text("here")), (key, value("on"))],
        )]));
        !labels(&screen, &[("on", truth)]).is_empty()
    };
    assert!(shown("if", Data::Truth(true)));
    assert!(!shown("if", Data::Truth(false)));
    assert!(!shown("if", Data::Nothing));
    assert!(!shown("unless", Data::Truth(true)));
    assert!(shown("unless", Data::Truth(false)));
    assert!(shown("unless", Data::Nothing));
    // both, and both have to allow it
    let both = read(&of(vec![part(
        "label",
        &[
            ("text", text("here")),
            ("if", value("on")),
            ("unless", value("off")),
        ],
    )]));
    for (on, off, there) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
    ] {
        let given = [("on", Data::Truth(on)), ("off", Data::Truth(off))];
        assert_eq!(!labels(&both, &given).is_empty(), there, "{on} {off}");
    }
}

#[test]
fn a_screen_whose_own_condition_fails_is_filled_with_nothing_and_takes_no_input() {
    let screen = read(&part(
        "screen",
        &[
            ("title", text("Inventory")),
            ("if", value("open")),
            (
                "children",
                list(vec![part(
                    "button",
                    &[("text", text("Go")), ("action", text("go"))],
                )]),
            ),
        ],
    ));
    let filled = |open| {
        screen
            .filled(&values(&[("open", Data::Truth(open))]))
            .unwrap()
    };
    assert!(filled(true).wants_input());
    assert!(!filled(true).is_empty());
    assert!(filled(false).is_empty());
    assert!(!filled(false).wants_input());
    assert_eq!(
        screen.actions(),
        ["go"],
        "it is wired whether or not it shows"
    );
}

#[test]
fn a_swatch_takes_its_block_its_count_and_whether_it_is_chosen_from_values() {
    let screen = read(&of(vec![each(
        "slots",
        "slot",
        vec![part(
            "swatch",
            &[
                ("block", value("slot.block")),
                ("count", value("slot.count")),
                ("selected", value("slot.selected")),
            ],
        )],
    )]));
    let slots = list(vec![
        map(&[
            ("block", text("pack:stone")),
            ("count", number(3)),
            ("selected", Data::Truth(true)),
        ]),
        map(&[
            ("block", text("pack:wood")),
            ("count", Data::Nothing),
            ("selected", Data::Truth(false)),
        ]),
        map(&[
            ("block", text("pack:wood")),
            ("count", number(i64::MAX)),
            ("selected", Data::Nothing),
        ]),
    ]);
    let filled = screen.filled(&values(&[("slots", slots)])).unwrap();
    survives_the_wire(&filled);
    let stone: NamespacedId = "pack:stone".parse().unwrap();
    let drawn = filled.drawn(
        &ui::Styles::default(),
        &|block| Color([u8::from(*block == stone), 0, 0]),
        &mut |_| 0,
    );
    let swatches: Vec<(u8, Option<u32>, bool)> = drawn
        .root
        .children
        .iter()
        .map(|node| match node {
            Node::Swatch {
                color,
                count,
                selected,
            } => (color.0[0], *count, *selected),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        swatches,
        [
            (1, Some(3), true),
            (0, None, false),
            (0, Some(u32::MAX), false)
        ]
    );
}

#[test]
fn a_value_may_be_a_text_that_is_translated() {
    let screen = read(&of(vec![label("name")]));
    let keyed = map(&[
        ("key", text("pack:marble")),
        ("fallback", text("marble block")),
    ]);
    assert_eq!(labels(&screen, &[("name", keyed)]), ["marble block"]);
}

#[test]
fn a_live_value_is_named_with_a_namespace_and_may_have_fields() {
    let screen = read(&of(vec![label("voxunami_cave:flight.speed")]));
    assert_eq!(
        screen.wanted_values().into_iter().collect::<Vec<_>>(),
        ["voxunami_cave:flight"]
    );
    assert_eq!(
        labels(
            &screen,
            &[("voxunami_cave:flight", map(&[("speed", text("12 m/s"))]))]
        ),
        ["12 m/s"]
    );
    // a value that is none has no fields to miss
    assert_eq!(
        labels(&screen, &[("voxunami_cave:flight", Data::Nothing)]),
        [""]
    );
}

#[test]
fn what_cannot_be_filled_in_says_where_and_why() {
    let wrong = |screen: Data, given: &[(&str, Data)]| {
        read(&screen)
            .filled(&values(given))
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        wrong(
            of(vec![each("ships", "ship", vec![label("ship.nam")])]),
            &[("ships", names(&["Ark"]))]
        ),
        "children[0].children[0].text: the value \"ship.nam\" has no such field"
    );
    assert_eq!(
        wrong(
            of(vec![each("ships", "ship", vec![])]),
            &[("ships", number(3))]
        ),
        "children[0].list: the value \"ships\" must be a list"
    );
    assert_eq!(
        wrong(
            of(vec![part(
                "label",
                &[("text", text("x")), ("if", value("on"))]
            )]),
            &[("on", number(1))]
        ),
        "children[0].if: the value \"on\" must be True or False"
    );
    assert_eq!(
        wrong(
            of(vec![part("swatch", &[("block", value("b"))])]),
            &[("b", text("stone"))]
        ),
        "children[0].block: the value \"b\" must be a block like pack:name"
    );
    assert_eq!(
        wrong(
            of(vec![part(
                "swatch",
                &[("block", text("pack:a")), ("count", value("n"))]
            )]),
            &[("n", number(-1))]
        ),
        "children[0].count: the value \"n\" must be a count"
    );
    assert_eq!(
        wrong(of(vec![label("ships")]), &[("ships", names(&["Ark"]))]),
        "children[0].text: the value \"ships\" must be something that can be shown as a text"
    );
    assert_eq!(
        wrong(of(vec![label("gone")]), &[]),
        "children[0].text: there is no value \"gone\""
    );
}

#[test]
fn what_a_repeat_may_not_hold_is_refused_when_it_is_read() {
    let said = |child: Data| Screen::read(&of(vec![child])).unwrap_err().to_string();
    let go = part("button", &[("text", text("Go")), ("action", text("go"))]);
    assert_eq!(
        said(each("ships", "ship", vec![go.clone()])),
        "children[0].children[0]: a button cannot be repeated yet: a press could not say which"
    );
    assert_eq!(
        said(each(
            "ships",
            "ship",
            vec![part("panel", &[("children", list(vec![go.clone()]))])]
        )),
        "children[0].children[0].children[0]: a button cannot be repeated yet: a press could not say which"
    );
    // what shows when the list is empty is not repeated
    Screen::read(&of(vec![part(
        "each",
        &[
            ("list", value("ships")),
            ("as", text("ship")),
            ("empty", list(vec![go])),
        ],
    )]))
    .unwrap();
    assert_eq!(
        said(part("each", &[("as", text("x"))])),
        "children[0]: a repeat must have \"list\""
    );
    assert_eq!(
        said(part("each", &[("list", value("x"))])),
        "children[0]: a repeat must have \"as\""
    );
    assert_eq!(
        said(each("x", "a:b", vec![])),
        "children[0].as: a name must be 1 to 32 letters, digits and _, not \"a:b\""
    );
    assert_eq!(
        said(part("each", &[("list", list(vec![])), ("as", text("x"))])),
        "children[0].list: must be a {\"value\": ...}, not a list"
    );
    assert_eq!(
        said(label("a..b")),
        "children[0].text: a value must be a name, or a name and its fields with dots between, not \"a..b\""
    );
    assert_eq!(
        said(part(
            "label",
            &[("text", text("x")), ("if", Data::Truth(true))]
        )),
        "children[0].if: must be a {\"value\": ...}, not True or False"
    );
    // repeats count as levels of panels, so that no data makes the reading run deep
    let mut deep = label("x");
    for _ in 0..50 {
        deep = each("xs", "x", vec![deep]);
    }
    assert_eq!(
        Screen::read(&of(vec![deep])).unwrap_err().problem,
        "panels must not be nested more than 6 deep"
    );
}

#[test]
fn a_long_list_is_cut_to_what_a_screen_may_hold_and_says_how_many_are_left_out() {
    let screen = read(&of(vec![
        each(
            "ships",
            "ship",
            vec![part(
                "panel",
                &[("children", list(vec![label("ship"), label("ship")]))],
            )],
        ),
        part("label", &[("text", text("after"))]),
    ]));
    let ships = list((0..1000).map(number).collect());
    let filled = screen.filled(&values(&[("ships", ships)])).unwrap();
    filled.check().unwrap();
    survives_the_wire(&filled);
    let shown = labels(&screen, &[("ships", list((0..1000).map(number).collect()))]);
    let rows = filled.root.children.len() - 2;
    assert!(rows >= 60, "{rows} rows of three parts in {MAXIMUM_NODES}");
    assert_eq!(shown.last().map(String::as_str), Some("after"));
    assert_eq!(shown[shown.len() - 2], format!("and {} more", 1000 - rows));
}

/// Something a text can show.
fn scalar() -> impl Strategy<Value = Data> {
    prop_oneof![
        Just(Data::Nothing),
        any::<bool>().prop_map(Data::Truth),
        any::<i64>().prop_map(Data::Integer),
        any::<f64>().prop_map(Data::Float),
        r"\PC{0,80}".prop_map(Data::Text),
    ]
}

/// Data of any shape at all.
fn anything() -> impl Strategy<Value = Data> {
    scalar().prop_recursive(3, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..8).prop_map(Data::List),
            prop::collection::vec(
                (
                    prop::sample::select(vec!["a", "b", "key", "fallback"]).prop_map(str::to_owned),
                    inner
                ),
                0..3
            )
            .prop_map(Data::Map),
        ]
    })
}

/// A screen with a repeat of labels, one of repeats and one of swatches, and parts between and after them.
fn repeating() -> Screen {
    read(&of(vec![
        each("flat", "item", vec![label("item")]),
        part(
            "panel",
            &[(
                "children",
                list(vec![each(
                    "nested",
                    "row",
                    vec![part(
                        "panel",
                        &[(
                            "children",
                            list(vec![each("row", "item", vec![label("item")])]),
                        )],
                    )],
                )]),
            )],
        ),
        each(
            "slots",
            "slot",
            vec![part(
                "swatch",
                &[("block", value("slot.a")), ("count", value("slot.b"))],
            )],
        ),
        part("bar", &[("fraction", Data::Float(0.5))]),
    ]))
}

proptest! {
    #[test]
    fn whatever_lists_are_filled_in_the_screen_stays_within_the_limits(
        flat in prop::collection::vec(scalar(), 0..300),
        nested in prop::collection::vec(prop::collection::vec(scalar(), 0..40), 0..40),
        slots in prop::collection::vec(0..1000i64, 0..300),
    ) {
        let given = values(&[
            ("flat", list(flat)),
            ("nested", list(nested.into_iter().map(list).collect())),
            ("slots", list(slots
                .into_iter()
                .map(|count| map(&[("a", text("pack:stone")), ("b", number(count))]))
                .collect())),
        ]);
        let filled = repeating().filled(&given);
        prop_assert!(filled.is_ok(), "{filled:?}");
        let filled = filled.unwrap();
        prop_assert_eq!(filled.check(), Ok(()));
        survives_the_wire(&filled);
        prop_assert!(
            matches!(filled.root.children.last().map(|part| &part.kind), Some(ui::PartKind::Bar { .. })),
            "what comes after the rows is still there"
        );
    }

    #[test]
    fn whatever_else_is_filled_in_gives_a_screen_within_the_limits_or_an_error(
        flat in anything(),
        nested in anything(),
        slots in anything(),
    ) {
        let given = values(&[("flat", flat), ("nested", nested), ("slots", slots)]);
        if let Ok(filled) = repeating().filled(&given) {
            prop_assert_eq!(filled.check(), Ok(()));
            survives_the_wire(&filled);
        }
    }
}

/// Rows that make nothing are still rows: without a limit on them, a few repeats nested over a long list run for longer
/// than the world will last, on the server that fills a script's screen.
#[test]
fn repeats_that_make_nothing_are_still_counted_and_stop() {
    let nested = each("l", "a", vec![each("l", "b", vec![each("l", "c", vec![])])]);
    let screen = read(&of(vec![nested, part("label", &[("text", text("after"))])]));
    let long = list(vec![number(0); 999]);
    let filled = screen.filled(&values(&[("l", long)])).unwrap();
    filled.check().unwrap();
    let shown = labels(&screen, &[("l", list(vec![number(0); 999]))]);
    assert!(
        shown.iter().any(|word| word.ends_with(" more")),
        "it says that it stopped: {shown:?}"
    );
    assert_eq!(shown.last().map(String::as_str), Some("after"));

    // nor do parts that a condition hides go uncounted
    let hidden = each(
        "l",
        "a",
        vec![each(
            "l",
            "b",
            vec![part("label", &[("text", text("x")), ("if", value("no"))])],
        )],
    );
    let screen = read(&of(vec![hidden]));
    let given = [
        ("l", list(vec![number(0); 999])),
        ("no", Data::Truth(false)),
    ];
    assert!(
        labels(&screen, &given)
            .iter()
            .any(|word| word.ends_with(" more"))
    );
}
