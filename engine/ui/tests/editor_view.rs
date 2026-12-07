//! How a text editor is drawn: its panel, rows, line numbers, selection and cursor, and which letter a pixel is on.

use ui::{
    Anchor, CURSOR_COLOR, Color, Draw, EditorDrawing, EditorLook, Rect, SELECTION_COLOR,
    TextEditor, Ui, Writing, draw_editor, layout, layout_beside,
};

const SCREEN: (i32, i32) = (800, 600);

fn look() -> EditorLook<'static> {
    EditorLook {
        title: Some("script"),
        footer: Some("Esc closes"),
        line_numbers: true,
        background: Color::BLACK,
        columns: 40,
        fewest_rows: 3,
        most_rows: 8,
    }
}

fn editor(text: &str) -> TextEditor {
    let mut editor = TextEditor::new(Writing::Code, 10_000);
    editor.set_text(text);
    editor
}

/// The texts drawn, with the pixel each starts at.
fn texts(drawn: &EditorDrawing) -> Vec<(i32, i32, String)> {
    drawn
        .draws
        .iter()
        .filter_map(|draw| match draw {
            Draw::Text { x, y, text, .. } => Some((*x, *y, text.clone())),
            _ => None,
        })
        .collect()
}

fn rects(drawn: &EditorDrawing, color: [u8; 4]) -> Vec<Rect> {
    drawn
        .draws
        .iter()
        .filter_map(|draw| match draw {
            Draw::Rect { area, color: of } if *of == color => Some(*area),
            _ => None,
        })
        .collect()
}

fn text_at(drawn: &EditorDrawing, wanted: &str) -> (i32, i32) {
    let texts = texts(drawn);
    let (x, y, _) = texts
        .iter()
        .find(|(_, _, text)| text == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} is drawn: {texts:?}"));
    (*x, *y)
}

#[test]
fn the_panel_sits_at_its_anchor_and_grows_with_the_text_between_the_fewest_and_most_rows() {
    let height = |lines: usize, scale: i32| {
        let mut text = editor(&vec!["x"; lines].join("\n"));
        let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, scale);
        assert_eq!(drawn.area.x, 8 * scale);
        assert_eq!(drawn.area.y + drawn.area.height, SCREEN.1 - 8 * scale);
        drawn.area.height
    };
    assert_eq!(height(1, 1), height(3, 1), "three rows at the least");
    assert_eq!(height(4, 1) - height(3, 1), 10, "a row is ten units");
    assert_eq!(height(8, 1), height(30, 1), "eight at the most");
    assert_eq!(height(4, 2) - height(3, 2), 20);
    let mut centred = editor("x");
    let drawn = draw_editor(&mut centred, &look(), Anchor::Center, SCREEN, 1);
    assert_eq!(drawn.area.x, (SCREEN.0 - drawn.area.width) / 2);
    assert_eq!(drawn.area.y, (SCREEN.1 - drawn.area.height) / 2);
}

#[test]
fn each_line_has_its_number_the_title_is_above_and_the_footer_below() {
    let mut text = editor("def f():\n    return 1\n");
    let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, 1);
    let (title_x, title_y) = text_at(&drawn, "script");
    let (first_x, first_y) = text_at(&drawn, "def f():");
    let (second_x, second_y) = text_at(&drawn, "    return 1");
    let (_, footer_y) = text_at(&drawn, "Esc closes");
    assert_eq!(first_x, second_x);
    assert_eq!(second_y, first_y + 10);
    assert!(title_y < first_y && footer_y > second_y);
    assert!(title_x < first_x, "the numbers are left of the text");
    for (number, y) in [("1", first_y), ("2", second_y), ("3", first_y + 20)] {
        assert_eq!(text_at(&drawn, number).1, y);
    }
}

#[test]
fn a_row_that_goes_on_has_no_number_and_nothing_is_drawn_wider_than_the_panel() {
    let mut text = editor(&format!("{}\nsecond", "word ".repeat(20)));
    let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, 1);
    let numbers: Vec<String> = texts(&drawn)
        .into_iter()
        .map(|(_, _, text)| text)
        .filter(|text| text.parse::<u32>().is_ok())
        .collect();
    assert_eq!(numbers, ["1", "2"]);
    for (x, y, line) in texts(&drawn) {
        let end = x + 8 * line.chars().count() as i32;
        assert!(end <= drawn.area.x + drawn.area.width, "{line:?}");
        assert!(y >= drawn.area.y && y + 8 <= drawn.area.y + drawn.area.height);
    }
}

#[test]
fn the_cursor_is_a_bar_before_the_letter_it_is_before() {
    let mut text = editor("ab\ncdef");
    text.set_cursor(5, false); // before the `e`
    for scale in [1, 3] {
        let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, scale);
        let (x, y) = text_at(&drawn, "cdef");
        assert_eq!(
            rects(&drawn, CURSOR_COLOR),
            [Rect {
                x: x + 2 * 8 * scale,
                y: y - scale,
                width: scale,
                height: 10 * scale,
            }]
        );
    }
}

#[test]
fn what_is_selected_has_a_ground_of_its_own_over_every_row_of_it() {
    let mut text = editor("abc\n\ndefg");
    text.set_cursor(1, false);
    text.set_cursor(7, true); // from before `b` to after `de`
    let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, 1);
    let (x, y) = text_at(&drawn, "abc");
    let selected = rects(&drawn, SELECTION_COLOR);
    // the end of a selected line is shown as a cell, so that an empty line selected is seen
    let cell = |column: i32, row: i32, columns: i32| Rect {
        x: x + column * 8,
        y: y - 1 + row * 10,
        width: columns * 8,
        height: 10,
    };
    assert_eq!(selected, [cell(1, 0, 3), cell(0, 1, 1), cell(0, 2, 2)]);
}

#[test]
fn only_the_rows_in_view_are_drawn_with_a_bar_that_says_where_they_are_in_the_whole() {
    let mut text = editor(
        &(1..=30)
            .map(|number| format!("line{number}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let bar = |text: &mut TextEditor| {
        let drawn = draw_editor(text, &look(), Anchor::BottomLeft, SCREEN, 1);
        let shown: Vec<String> = texts(&drawn)
            .into_iter()
            .map(|(_, _, line)| line)
            .filter(|line| line.starts_with("line"))
            .collect();
        let bar = rects(&drawn, ui::SCROLL_BAR_COLOR);
        assert_eq!(bar.len(), 1);
        (shown, bar[0], drawn)
    };
    let (shown, at_the_end, _) = bar(&mut text);
    assert_eq!(shown.first().map(String::as_str), Some("line23"));
    assert_eq!(shown.len(), 8);
    text.scroll(-100);
    let (shown, at_the_start, drawn) = bar(&mut text);
    assert_eq!(shown.first().map(String::as_str), Some("line1"));
    assert!(at_the_start.y < at_the_end.y);
    assert!(
        rects(&drawn, CURSOR_COLOR).is_empty(),
        "the cursor is out of view"
    );
    // a text that is all in view has no bar
    let mut short = editor("x");
    let drawn = draw_editor(&mut short, &look(), Anchor::BottomLeft, SCREEN, 1);
    assert!(rects(&drawn, ui::SCROLL_BAR_COLOR).is_empty());
}

#[test]
fn a_press_on_the_text_finds_the_row_and_the_column() {
    let mut text = editor("ab\ncdef\ng");
    let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, 2);
    let (x, y) = text_at(&drawn, "cdef");
    // the left half of a letter is before it, the right half after it
    assert_eq!(drawn.cell_at(x + 2, y + 3), (1, 0));
    assert_eq!(drawn.cell_at(x + 2 * 16 + 7, y), (1, 2));
    assert_eq!(drawn.cell_at(x + 2 * 16 + 9, y), (1, 3));
    // left of the text is its start; above and below the view are the rows before and after
    assert_eq!(drawn.cell_at(0, y), (1, 0));
    assert_eq!(drawn.cell_at(x, y - 20 - 6).0, -1);
    assert!(drawn.cell_at(x, y + 200).0 >= 3);
    assert!(drawn.area.contains(x, y));
    // and the editor puts its cursor there
    let (row, column) = drawn.cell_at(x + 2 * 16, y);
    text.place_cursor(row, column, false);
    assert_eq!(text.position(), (2, 3));
}

#[test]
fn a_narrow_or_low_screen_gets_a_smaller_editor_and_nothing_off_it() {
    for screen in [(320, 240), (160, 90), (40, 20)] {
        let mut text = editor(&"a long line of text to wrap ".repeat(10));
        let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, screen, 1);
        if screen.0 >= 160 {
            assert!(drawn.area.x >= 0 && drawn.area.x + drawn.area.width <= screen.0);
            assert!(drawn.area.y >= 0 && drawn.area.y + drawn.area.height <= screen.1);
        }
        for (_, _, line) in texts(&drawn) {
            assert!(line.chars().count() <= 60, "{line:?}");
        }
    }
}

#[test]
fn other_panels_of_the_same_anchor_stack_above_the_editor() {
    let message = Ui {
        modal: false,
        anchor: Anchor::BottomLeft,
        root: ui::Panel {
            title: None,
            color: Color::BLACK,
            direction: ui::Direction::Column,
            children: vec![ui::Node::Label {
                text: "a reply".to_owned(),
                color: Color::WHITE,
            }],
        },
    };
    let mut elsewhere = message.clone();
    elsewhere.anchor = Anchor::TopLeft;
    let uis = [elsewhere, message];
    let mut text = editor("x");
    let drawn = draw_editor(&mut text, &look(), Anchor::BottomLeft, SCREEN, 1);
    let alone = layout(&uis, SCREEN, 1, None);
    let beside = layout_beside(&uis, SCREEN, 1, None, &[(Anchor::BottomLeft, drawn.area)]);
    let y_of = |laid: &ui::Layout, index: usize| {
        laid.draws
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text { y, .. } => Some(*y),
                _ => None,
            })
            .nth(index)
            .unwrap()
    };
    assert_eq!(
        y_of(&beside, 0),
        y_of(&alone, 0),
        "another corner is as it was"
    );
    assert_eq!(y_of(&beside, 1), y_of(&alone, 1) - drawn.area.height - 4);
}
