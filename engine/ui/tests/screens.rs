//! A screen as it is written: its limits, its values, its byte form and how it is drawn (`docs/specs/screens-spec.md`).

use std::collections::BTreeMap;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use proptest::prelude::*;
use ui::{
    Anchor, Color, Data, Direction, Fault, Flow, Fraction, Node, Part, PartKind, Place, Screen,
    ScreenError, Section, Slot, Style, Text,
};

fn id(text: &str) -> NamespacedId {
    text.parse().unwrap()
}

fn label(text: Text) -> Part {
    PartKind::Label {
        text,
        style: Style::Default,
    }
    .into()
}

fn button(action: &str, text: &str) -> Part {
    PartKind::Button {
        text: Text::plain(text),
        action: action.to_owned(),
    }
    .into()
}

fn screen(children: Vec<Part>) -> Screen {
    Screen {
        root: Section {
            children,
            ..Section::default()
        },
        ..Screen::default()
    }
}

fn keyed(fallback: &str, with: &[(&str, Text)]) -> Text {
    Text::Keyed {
        key: id("pack:text"),
        fallback: fallback.to_owned(),
        with: with
            .iter()
            .map(|(name, text)| ((*name).to_owned(), text.clone()))
            .collect(),
    }
}

/// A filled screen that uses every kind of part.
fn everything() -> Screen {
    Screen {
        name: Some("menu".to_owned()),
        place: Place::BottomEnd,
        takes_input: true,
        root: Section {
            title: Some(keyed("Coins: {gold}", &[("gold", Text::plain("5"))])),
            direction: Flow::Row,
            style: Style::Warning,
            children: vec![
                Part {
                    name: Some("hello".to_owned()),
                    kind: PartKind::Label {
                        text: Text::plain("hello"),
                        style: Style::Muted,
                    },
                },
                button("keep", "Keep it"),
                PartKind::Bar {
                    fraction: Fraction::Permille(640),
                    width: 10,
                    style: Style::Good,
                }
                .into(),
                PartKind::Swatch {
                    block: Slot::Given(id("pack:stone")),
                    count: Some(Slot::Given(64)),
                    selected: Slot::Given(true),
                }
                .into(),
                PartKind::Space(12).into(),
                PartKind::Panel(Section {
                    style: Style::Bad,
                    children: vec![button("inner", "Inner")],
                    ..Section::default()
                })
                .into(),
            ],
        },
        ..Screen::default()
    }
}

/// The screen drawn with every block black and each button numbered by its place.
fn drawn(screen: &Screen) -> ui::Ui {
    let actions = screen.actions();
    screen.drawn(&ui::Styles::default(), &|_| Color::BLACK, &mut |action| {
        actions.iter().position(|other| *other == action).unwrap() as u32
    })
}

fn encoded(screen: &Screen) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    screen.encode(&mut writer);
    writer.into_bytes()
}

fn decoded(bytes: &[u8]) -> Result<Screen, DecodeError> {
    let mut reader = ByteReader::new(bytes);
    let screen = Screen::decode(&mut reader)?;
    reader.finish()?;
    Ok(screen)
}

fn refused(screen: &Screen) -> String {
    screen.check().unwrap_err().to_string()
}

#[test]
fn a_screen_survives_its_byte_form_and_nothing_else_is_read() {
    let everything = everything();
    everything.check().unwrap();
    let bytes = encoded(&everything);
    assert_eq!(decoded(&bytes), Ok(everything));
    for length in 0..bytes.len() {
        assert!(decoded(&bytes[..length]).is_err(), "cut at {length}");
    }
    let mut longer = bytes;
    longer.push(0);
    assert_eq!(decoded(&longer), Err(DecodeError::TrailingBytes(1)));
}

#[test]
fn a_screen_that_was_not_filled_cannot_be_read() {
    let unfilled = screen(vec![label(Text::Value("visits".to_owned()))]);
    assert!(decoded(&encoded(&unfilled)).is_err());
    let unfilled = screen(vec![
        PartKind::Bar {
            fraction: Fraction::Value("full".to_owned()),
            width: 3,
            style: Style::Default,
        }
        .into(),
    ]);
    assert!(decoded(&encoded(&unfilled)).is_err());
}

#[test]
fn each_limit_says_where() {
    let long = "a".repeat(81);
    let at = |children| refused(&screen(children));
    assert_eq!(
        at(vec![
            label(Text::plain("fine")),
            label(Text::plain(long.clone()))
        ]),
        "children[1].text: a piece of text must not be longer than 80 letters"
    );
    screen(vec![label(Text::plain("a".repeat(80)))])
        .check()
        .unwrap();
    assert_eq!(
        at(vec![button("a b", "x")]),
        "children[0].action: a name must be 1 to 32 letters, digits and _, not \"a b\""
    );
    assert_eq!(
        at(vec![button("go", "x"), button("go", "y")]),
        "children[1]: two buttons must not ask for \"go\""
    );
    let named = |name: &str| Part {
        name: Some(name.to_owned()),
        kind: PartKind::Space(1),
    };
    assert_eq!(
        at(vec![named("a"), named("a")]),
        "children[1]: two parts must not be named \"a\""
    );
    assert_eq!(
        at(vec![PartKind::Space(65).into()]),
        "children[0]: a space must be at most 64"
    );
    screen(vec![PartKind::Space(64).into()]).check().unwrap();
    assert_eq!(
        at(vec![label(keyed("x", &[("a", keyed("y", &[]))]))]),
        "children[0].text: a thing put into a text must be a text or a value, not another keyed text"
    );
    let many: Vec<Part> = (0..201).map(|_| PartKind::Space(1).into()).collect();
    assert_eq!(
        at(many),
        "children[200]: there must not be more than 200 parts"
    );
    let mut deep = Section::default();
    for _ in 0..6 {
        deep = Section {
            children: vec![PartKind::Panel(deep).into()],
            ..Section::default()
        };
    }
    let deep = Screen {
        root: deep,
        ..Screen::default()
    };
    assert_eq!(
        deep.check().unwrap_err().fault,
        Fault::TooDeep,
        "the root and six panels are seven"
    );
    assert!(decoded(&encoded(&deep)).is_err());
}

#[test]
fn values_are_put_where_they_are_asked_for_as_a_script_prints_them() {
    let template = Screen {
        root: Section {
            title: Some(Text::Value("who".to_owned())),
            children: vec![
                label(keyed(
                    "{count} coins, {ready}, {rate} {unknown} {",
                    &[
                        ("count", Text::Value("count".to_owned())),
                        ("ready", Text::Value("ready".to_owned())),
                        ("rate", Text::Value("rate".to_owned())),
                    ],
                )),
                PartKind::Bar {
                    fraction: Fraction::Value("full".to_owned()),
                    width: 8,
                    style: Style::Default,
                }
                .into(),
            ],
            ..Section::default()
        },
        ..Screen::default()
    };
    template.check().unwrap();
    assert_eq!(
        template.wanted_values().into_iter().collect::<Vec<_>>(),
        ["count", "full", "rate", "ready", "who"]
    );
    let mut values: BTreeMap<String, Data> = [
        ("who", Data::Text("Alex".to_owned())),
        ("count", Data::Integer(5)),
        ("ready", Data::Truth(true)),
        ("rate", Data::Float(2.0)),
        ("full", Data::Float(0.25)),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into();
    let filled = template.filled(&values).unwrap();
    let drawn = drawn(&filled);
    assert_eq!(drawn.root.title.as_deref(), Some("Alex"));
    assert!(
        matches!(&drawn.root.children[0], Node::Label { text, .. } if text == "5 coins, True, 2.0 {unknown} {"),
        "{drawn:?}"
    );
    assert!(matches!(
        drawn.root.children[1],
        Node::Bar { permille: 250, .. }
    ));
    assert_eq!(decoded(&encoded(&filled)), Ok(filled));
    let wrong = |values: &BTreeMap<String, Data>| template.filled(values).unwrap_err().to_string();
    values.insert("full".to_owned(), Data::Float(1.5));
    assert_eq!(
        wrong(&values),
        "children[1]: the value \"full\" fills a bar, so it must be a number from 0 to 1"
    );
    values.insert("full".to_owned(), Data::Float(f64::NAN));
    assert!(wrong(&values).contains("from 0 to 1"));
    values.insert("full".to_owned(), Data::Integer(1));
    values.insert("who".to_owned(), Data::Text("a".repeat(81)));
    assert_eq!(
        wrong(&values),
        "title: the value \"who\" must not be longer than 80 letters"
    );
    values.remove("who");
    assert_eq!(wrong(&values), "title: there is no value \"who\"");
}

#[test]
fn it_is_drawn_with_the_colours_of_its_looks_and_its_buttons_numbered_in_order() {
    let screen = everything();
    assert_eq!(screen.actions(), ["keep", "inner"]);
    assert_eq!(screen.button_text("inner").as_deref(), Some("Inner"));
    assert_eq!(screen.button_text("absent"), None);
    let drawn = screen.drawn(
        &ui::Styles::default(),
        &|block| {
            assert_eq!(*block, id("pack:stone"));
            Color([1, 2, 3])
        },
        &mut |action| if action == "keep" { 7 } else { 3 },
    );
    assert!(drawn.modal);
    assert_eq!(drawn.anchor, Anchor::BottomRight);
    assert_eq!(drawn.root.title.as_deref(), Some("Coins: 5"));
    assert_eq!(drawn.root.direction, Direction::Row);
    assert_eq!(drawn.button_ids(), [7, 3]);
    assert!(matches!(
        drawn.root.children[3],
        Node::Swatch {
            color: Color([1, 2, 3]),
            count: Some(64),
            selected: true
        }
    ));
    drawn.check().unwrap();
}

#[test]
fn a_screen_takes_input_if_it_has_a_button_or_says_so() {
    let mut quiet = screen(vec![label(Text::plain("x"))]);
    assert!(!quiet.wants_input());
    assert!(!drawn(&quiet).modal);
    quiet.takes_input = true;
    assert!(quiet.wants_input());
    assert!(screen(vec![button("a", "b")]).wants_input());
}

fn arbitrary_name() -> impl Strategy<Value = String> {
    "[a-z_]{1,6}"
}

fn arbitrary_plain() -> impl Strategy<Value = Text> {
    "\\PC{0,20}".prop_map(Text::Plain)
}

fn arbitrary_text() -> impl Strategy<Value = Text> {
    prop_oneof![
        arbitrary_plain(),
        (
            "\\PC{0,20}",
            prop::collection::btree_map(arbitrary_name(), arbitrary_plain(), 0..3)
        )
            .prop_map(|(fallback, with)| Text::Keyed {
                key: id("pack:text"),
                fallback,
                with,
            }),
    ]
}

fn arbitrary_style() -> impl Strategy<Value = Style> {
    prop::sample::select(Style::ALL.to_vec())
}

fn arbitrary_part() -> impl Strategy<Value = Part> {
    let leaf = prop_oneof![
        (arbitrary_text(), arbitrary_style())
            .prop_map(|(text, style)| PartKind::Label { text, style }),
        (arbitrary_text(), arbitrary_name())
            .prop_map(|(text, action)| PartKind::Button { text, action }),
        (0..=1000u16, 0..=40u16, arbitrary_style()).prop_map(|(permille, width, style)| {
            PartKind::Bar {
                fraction: Fraction::Permille(permille),
                width,
                style,
            }
        }),
        (any::<Option<u32>>(), any::<bool>()).prop_map(|(count, selected)| PartKind::Swatch {
            block: Slot::Given(id("pack:stone")),
            count: count.map(Slot::Given),
            selected: Slot::Given(selected),
        }),
        (0..=64u16).prop_map(PartKind::Space),
    ]
    .prop_map(Part::from);
    leaf.prop_recursive(5, 30, 5, |inner| {
        (
            prop::option::of(arbitrary_text()),
            prop::bool::ANY,
            arbitrary_style(),
            prop::collection::vec(inner, 0..5),
        )
            .prop_map(|(title, row, style, children)| {
                PartKind::Panel(Section {
                    title,
                    direction: if row { Flow::Row } else { Flow::Column },
                    style,
                    children,
                })
                .into()
            })
    })
}

fn arbitrary_screen() -> impl Strategy<Value = Screen> {
    (
        prop::option::of(arbitrary_name()),
        prop::sample::select(Place::ALL.to_vec()),
        prop::bool::ANY,
        prop::collection::vec(arbitrary_part(), 0..6),
    )
        .prop_map(|(name, place, takes_input, children)| Screen {
            name,
            place,
            takes_input,
            root: Section {
                children,
                ..Section::default()
            },
            ..Screen::default()
        })
}

proptest! {
    #[test]
    fn any_screen_within_the_limits_survives_the_wire_unchanged(screen in arbitrary_screen()) {
        let bytes = encoded(&screen);
        match screen.check() {
            Ok(()) => {
                prop_assert_eq!(decoded(&bytes), Ok(screen.clone()));
                drawn(&screen).check().unwrap();
            }
            Err(ScreenError { .. }) => prop_assert!(decoded(&bytes).is_err()),
        }
    }

    #[test]
    fn whatever_bytes_are_read_are_the_one_form_of_what_they_give(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        if let Ok(screen) = decoded(&bytes) {
            prop_assert_eq!(encoded(&screen), bytes);
        }
    }
}

#[test]
fn bytes_nested_thousands_deep_are_refused_without_building_them() {
    // The header of a screen, then a panel whose only part is a panel, and so on: without a guard while reading, this is
    // as deep as the message is long and overflows the stack.
    let mut bytes = vec![0u8, 0, 0];
    for _ in 0..5_000 {
        // a section: no title, a column, the default look, one part; which has no name and is a panel
        bytes.extend([0, 0, 0, 1, 0, 0]);
    }
    bytes.extend([0, 0, 0, 0]);
    assert!(decoded(&bytes).is_err());
}

// ---- reading plain data ----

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

fn of(children: Vec<Data>) -> Data {
    part("screen", &[("children", Data::List(children))])
}

#[test]
fn the_data_of_a_screen_is_read_into_it() {
    let data = part(
        "screen",
        &[
            ("name", text("menu")),
            (
                "title",
                map(&[
                    ("key", text("pack:text")),
                    ("fallback", text("Coins: {gold}")),
                    ("with", map(&[("gold", map(&[("value", text("gold"))]))])),
                ]),
            ),
            ("place", text("bottom_end")),
            ("takes_input", Data::Truth(true)),
            ("direction", text("row")),
            ("style", text("warning")),
            (
                "children",
                Data::List(vec![
                    part(
                        "label",
                        &[
                            ("name", text("hello")),
                            ("text", text("hello {not}")),
                            ("style", text("muted")),
                        ],
                    ),
                    part(
                        "button",
                        &[("text", text("Keep it")), ("action", text("keep"))],
                    ),
                    part(
                        "bar",
                        &[("fraction", Data::Float(0.64)), ("style", text("good"))],
                    ),
                    part(
                        "bar",
                        &[
                            ("fraction", map(&[("value", text("full"))])),
                            ("width", Data::Integer(3)),
                        ],
                    ),
                    part(
                        "swatch",
                        &[
                            ("block", text("pack:stone")),
                            ("count", Data::Integer(64)),
                            ("selected", Data::Truth(true)),
                        ],
                    ),
                    part("space", &[("size", Data::Integer(12))]),
                    part(
                        "panel",
                        &[
                            ("title", Data::Nothing),
                            (
                                "children",
                                Data::List(vec![part(
                                    "label",
                                    &[("text", map(&[("value", text("who"))]))],
                                )]),
                            ),
                        ],
                    ),
                ]),
            ),
        ],
    );
    let screen = Screen::read(&data).unwrap();
    assert_eq!(screen.name.as_deref(), Some("menu"));
    assert_eq!(screen.place, Place::BottomEnd);
    assert!(screen.takes_input);
    assert_eq!(screen.root.direction, Flow::Row);
    assert_eq!(screen.root.style, Style::Warning);
    assert_eq!(
        screen.wanted_values().into_iter().collect::<Vec<_>>(),
        ["full", "gold", "who"]
    );
    assert_eq!(
        screen.root.children[0],
        Part {
            name: Some("hello".to_owned()),
            kind: PartKind::Label {
                text: Text::plain("hello {not}"),
                style: Style::Muted,
            }
        }
    );
    assert_eq!(screen.root.children[1], button("keep", "Keep it"));
    assert_eq!(
        screen.root.children[2].kind,
        PartKind::Bar {
            fraction: Fraction::Permille(640),
            width: 10,
            style: Style::Good
        }
    );
    assert_eq!(screen.root.children[5], PartKind::Space(12).into());
    assert!(
        matches!(&screen.root.children[6].kind, PartKind::Panel(section) if section.title.is_none())
    );
}

#[test]
fn the_least_a_screen_can_say_is_its_type() {
    assert_eq!(Screen::read(&of(vec![])), Ok(Screen::default()));
    assert_eq!(Screen::read(&part("screen", &[])), Ok(Screen::default()));
}

#[test]
fn what_is_wrong_is_refused_saying_where() {
    let said = |data: Data| Screen::read(&data).unwrap_err().to_string();
    let one = |child: Data| {
        said(of(vec![
            part("space", &[("size", Data::Integer(1))]),
            child,
        ]))
    };
    for (data, why) in [
        (
            text("screen"),
            "must be a dictionary with a \"type\", not a text",
        ),
        (map(&[]), "must have a \"type\""),
        (
            part("panel", &[]),
            "the whole must be of type \"screen\", not \"panel\"",
        ),
        (
            part("screen", &[("titel", text("x"))]),
            "a screen must have only these keys: type, name, title, children, place, direction, style, takes_input, if, unless (not \"titel\")",
        ),
        (
            part("screen", &[("place", text("left"))]),
            "place: must be one of center, top, bottom, start, end, top_start, top_end, bottom_start, bottom_end, not \"left\"",
        ),
        (
            part("screen", &[("children", text("x"))]),
            "children: must be a list, not a text",
        ),
    ] {
        assert_eq!(said(data), why);
    }
    for (child, why) in [
        (
            part("button", &[("txt", text("x")), ("action", text("a"))]),
            "children[1]: a button must have only these keys: type, name, text, action, if, unless (not \"txt\")",
        ),
        (
            part("button", &[("text", text("x"))]),
            "children[1]: a button must have \"action\"",
        ),
        (
            part("label", &[]),
            "children[1]: a label must have \"text\"",
        ),
        (
            part("label", &[("text", Data::Integer(3))]),
            "children[1].text: must be a text, a {\"value\": ...} or a {\"key\": ...}, not a whole number",
        ),
        (
            part("lable", &[]),
            "children[1]: a part must be one of panel, label, button, bar, swatch, space, each, not \"lable\"",
        ),
        (
            part("screen", &[]),
            "children[1]: a screen must be the whole, and not a part of one",
        ),
        (
            part("label", &[("text", text("x")), ("style", text("red"))]),
            "children[1].style: must be one of default, muted, good, warning, bad, or a name like pack:name, not \"red\"",
        ),
        (
            part("bar", &[("fraction", Data::Integer(2))]),
            "children[1].fraction: must be a number from 0 to 1",
        ),
        (
            part("bar", &[("fraction", Data::Float(f64::NAN))]),
            "children[1].fraction: must be a number from 0 to 1",
        ),
        (
            part("space", &[("size", Data::Integer(-1))]),
            "children[1].size: must be 0 or more and small enough to be used here, not -1",
        ),
        (
            part("space", &[("size", Data::Integer(65))]),
            "children[1]: a space must be at most 64",
        ),
        (
            part("swatch", &[("block", text("stone"))]),
            "children[1].block: must be an identifier like pack:name, not \"stone\"",
        ),
        (
            part("label", &[("text", map(&[("key", text("pack:a"))]))]),
            "children[1].text: a keyed text must have \"fallback\"",
        ),
        (
            part("label", &[("text", map(&[("value", text("a b"))]))]),
            "children[1].text: a name must be 1 to 32 letters, digits and _, not \"a b\"",
        ),
        (
            part(
                "label",
                &[("text", map(&[("value", text("a")), ("key", text("p:a"))]))],
            ),
            "children[1].text: a value must have only these keys: value (not \"key\")",
        ),
    ] {
        assert_eq!(one(child), why);
    }
}

#[test]
fn data_that_is_too_deep_or_too_big_is_refused_before_it_is_walked() {
    let mut deep = part("panel", &[]);
    // (building and dropping the data itself recurses, so whoever makes it bounds how deep it is)
    for _ in 0..100 {
        deep = part("panel", &[("children", Data::List(vec![deep]))]);
    }
    let error = Screen::read(&of(vec![deep])).unwrap_err();
    assert_eq!(error.problem, "panels must not be nested more than 6 deep");
    let many = of(vec![part("space", &[("size", Data::Integer(1))]); 100_000]);
    assert_eq!(
        Screen::read(&many).unwrap_err().problem,
        "there must not be more than 200 parts"
    );
}

fn arbitrary_data() -> impl Strategy<Value = Data> {
    let word = prop::sample::select(vec![
        "type", "screen", "panel", "label", "button", "bar", "swatch", "space", "text", "action",
        "children", "title", "value", "key", "fallback", "with", "name", "fraction", "size",
        "block", "pack:a", "row", "good",
    ])
    .prop_map(str::to_owned);
    let leaf = prop_oneof![
        Just(Data::Nothing),
        any::<bool>().prop_map(Data::Truth),
        (-3i64..100).prop_map(Data::Integer),
        (-1.0f64..2.0).prop_map(Data::Float),
        word.clone().prop_map(Data::Text),
    ];
    leaf.prop_recursive(5, 40, 6, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Data::List),
            prop::collection::vec((word.clone(), inner), 0..6).prop_map(Data::Map),
        ]
    })
}

proptest! {
    #[test]
    fn whatever_data_is_accepted_is_a_screen_that_survives_the_wire(
        children in prop::collection::vec(arbitrary_data(), 0..4)
    ) {
        if let Ok(screen) = Screen::read(&of(children)) {
            screen.check().unwrap();
            let values: BTreeMap<String, Data> = screen
                .wanted_values()
                .into_iter()
                .map(|name| (name, Data::Integer(1)))
                .collect();
            let filled = screen.filled(&values).unwrap();
            prop_assert_eq!(decoded(&encoded(&filled)), Ok(filled));
        }
    }
}
