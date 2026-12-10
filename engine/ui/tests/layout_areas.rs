//! Where each part of a laid-out interface landed, by its place in the tree (`docs/specs/pack-screens-spec.md`, section 7):
//! what the inspector outlines and names.

use ui::{
    Anchor, Color, Direction, Draw, GLYPH, Layout, Node, Panel, Rect, Ui, layout, layout_beside,
};

fn panel(title: Option<&str>, direction: Direction, children: Vec<Node>) -> Panel {
    Panel {
        title: title.map(str::to_owned),
        color: Color::BLACK,
        title_color: Color::WHITE,
        border: Color::BORDER,
        direction,
        children,
    }
}

fn label(text: &str) -> Node {
    Node::Label {
        text: text.to_owned(),
        color: Color::WHITE,
    }
}

fn interface(anchor: Anchor, root: Panel) -> Ui {
    Ui {
        modal: false,
        anchor,
        root,
    }
}

fn area_of(laid: &Layout, ui: usize, path: &[usize]) -> Rect {
    laid.area_of(ui, path)
        .unwrap_or_else(|| panic!("no area for {path:?}: {:?}", laid.areas))
}

const SCREEN: (i32, i32) = (800, 600);

/// A column of a label, a button, and a panel of a label and a bar.
fn sample() -> Ui {
    interface(
        Anchor::TopLeft,
        panel(
            Some("Title"),
            Direction::Column,
            vec![
                label("hello"),
                Node::Button {
                    id: 7,
                    text: "Go".to_owned(),
                },
                Node::Panel(panel(
                    None,
                    Direction::Row,
                    vec![
                        label("in"),
                        Node::Bar {
                            permille: 500,
                            cells: 4,
                            color: Color::WHITE,
                        },
                    ],
                )),
                Node::Space(6),
            ],
        ),
    )
}

#[test]
fn every_part_has_the_area_it_is_drawn_in() {
    let laid = layout(&[sample()], SCREEN, 1, None);
    // the root is the border the panel is painted with
    let Draw::Rect { area: border, .. } = laid.draws[0] else {
        panic!("the first thing drawn is the panel's border");
    };
    assert_eq!(area_of(&laid, 0, &[]), border);
    // a label is where its letters are
    let hello = laid
        .draws
        .iter()
        .find_map(|draw| match draw {
            Draw::Text { x, y, text, .. } if text == "hello" => Some((*x, *y)),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        area_of(&laid, 0, &[0]),
        Rect {
            x: hello.0,
            y: hello.1,
            width: 5 * GLYPH,
            height: GLYPH
        }
    );
    // a button is where it is pressed
    assert_eq!(area_of(&laid, 0, &[1]), laid.buttons[0].area);
    // what is in a panel is in it, in order, and a part nested deeper has a longer path
    let inner = area_of(&laid, 0, &[2]);
    let (word, bar) = (area_of(&laid, 0, &[2, 0]), area_of(&laid, 0, &[2, 1]));
    assert!(inner.contains(word.x, word.y) && inner.contains(bar.x, bar.y));
    assert!(word.x + word.width <= bar.x, "a row goes left to right");
    assert_eq!(bar.width, 4 * GLYPH);
    assert_eq!(area_of(&laid, 0, &[3]).height, 6);
}

#[test]
fn the_part_at_a_pixel_is_the_innermost_one() {
    let laid = layout(&[sample()], SCREEN, 1, None);
    let word = area_of(&laid, 0, &[2, 0]);
    let at = |x: i32, y: i32| laid.part_at(x, y).map(|found| found.path.clone());
    assert_eq!(at(word.x, word.y), Some(vec![2, 0]));
    // in the padding of the inner panel, and then of the whole
    let inner = area_of(&laid, 0, &[2]);
    assert_eq!(at(inner.x, inner.y), Some(vec![2]));
    let root = area_of(&laid, 0, &[]);
    assert_eq!(at(root.x, root.y), Some(vec![]));
    assert_eq!(at(root.x + root.width, root.y + root.height), None);
    assert_eq!(at(799, 599), None);
}

#[test]
fn a_scale_multiplies_the_areas_as_it_does_the_drawing() {
    let one = layout(&[sample()], SCREEN, 1, None);
    let two = layout(&[sample()], SCREEN, 2, None);
    let (small, big) = (area_of(&one, 0, &[2, 1]), area_of(&two, 0, &[2, 1]));
    assert_eq!((big.width, big.height), (small.width * 2, small.height * 2));
}

#[test]
fn text_broken_into_lines_is_still_one_part() {
    let long = "word ".repeat(40);
    let ui = interface(
        Anchor::TopLeft,
        panel(None, Direction::Column, vec![label(&long), label("after")]),
    );
    let laid = layout(&[ui], (200, 600), 1, None);
    let lines = laid
        .areas
        .iter()
        .filter(|part| part.path == [0])
        .collect::<Vec<_>>();
    assert!(lines.len() > 3, "{lines:?}");
    // the part is all its lines, and the label after is one place below them
    let whole = area_of(&laid, 0, &[0]);
    // (the lines are children of the panel, so the panel's gap is between them)
    let count = lines.len() as i32;
    assert_eq!(whole.height, count * GLYPH + (count - 1) * 4);
    let after = area_of(&laid, 0, &[1]);
    assert!(after.y >= whole.y + whole.height);
    // every line is found as the same part
    for line in lines {
        assert_eq!(
            laid.part_at(line.area.x, line.area.y)
                .map(|part| &part.path),
            Some(&vec![0])
        );
    }
}

#[test]
fn text_broken_inside_a_panel_in_a_panel_is_traced_to_its_written_place() {
    let long = "word ".repeat(30);
    let ui = interface(
        Anchor::TopLeft,
        panel(
            None,
            Direction::Column,
            vec![
                label("first"),
                Node::Panel(panel(
                    None,
                    Direction::Column,
                    vec![label("a"), label(&long)],
                )),
            ],
        ),
    );
    let laid = layout(&[ui], (200, 600), 1, None);
    let found: Vec<_> = laid
        .areas
        .iter()
        .filter(|part| part.path == [1, 1])
        .collect();
    assert!(found.len() > 2, "{:?}", laid.areas);
    assert_eq!(area_of(&laid, 0, &[1, 0]).height, GLYPH);
}

#[test]
fn text_cut_for_being_taller_than_the_screen_leaves_the_parts_that_are_left() {
    let long = "word ".repeat(400);
    let ui = interface(
        Anchor::TopLeft,
        panel(None, Direction::Column, vec![label("top"), label(&long)]),
    );
    let laid = layout(&[ui], (200, 100), 1, None);
    // nothing is named that was cut away, and what is named is on the screen
    for part in &laid.areas {
        assert!(part.area.y + part.area.height <= 100, "{part:?}");
        assert!(part.path.is_empty() || part.path[0] < 2);
    }
    assert!(laid.areas.iter().any(|part| part.path == [0]));
}

#[test]
fn a_row_of_panels_is_traced_without_being_broken() {
    let ui = interface(
        Anchor::Bottom,
        panel(
            None,
            Direction::Row,
            vec![
                Node::Panel(panel(None, Direction::Column, vec![label("a"), label("b")])),
                Node::Panel(panel(None, Direction::Column, vec![label("c")])),
            ],
        ),
    );
    let laid = layout(&[ui], SCREEN, 1, None);
    let (a, b, c) = (
        area_of(&laid, 0, &[0, 0]),
        area_of(&laid, 0, &[0, 1]),
        area_of(&laid, 0, &[1, 0]),
    );
    assert_eq!(a.x, b.x);
    assert!(b.y > a.y);
    assert!(c.x > a.x);
}

#[test]
fn the_interfaces_are_told_apart_by_their_place_in_the_list() {
    let first = interface(
        Anchor::TopLeft,
        panel(None, Direction::Column, vec![label("one")]),
    );
    let second = interface(
        Anchor::BottomRight,
        panel(None, Direction::Column, vec![label("two")]),
    );
    let laid = layout(&[first, second], SCREEN, 1, None);
    let one = area_of(&laid, 0, &[0]);
    let two = area_of(&laid, 1, &[0]);
    assert!(two.x > one.x && two.y > one.y);
    assert_eq!(laid.part_at(two.x, two.y).map(|part| part.ui), Some(1));
    assert_eq!(laid.part_at(one.x, one.y).map(|part| part.ui), Some(0));
}

#[test]
fn what_is_taken_by_the_script_box_moves_the_areas_with_the_drawing() {
    let taken = [(
        Anchor::TopLeft,
        Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 50,
        },
    )];
    let plain = layout(&[sample()], SCREEN, 1, None);
    let beside = layout_beside(&[sample()], SCREEN, 1, None, &taken);
    assert!(area_of(&beside, 0, &[0]).y > area_of(&plain, 0, &[0]).y);
}

#[test]
fn there_is_nothing_to_find_where_nothing_was_laid_out() {
    let laid = layout(&[], SCREEN, 1, None);
    assert!(laid.areas.is_empty());
    assert_eq!(laid.part_at(1, 1), None);
    assert_eq!(laid.area_of(0, &[]), None);
}
