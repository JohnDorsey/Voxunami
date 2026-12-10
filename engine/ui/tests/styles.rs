//! Looks by name: the engine's five, what files change and add, and how a screen is drawn with them
//! (`docs/specs/pack-screens-spec.md`, section 3).

use binary_codec::{ByteReader, ByteWriter};
use ui::{Color, Data, Node, Panel, Screen, Styles};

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

fn color(red: i64, green: i64, blue: i64) -> Data {
    Data::List(vec![
        Data::Integer(red),
        Data::Integer(green),
        Data::Integer(blue),
    ])
}

/// A screen that is a panel of the style `outer`, with a title, holding a label and a bar of the style `inner`.
fn screen(outer: &str, inner: &str) -> Screen {
    let part = |kind: &str, entries: &[(&str, Data)]| {
        let mut all = vec![("type", text(kind)), ("style", text(inner))];
        all.extend_from_slice(entries);
        map(&all)
    };
    Screen::read(&map(&[
        ("type", text("screen")),
        ("title", text("T")),
        ("style", text(outer)),
        (
            "children",
            Data::List(vec![
                part("label", &[("text", text("x"))]),
                part("bar", &[("fraction", Data::Float(0.5))]),
            ]),
        ),
    ]))
    .unwrap_or_else(|error| panic!("{error}"))
}

/// The colours drawn: the panel's own, its title's and its border's, then the label's and the bar's.
fn colors(styles: &Styles, outer: &str, inner: &str) -> [[u8; 3]; 5] {
    let drawn = screen(outer, inner).drawn(styles, &|_| Color::BLACK, &mut |_| 0);
    let Panel {
        color,
        title_color,
        border,
        children,
        ..
    } = drawn.root;
    let mark = |node: &Node| match node {
        Node::Label { color, .. } | Node::Bar { color, .. } => color.0,
        other => panic!("{other:?}"),
    };
    [
        color.0,
        title_color.0,
        border.0,
        mark(&children[0]),
        mark(&children[1]),
    ]
}

fn read(styles: Data) -> Styles {
    Styles::read(&styles).unwrap_or_else(|error| panic!("{error}"))
}

const WHITE: [u8; 3] = [255, 255, 255];
const EDGE: [u8; 3] = [200, 200, 200];

#[test]
fn the_engines_five_looks_are_as_they_were() {
    let styles = Styles::default();
    for (name, panel, mark) in [
        ("default", [20, 20, 30], WHITE),
        ("muted", [45, 45, 45], [170, 170, 170]),
        ("good", [20, 60, 30], [120, 220, 120]),
        ("warning", [75, 58, 10], [240, 200, 80]),
        ("bad", [75, 22, 20], [240, 110, 100]),
    ] {
        assert_eq!(
            colors(&styles, name, name),
            [panel, WHITE, EDGE, mark, mark],
            "{name}"
        );
    }
}

#[test]
fn a_file_adds_looks_and_changes_the_engines_and_what_it_leaves_out_stays() {
    let styles = read(map(&[
        (
            "pack:slot",
            map(&[("panel", color(1, 2, 3)), ("border", color(4, 5, 6))]),
        ),
        ("warning", map(&[("text", color(7, 8, 9))])),
    ]));
    // a look of a pack's own takes what it does not say from the default
    assert_eq!(
        colors(&styles, "pack:slot", "default"),
        [[1, 2, 3], WHITE, [4, 5, 6], WHITE, WHITE]
    );
    // a changed one of the engine's keeps its own other colours, and a text colour colours its titles too
    assert_eq!(
        colors(&styles, "warning", "warning"),
        [[75, 58, 10], [7, 8, 9], EDGE, [7, 8, 9], [7, 8, 9]]
    );
    // the others are untouched
    assert_eq!(colors(&styles, "good", "muted")[0], [20, 60, 30]);
    // a look there is none of is drawn as the default
    assert_eq!(
        colors(&styles, "other:gone", "other:gone"),
        colors(&styles, "default", "default")
    );
}

#[test]
fn a_changed_default_reaches_what_does_not_say_otherwise() {
    let styles = read(map(&[(
        "default",
        map(&[
            ("panel", color(9, 9, 9)),
            ("text", color(1, 1, 1)),
            ("border", color(2, 2, 2)),
        ]),
    )]));
    assert_eq!(
        colors(&styles, "default", "default"),
        [[9, 9, 9], [1, 1, 1], [2, 2, 2], [1, 1, 1], [1, 1, 1]]
    );
    // the engine's other looks say their own panel and text, and take the border
    assert_eq!(
        colors(&styles, "bad", "bad"),
        [
            [75, 22, 20],
            [1, 1, 1],
            [2, 2, 2],
            [240, 110, 100],
            [240, 110, 100]
        ]
    );
}

#[test]
fn a_later_file_changes_what_an_earlier_one_said_key_by_key() {
    let mut styles = read(map(&[(
        "pack:a",
        map(&[("panel", color(1, 1, 1)), ("text", color(2, 2, 2))]),
    )]));
    styles.extend(&read(map(&[("pack:a", map(&[("text", color(3, 3, 3))]))])));
    assert_eq!(
        colors(&styles, "pack:a", "pack:a"),
        [[1, 1, 1], [3, 3, 3], EDGE, [3, 3, 3], [3, 3, 3]]
    );
    assert_eq!(styles.names().collect::<Vec<_>>(), ["pack:a"]);
}

#[test]
fn what_is_wrong_in_a_file_of_looks_is_refused_saying_where() {
    let said = |data: Data| Styles::read(&data).unwrap_err().to_string();
    assert_eq!(
        said(Data::List(vec![])),
        "must be a dictionary of looks by name, not a list"
    );
    assert_eq!(
        said(map(&[("shiny", map(&[]))])),
        "shiny: a look must be one of default, muted, good, warning, bad, or have a name like pack:name"
    );
    assert_eq!(
        said(map(&[("pack:a", map(&[("pannel", color(1, 1, 1))]))])),
        "pack:a: a look must have only these keys: panel, text, border (not \"pannel\")"
    );
    for wrong in [
        color(1, 2, 256),
        color(-1, 2, 3),
        Data::List(vec![Data::Integer(1)]),
        text("red"),
    ] {
        assert_eq!(
            said(map(&[("pack:a", map(&[("panel", wrong)]))])),
            "pack:a.panel: a colour must be three whole numbers from 0 to 255, as [255, 200, 0]"
        );
    }
}

#[test]
fn a_look_of_a_packs_name_survives_the_wire_and_a_screen_may_use_it() {
    let screen = screen("pack:slot", "pack:row");
    let mut writer = ByteWriter::new();
    screen.encode(&mut writer);
    let bytes = writer.into_bytes();
    let mut reader = ByteReader::new(&bytes);
    assert_eq!(Screen::decode(&mut reader), Ok(screen));
    reader.finish().unwrap();
}
