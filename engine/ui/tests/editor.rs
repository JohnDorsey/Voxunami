//! The text editor: what typing, the cursor keys, selection, undo and wrapping do to a text of several lines.

use proptest::prelude::*;
use ui::{Motion, TextEditor, Writing};

/// An editor holding `marked`, with the cursor where `|` is and, if there is a `^`, a selection from there to the cursor.
fn editor(writing: Writing, marked: &str) -> TextEditor {
    let anchor = marked.find('^');
    let cursor = marked.find('|').expect("a cursor");
    let text = marked.replace(['|', '^'], "");
    let mut editor = TextEditor::new(writing, 10_000);
    editor.set_text(&text);
    let place = |at: usize, other: Option<usize>| at - usize::from(other.is_some_and(|o| o < at));
    if let Some(anchor) = anchor {
        editor.set_cursor(place(anchor, Some(cursor)), false);
        editor.set_cursor(place(cursor, Some(anchor)), true);
    } else {
        editor.set_cursor(cursor, false);
    }
    editor
}

/// The editor's text with `|` at the cursor and `^` at the other end of the selection.
fn shown(editor: &TextEditor) -> String {
    let mut marks = vec![(editor.cursor(), '|')];
    if let Some(selection) = editor.selection() {
        let other = if selection.start == editor.cursor() {
            selection.end
        } else {
            selection.start
        };
        marks.push((other, '^'));
    }
    marks.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut text = editor.text().to_owned();
    for (at, mark) in marks {
        text.insert(at, mark);
    }
    text
}

fn moved(marked: &str, motion: Motion) -> String {
    let mut editor = editor(Writing::Code, marked);
    editor.move_cursor(motion, false);
    shown(&editor)
}

#[test]
fn text_is_typed_where_the_cursor_is_and_the_cursor_says_where_it_is() {
    let mut editor = TextEditor::new(Writing::Code, 100);
    assert!(editor.is_empty());
    assert_eq!(editor.position(), (1, 1));
    assert!(editor.insert("ab"));
    assert!(editor.new_line());
    assert!(editor.insert("cé"));
    assert_eq!(editor.text(), "ab\ncé");
    assert_eq!(
        editor.position(),
        (2, 3),
        "columns count letters, not bytes"
    );
    editor.move_cursor(Motion::Up, false);
    editor.insert("X");
    assert_eq!(shown(&editor), "abX|\ncé");
}

#[test]
fn left_and_right_go_by_letters_and_over_the_ends_of_lines() {
    assert_eq!(moved("a\n|é", Motion::Left), "a|\né");
    assert_eq!(moved("a|\né", Motion::Right), "a\n|é");
    assert_eq!(moved("a\n|é", Motion::Right), "a\né|");
    assert_eq!(moved("|a", Motion::Left), "|a");
    assert_eq!(moved("a|", Motion::Right), "a|");
}

#[test]
fn up_and_down_aim_for_the_column_they_started_from() {
    let mut editor = editor(Writing::Code, "abcde|f\nxy\n123456");
    editor.move_cursor(Motion::Down, false);
    assert_eq!(shown(&editor), "abcdef\nxy|\n123456");
    editor.move_cursor(Motion::Down, false);
    assert_eq!(shown(&editor), "abcdef\nxy\n12345|6");
    editor.move_cursor(Motion::Up, false);
    editor.move_cursor(Motion::Up, false);
    assert_eq!(shown(&editor), "abcde|f\nxy\n123456");
    // anything else forgets the column
    editor.move_cursor(Motion::Down, false);
    editor.move_cursor(Motion::Left, false);
    editor.move_cursor(Motion::Down, false);
    assert_eq!(shown(&editor), "abcdef\nxy\n1|23456");
}

#[test]
fn up_from_the_first_row_goes_to_the_start_and_down_from_the_last_to_the_end() {
    assert_eq!(moved("ab|c\nde", Motion::Up), "|abc\nde");
    assert_eq!(moved("abc\nd|e", Motion::Down), "abc\nde|");
    assert_eq!(moved("|", Motion::Up), "|");
    assert_eq!(moved("a\n|\nb", Motion::Down), "a\n\n|b");
}

#[test]
fn home_and_end_go_to_the_ends_of_the_line_and_with_control_to_the_ends_of_the_text() {
    assert_eq!(moved("ab\ncd|e\nf", Motion::RowStart), "ab\n|cde\nf");
    assert_eq!(moved("ab\nc|de\nf", Motion::RowEnd), "ab\ncde|\nf");
    assert_eq!(moved("ab\ncd|e\nf", Motion::TextStart), "|ab\ncde\nf");
    assert_eq!(moved("ab\ncd|e\nf", Motion::TextEnd), "ab\ncde\nf|");
}

#[test]
fn control_with_left_and_right_goes_by_words_and_stops_at_the_ends_of_lines() {
    assert_eq!(moved("|one_2 + two", Motion::WordRight), "one_2 |+ two");
    assert_eq!(moved("one_2 |+ two", Motion::WordRight), "one_2 + |two");
    assert_eq!(moved("one_2 + |two", Motion::WordRight), "one_2 + two|");
    assert_eq!(moved("one_2 + two|", Motion::WordLeft), "one_2 + |two");
    assert_eq!(moved("one_2 + |two", Motion::WordLeft), "one_2 |+ two");
    assert_eq!(moved("one_2 |+ two", Motion::WordLeft), "|one_2 + two");
    assert_eq!(moved("a|\n  b", Motion::WordRight), "a\n|  b");
    assert_eq!(moved("a\n|  b", Motion::WordLeft), "a|\n  b");
}

#[test]
fn shift_with_a_motion_selects_and_a_plain_motion_gives_the_selection_up() {
    let mut selecting = editor(Writing::Code, "ab|cd\nefgh");
    selecting.move_cursor(Motion::Down, true);
    assert_eq!(shown(&selecting), "ab^cd\nef|gh");
    assert_eq!(selecting.selected_text(), Some("cd\nef"));
    selecting.move_cursor(Motion::Left, true);
    assert_eq!(shown(&selecting), "ab^cd\ne|fgh");
    // a plain left goes to where the selection starts, a plain right to where it ends
    selecting.move_cursor(Motion::Left, false);
    assert_eq!(shown(&selecting), "ab|cd\nefgh");
    assert_eq!(selecting.selection(), None);
    let mut other = editor(Writing::Code, "ab|cd^e");
    other.move_cursor(Motion::Right, false);
    assert_eq!(shown(&other), "abcd|e");
}

#[test]
fn what_is_selected_is_replaced_by_typing_and_removed_by_backspace_and_delete() {
    let mut typed = editor(Writing::Code, "a^bc\nde|f");
    typed.insert("X");
    assert_eq!(shown(&typed), "aX|f");
    for delete in [TextEditor::backspace, TextEditor::delete] {
        let mut removed = editor(Writing::Code, "a|bc\nde^f");
        delete(&mut removed);
        assert_eq!(shown(&removed), "a|f");
    }
}

#[test]
fn backspace_and_delete_take_a_letter_or_with_control_a_word() {
    let mut text = editor(Writing::Prose, "one two|\nthree four");
    text.backspace();
    assert_eq!(shown(&text), "one tw|\nthree four");
    text.delete();
    assert_eq!(shown(&text), "one tw|three four");
    text.delete_word();
    assert_eq!(shown(&text), "one tw|four");
    text.backspace_word();
    assert_eq!(shown(&text), "one |four");
    let mut start = editor(Writing::Prose, "|a");
    start.backspace();
    start.backspace_word();
    assert_eq!(shown(&start), "|a");
    let mut end = editor(Writing::Prose, "a|");
    end.delete();
    end.delete_word();
    assert_eq!(shown(&end), "a|");
}

#[test]
fn select_all_cut_and_paste() {
    let mut text = editor(Writing::Code, "one\ntw|o");
    assert_eq!(text.cut(), None, "nothing is selected");
    text.select_all();
    assert_eq!(text.selected_text(), Some("one\ntwo"));
    assert_eq!(text.cut().as_deref(), Some("one\ntwo"));
    assert!(text.is_empty());
    assert!(text.paste("a\r\n\tb\rc\u{8}\u{1b}d"));
    assert_eq!(
        text.text(),
        "a\n    b\ncd",
        "line ends are made one kind, a tab is four spaces, other control characters are dropped"
    );
}

#[test]
fn a_text_never_grows_past_its_limit_and_what_does_not_fit_is_refused_whole() {
    let mut text = TextEditor::new(Writing::Code, 8);
    assert!(text.paste("abcdef"));
    assert!(!text.paste("ghi"), "all of it or none of it");
    assert_eq!(text.text(), "abcdef");
    assert!(text.insert("gh"));
    assert!(!text.insert("i"));
    assert!(!text.new_line());
    assert!(!text.tab());
    assert_eq!(text.text(), "abcdefgh");
    // what is selected makes room, and is kept if the new text still does not fit
    text.select_all();
    assert!(!text.paste("123456789"));
    assert_eq!(text.selected_text(), Some("abcdefgh"));
    assert!(!text.paste("1234567é"), "nine bytes");
    assert!(text.paste("123456é"));
    assert_eq!(text.text(), "123456é");
    assert_eq!(text.maximum_bytes(), 8);
}

#[test]
fn a_new_line_of_code_keeps_the_indentation_and_goes_in_after_a_colon() {
    let broken = |marked: &str| {
        let mut text = editor(Writing::Code, marked);
        text.new_line();
        shown(&text)
    };
    assert_eq!(broken("x = 1|"), "x = 1\n|");
    assert_eq!(broken("def f():|"), "def f():\n    |");
    assert_eq!(broken("    if x:|"), "    if x:\n        |");
    assert_eq!(broken("    y = 2|"), "    y = 2\n    |");
    // a comment is not looked at, and a `#` in a text is no comment
    assert_eq!(broken("if x:  # why|"), "if x:  # why\n    |");
    assert_eq!(broken("x = 1  # note:|"), "x = 1  # note:\n|");
    assert_eq!(broken("if x == '#':|"), "if x == '#':\n    |");
    // in the middle of a line, what comes after the cursor goes down with the indentation
    assert_eq!(broken("    ab|cd"), "    ab\n    |cd");
    assert_eq!(broken("  |  ab"), "  \n  |  ab");
    let mut prose = editor(Writing::Prose, "  Dear all:|");
    prose.new_line();
    assert_eq!(shown(&prose), "  Dear all:\n|", "prose is not indented");
}

#[test]
fn tab_goes_to_the_next_stop_and_moves_the_selected_lines_in_and_out() {
    let mut text = editor(Writing::Code, "ab|");
    text.tab();
    assert_eq!(shown(&text), "ab  |");
    text.tab();
    assert_eq!(shown(&text), "ab      |");
    let mut block = editor(Writing::Code, "a^b\n  c\n\nd|e\nf");
    block.tab();
    assert_eq!(
        block.text(),
        "    ab\n      c\n\n    de\nf",
        "an empty line is left empty"
    );
    assert_eq!(block.selected_text(), Some("b\n      c\n\n    d"));
    block.back_tab();
    assert_eq!(block.text(), "ab\n  c\n\nde\nf");
    block.back_tab();
    assert_eq!(block.text(), "ab\nc\n\nde\nf");
    let mut one = editor(Writing::Code, "      x|");
    one.back_tab();
    assert_eq!(shown(&one), "  x|");
    // a selection that ends at the start of a line does not take that line along
    let mut lines = editor(Writing::Code, "^a\n|b");
    lines.tab();
    assert_eq!(lines.text(), "    a\nb");
}

#[test]
fn backspace_in_the_indentation_of_code_takes_it_back_one_stop() {
    let mut text = editor(Writing::Code, "      |x");
    text.backspace();
    assert_eq!(shown(&text), "    |x");
    text.backspace();
    assert_eq!(shown(&text), "|x");
    let mut after = editor(Writing::Code, "a    |");
    after.backspace();
    assert_eq!(shown(&after), "a   |", "only in the indentation");
    let mut prose = editor(Writing::Prose, "    |x");
    prose.backspace();
    assert_eq!(shown(&prose), "   |x");
}

#[test]
fn undo_takes_back_words_typed_and_whole_pastes_and_redo_puts_them_again() {
    let mut text = TextEditor::new(Writing::Code, 100);
    for letter in "one two".chars() {
        text.insert(&letter.to_string());
    }
    assert!(text.undo());
    assert_eq!(shown(&text), "one|", "a word and the space before it");
    assert!(text.undo());
    assert_eq!(shown(&text), "|");
    assert!(!text.undo());
    assert!(text.redo());
    assert!(text.redo());
    assert_eq!(shown(&text), "one two|");
    assert!(!text.redo());
    text.paste(" and\nmore");
    text.undo();
    assert_eq!(shown(&text), "one two|");
    // moving the cursor ends a step, and a new change forgets what could be redone
    text.move_cursor(Motion::Left, false);
    text.insert("X");
    assert!(!text.redo());
    text.undo();
    assert_eq!(shown(&text), "one tw|o");
    // what was selected comes back selected
    let mut replaced = editor(Writing::Code, "a^bc|d");
    replaced.insert("X");
    replaced.undo();
    assert_eq!(shown(&replaced), "a^bc|d");
    // a run of backspaces is one step
    let mut erased = editor(Writing::Code, "abc|");
    erased.backspace();
    erased.backspace();
    erased.undo();
    assert_eq!(shown(&erased), "abc|");
}

#[test]
fn a_text_that_is_set_starts_with_nothing_to_undo() {
    let mut text = TextEditor::new(Writing::Prose, 100);
    text.insert("abc");
    text.set_text("def\r\n");
    assert_eq!(shown(&text), "def\n|");
    assert!(!text.undo());
}

// === wrapping and the view ===

/// The rows of the editor as the texts shown, `+` before one that goes on from the row above.
fn rows(editor: &TextEditor) -> Vec<String> {
    editor
        .rows()
        .iter()
        .map(|row| {
            let on = if row.continued { "+" } else { "" };
            format!("{on}{}", &editor.text()[row.start..row.end])
        })
        .collect()
}

#[test]
fn a_line_wider_than_the_view_goes_on_in_further_rows_that_lose_nothing() {
    let mut text = TextEditor::new(Writing::Code, 1000);
    text.set_view(8, 20);
    text.set_text("one two three\nabcdefghijkl\n\n    abcdefgh\nxy");
    assert_eq!(
        rows(&text),
        [
            "one two ", "+three", "abcdefgh", "+ijkl", "", "    abcd", "+efgh", "xy",
        ],
        "broken after a space where there is one (not one of the indentation), else inside the word"
    );
    let lines: Vec<usize> = text.rows().iter().map(|row| row.line).collect();
    assert_eq!(lines, [0, 0, 1, 1, 2, 3, 3, 4]);
}

#[test]
fn the_cursor_goes_up_and_down_through_the_rows_of_a_wrapped_line() {
    let mut text = TextEditor::new(Writing::Code, 1000);
    text.set_view(8, 20);
    text.set_text("one two three\nx");
    text.set_cursor(2, false);
    assert_eq!(text.cursor_cell(), (0, 2));
    text.move_cursor(Motion::Down, false);
    assert_eq!(shown(&text), "one two th|ree\nx");
    assert_eq!(text.cursor_cell(), (1, 2));
    // where one row ends the next begins: the cursor there is at the start of the next
    text.set_cursor(8, false);
    assert_eq!(text.cursor_cell(), (1, 0));
    text.set_cursor(0, false);
    text.move_cursor(Motion::RowEnd, false);
    assert_eq!(
        text.cursor_cell(),
        (0, 7),
        "End of a row that goes on stays on it"
    );
    text.move_cursor(Motion::RowStart, false);
    assert_eq!(text.cursor_cell(), (0, 0));
    text.set_cursor(10, false);
    text.move_cursor(Motion::RowEnd, false);
    assert_eq!(shown(&text), "one two three|\nx");
}

fn numbered(count: usize) -> String {
    (1..=count)
        .map(|number| number.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_view_follows_the_cursor_and_can_be_scrolled_away_from_it() {
    let mut text = TextEditor::new(Writing::Code, 1000);
    text.set_view(20, 4);
    text.set_text(&numbered(10));
    assert_eq!(text.first_row(), 6, "the cursor is at the end");
    text.move_cursor(Motion::TextStart, false);
    assert_eq!(text.first_row(), 0);
    for _ in 0..5 {
        text.move_cursor(Motion::Down, false);
    }
    assert_eq!((text.first_row(), text.cursor_cell()), (2, (5, 0)));
    // the wheel moves what is seen and leaves the cursor
    text.scroll(100);
    assert_eq!((text.first_row(), text.cursor_cell()), (6, (5, 0)));
    text.scroll(-100);
    assert_eq!(text.first_row(), 0);
    text.scroll(6);
    // saying the size of the view again does not undo a scroll
    text.set_view(20, 4);
    assert_eq!(text.first_row(), 6);
    // typing comes back to the cursor
    text.insert("x");
    assert_eq!(text.first_row(), 5);
}

#[test]
fn page_up_and_page_down_go_by_the_rows_of_the_view() {
    let mut text = TextEditor::new(Writing::Code, 1000);
    text.set_view(20, 4);
    text.set_text(&numbered(10));
    text.move_cursor(Motion::TextStart, false);
    text.move_cursor(Motion::PageDown, false);
    assert_eq!(text.position(), (5, 1));
    text.move_cursor(Motion::PageDown, false);
    text.move_cursor(Motion::PageDown, false);
    assert_eq!(text.position(), (10, 1));
    text.move_cursor(Motion::PageUp, false);
    assert_eq!(text.position(), (6, 1));
}

#[test]
fn a_press_of_the_mouse_puts_the_cursor_on_the_letter_there_or_the_nearest_to_it() {
    let mut text = TextEditor::new(Writing::Code, 1000);
    text.set_view(20, 3);
    text.set_text("ab\ncdef\ng\nh\ni");
    text.move_cursor(Motion::TextStart, false);
    text.place_cursor(1, 2, false);
    assert_eq!(shown(&text), "ab\ncd|ef\ng\nh\ni");
    text.place_cursor(0, 99, true);
    assert_eq!(shown(&text), "ab|\ncd^ef\ng\nh\ni");
    // a row past the last one is the last one
    text.scroll(2);
    text.place_cursor(7, 0, false);
    assert_eq!(shown(&text), "ab\ncdef\ng\nh\n|i");
    // a drag above or below the view goes a row further, and the view goes with it
    text.place_cursor(-1, 0, false);
    assert_eq!((text.position().0, text.first_row()), (2, 1));
    text.place_cursor(3, 0, false);
    assert_eq!((text.position().0, text.first_row()), (5, 2));
}

// === whatever is done ===

#[derive(Clone, Debug)]
enum Action {
    Insert(String),
    Paste(String),
    NewLine,
    Tab,
    BackTab,
    Backspace(bool),
    Delete(bool),
    Move(Motion, bool),
    Place(isize, usize, bool),
    Scroll(isize),
    SelectAll,
    Cut,
    Undo,
    Redo,
    View(usize, usize),
}

fn action() -> impl Strategy<Value = Action> {
    let motion = prop_oneof![
        Just(Motion::Left),
        Just(Motion::Right),
        Just(Motion::Up),
        Just(Motion::Down),
        Just(Motion::WordLeft),
        Just(Motion::WordRight),
        Just(Motion::RowStart),
        Just(Motion::RowEnd),
        Just(Motion::TextStart),
        Just(Motion::TextEnd),
        Just(Motion::PageUp),
        Just(Motion::PageDown),
    ];
    prop_oneof![
        4 => "[a-zé :#'(]{1,3}".prop_map(Action::Insert),
        1 => "[a-z \n\r\té]{0,30}".prop_map(Action::Paste),
        2 => Just(Action::NewLine),
        1 => Just(Action::Tab),
        1 => Just(Action::BackTab),
        1 => any::<bool>().prop_map(Action::Backspace),
        1 => any::<bool>().prop_map(Action::Delete),
        6 => (motion, any::<bool>()).prop_map(|(motion, extend)| Action::Move(motion, extend)),
        1 => (-3isize..12, 0usize..30, any::<bool>()).prop_map(|(r, c, e)| Action::Place(r, c, e)),
        1 => (-9isize..9).prop_map(Action::Scroll),
        1 => Just(Action::SelectAll),
        1 => Just(Action::Cut),
        1 => Just(Action::Undo),
        1 => Just(Action::Redo),
        1 => (1usize..20, 1usize..8).prop_map(|(c, r)| Action::View(c, r)),
    ]
}

fn act(editor: &mut TextEditor, action: Action) {
    match action {
        Action::Insert(text) => {
            editor.insert(&text);
        }
        Action::Paste(text) => {
            editor.paste(&text);
        }
        Action::NewLine => {
            editor.new_line();
        }
        Action::Tab => {
            editor.tab();
        }
        Action::BackTab => {
            editor.back_tab();
        }
        Action::Backspace(false) => editor.backspace(),
        Action::Backspace(true) => editor.backspace_word(),
        Action::Delete(false) => editor.delete(),
        Action::Delete(true) => editor.delete_word(),
        Action::Move(motion, extend) => editor.move_cursor(motion, extend),
        Action::Place(row, column, extend) => editor.place_cursor(row, column, extend),
        Action::Scroll(rows) => editor.scroll(rows),
        Action::SelectAll => editor.select_all(),
        Action::Cut => {
            editor.cut();
        }
        Action::Undo => {
            editor.undo();
        }
        Action::Redo => {
            editor.redo();
        }
        Action::View(columns, rows) => editor.set_view(columns, rows),
    }
}

proptest! {
    /// Whatever is done: the cursor and the selection are between letters, the text is within its limit, the rows hold the
    /// whole text and none is wider than the view, and undoing everything gives back what was there at first.
    #[test]
    fn whatever_is_done_the_editor_stays_whole(
        start in "[a-z \né]{0,60}",
        columns in 1usize..16,
        actions in proptest::collection::vec(action(), 0..60),
    ) {
        let mut editor = TextEditor::new(Writing::Code, 90);
        editor.set_view(columns, 4);
        editor.set_text(&start);
        let first = editor.text().to_owned();
        let mut width = columns;
        for action in actions {
            if let Action::View(columns, _) = &action {
                width = *columns;
            }
            act(&mut editor, action);
            let text = editor.text();
            prop_assert!(text.len() <= 90);
            prop_assert!(text.is_char_boundary(editor.cursor()));
            if let Some(selection) = editor.selection() {
                prop_assert!(selection.start < selection.end);
                prop_assert!(text.get(selection).is_some());
            }
            let rows = editor.rows();
            let mut joined = String::new();
            for (index, row) in rows.iter().enumerate() {
                if index > 0 && !row.continued {
                    joined.push('\n');
                }
                prop_assert!(text[row.start..row.end].chars().count() <= width);
                joined.push_str(&text[row.start..row.end]);
            }
            prop_assert_eq!(&joined, text);
            let (row, column) = editor.cursor_cell();
            prop_assert!(row < rows.len());
            prop_assert!(column <= width);
            prop_assert!(editor.first_row() < rows.len());
        }
        while editor.undo() {}
        prop_assert_eq!(editor.text(), first);
    }
}
