//! Drawing a [`TextEditor`]: a panel at a place of the screen with its rows, the numbers of its lines, the selection, the
//! cursor and a bar for where the view is in the whole, with a title above and a footer below. As with the rest of this
//! crate it is rectangles and text at whole pixels, and [`EditorDrawing::cell_at`] says what a press of the mouse is on.

use std::ops::Range;

use crate::editor::{Row, TextEditor};
use crate::layout::{BORDER, BORDER_COLOR, Draw, GAP, GLYPH, MARGIN, PADDING, Rect, slot_of};
use crate::model::{Anchor, Color};

pub const CURSOR_COLOR: [u8; 4] = [255, 230, 90, 255];
pub const SELECTION_COLOR: [u8; 4] = [60, 90, 170, 255];
pub const SCROLL_BAR_COLOR: [u8; 4] = [150, 150, 150, 255];

/// How tall a row is, in units: a letter and a unit above and below it.
const ROW_HEIGHT: i32 = GLYPH + 2;
/// The room of the bar that says where the view is.
const SCROLL_BAR_WIDTH: i32 = 2;
const BACKGROUND_ALPHA: u8 = 235;
const NUMBER_COLOR: Color = Color([130, 130, 145]);
const AROUND_COLOR: Color = Color([185, 185, 200]);

/// How an editor looks.
#[derive(Clone, Copy, Debug)]
pub struct EditorLook<'a> {
    /// A line above the text.
    pub title: Option<&'a str>,
    /// A line below it.
    pub footer: Option<&'a str>,
    pub line_numbers: bool,
    pub background: Color,
    /// The letters of a row; fewer on a screen too narrow for them.
    pub columns: usize,
    /// How many rows are shown whatever the text, and at the most; fewer on a screen too low.
    pub fewest_rows: usize,
    pub most_rows: usize,
    /// Parts of the text in colors of their own, in the order they stand in it; the rest is white. What the parts are
    /// (the words of a programming language, a heading of a book) is for whoever has the editor to say.
    pub colors: &'a [ColoredRange],
}

/// A part of a text, in bytes, and the color of its letters. One that starts or ends inside a letter, or starts before
/// the one before it has ended, is drawn only as far as it can be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColoredRange {
    pub range: Range<usize>,
    pub color: Color,
}

/// The pieces a row (the bytes `row` of `text`) is drawn in, each in one color.
fn pieces_of(text: &str, row: Range<usize>, colors: &[ColoredRange]) -> Vec<(Range<usize>, Color)> {
    let mut pieces = Vec::new();
    let mut at = row.start;
    for colored in colors {
        let from = colored.range.start.max(at);
        let to = colored.range.end.min(row.end);
        if from >= to || !text.is_char_boundary(from) || !text.is_char_boundary(to) {
            continue;
        }
        if from > at {
            pieces.push((at..from, Color::WHITE));
        }
        pieces.push((from..to, colored.color));
        at = to;
    }
    if row.end > at {
        pieces.push((at..row.end, Color::WHITE));
    }
    pieces
}

/// A drawn editor.
#[derive(Clone, Debug)]
pub struct EditorDrawing {
    /// The whole panel.
    pub area: Rect,
    /// What to paint, in order.
    pub draws: Vec<Draw>,
    /// The pixel where the letters of a row start, and where the first row in view does.
    text_left: i32,
    rows_top: i32,
    scale: i32,
}

impl EditorDrawing {
    /// The row (counted from the first in view; negative above it) and the column of the place between letters nearest to
    /// a pixel, for [`TextEditor::place_cursor`].
    pub fn cell_at(&self, x: i32, y: i32) -> (isize, usize) {
        let letter = GLYPH * self.scale;
        let row = (y - self.rows_top).div_euclid(ROW_HEIGHT * self.scale);
        let column = (x - self.text_left + letter / 2).max(0) / letter;
        (row as isize, column as usize)
    }
}

fn letters(text: &str) -> i32 {
    text.chars().count() as i32
}

/// Draws `editor` at `anchor` of a screen of `screen` pixels at `scale`, and tells the editor how wide and tall its view
/// now is.
pub fn draw_editor(
    editor: &mut TextEditor,
    look: &EditorLook<'_>,
    anchor: Anchor,
    screen: (i32, i32),
    scale: i32,
) -> EditorDrawing {
    let scale = scale.max(1);
    let line_count = editor.text().matches('\n').count() + 1;
    let digits = if look.line_numbers {
        (line_count.to_string().len() as i32).max(2)
    } else {
        0
    };
    let gutter = if digits > 0 { digits * GLYPH + GAP } else { 0 };
    let title = if look.title.is_some() { GLYPH + GAP } else { 0 };
    let footer = if look.footer.is_some() {
        GAP + GLYPH
    } else {
        0
    };
    let frame = 2 * (BORDER + PADDING);

    // (a row has one cell more than its letters, for the cursor after the last and a selected end of line)
    let beside_the_letters = frame + gutter + GLYPH + SCROLL_BAR_WIDTH;
    let room = (screen.0 / scale - 2 * MARGIN - beside_the_letters) / GLYPH;
    let columns = (look.columns as i32).min(room).max(1);
    let room = (screen.1 / scale - 2 * MARGIN - frame - title - footer) / ROW_HEIGHT;
    let most = (look.most_rows as i32).min(room).max(1);
    editor.set_view(columns as usize, most as usize);

    let rows = editor.rows();
    let total = rows.len() as i32;
    let shown = total.clamp((look.fewest_rows as i32).min(most), most);

    let width = (beside_the_letters + columns * GLYPH) * scale;
    let height = (frame + title + shown * ROW_HEIGHT + footer) * scale;
    let slot = slot_of(anchor);
    let margin = MARGIN * scale;
    let x = match slot % 3 {
        0 => margin,
        1 => (screen.0 - width) / 2,
        _ => screen.0 - margin - width,
    };
    let y = match slot / 3 {
        0 => margin,
        1 => (screen.1 - height) / 2,
        _ => screen.1 - margin - height,
    };
    let area = Rect {
        x,
        y,
        width,
        height,
    };

    let mut draws = Vec::new();
    let rect = |draws: &mut Vec<Draw>, x, y, width, height, color| {
        draws.push(Draw::Rect {
            area: Rect {
                x,
                y,
                width,
                height,
            },
            color,
        });
    };
    let text = |draws: &mut Vec<Draw>, x, y, text: &str, color| {
        draws.push(Draw::Text {
            x,
            y,
            text: text.to_owned(),
            color,
            scale,
        });
    };
    rect(&mut draws, x, y, width, height, BORDER_COLOR);
    let [red, green, blue] = look.background.0;
    rect(
        &mut draws,
        x + BORDER * scale,
        y + BORDER * scale,
        width - 2 * BORDER * scale,
        height - 2 * BORDER * scale,
        [red, green, blue, BACKGROUND_ALPHA],
    );

    let left = x + (BORDER + PADDING) * scale;
    let top = y + (BORDER + PADDING) * scale;
    let inside = ((width / scale - frame) / GLYPH).max(0) as usize;
    let cut = |line: &str| line.chars().take(inside).collect::<String>();
    if let Some(line) = look.title {
        text(&mut draws, left, top, &cut(line), AROUND_COLOR);
    }
    let rows_top = top + title * scale;
    let text_left = left + gutter * scale;
    let first = editor.first_row();
    let in_view = rows.iter().enumerate().skip(first).take(shown as usize);
    let selection = editor.selection();
    for (index, row) in in_view {
        let row_top = rows_top + (index - first) as i32 * ROW_HEIGHT * scale;
        let Row {
            line,
            start,
            end,
            continued,
        } = *row;
        let line_goes_on = rows.get(index + 1).is_some_and(|next| next.continued);
        if let Some(selection) = &selection {
            let from = selection.start.clamp(start, end);
            let to = selection.end.clamp(start, end);
            let before = letters(&editor.text()[start..from]);
            let mut selected = letters(&editor.text()[from..to]);
            // (the end of a line that is selected is a cell, so that an empty line is seen to be selected)
            if !line_goes_on && selection.start <= end && selection.end > end {
                selected += 1;
            }
            if selected > 0 {
                rect(
                    &mut draws,
                    text_left + before * GLYPH * scale,
                    row_top,
                    selected * GLYPH * scale,
                    ROW_HEIGHT * scale,
                    SELECTION_COLOR,
                );
            }
        }
        if digits > 0 && !continued {
            let number = (line + 1).to_string();
            let indent = (digits - letters(&number)) * GLYPH * scale;
            text(
                &mut draws,
                left + indent,
                row_top + scale,
                &number,
                NUMBER_COLOR,
            );
        }
        for (piece, color) in pieces_of(editor.text(), start..end, look.colors) {
            let column = letters(&editor.text()[start..piece.start]);
            text(
                &mut draws,
                text_left + column * GLYPH * scale,
                row_top + scale,
                &editor.text()[piece],
                color,
            );
        }
    }

    let (cursor_row, cursor_column) = editor.cursor_cell();
    if (first..first + shown as usize).contains(&cursor_row) {
        rect(
            &mut draws,
            text_left + cursor_column as i32 * GLYPH * scale,
            rows_top + (cursor_row - first) as i32 * ROW_HEIGHT * scale,
            scale,
            ROW_HEIGHT * scale,
            CURSOR_COLOR,
        );
    }

    if total > shown {
        let track = shown * ROW_HEIGHT;
        let thumb = (track * shown / total).max(4).min(track);
        let down = (track - thumb) * first as i32 / (total - shown);
        rect(
            &mut draws,
            x + width - (BORDER + PADDING + SCROLL_BAR_WIDTH) * scale,
            rows_top + down * scale,
            SCROLL_BAR_WIDTH * scale,
            thumb * scale,
            SCROLL_BAR_COLOR,
        );
    }

    if let Some(line) = look.footer {
        text(
            &mut draws,
            left,
            rows_top + (shown * ROW_HEIGHT + GAP) * scale,
            &cut(line),
            AROUND_COLOR,
        );
    }

    EditorDrawing {
        area,
        draws,
        text_left,
        rows_top,
        scale,
    }
}
