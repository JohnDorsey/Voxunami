//! A text of several lines being written: where the cursor is, what is selected, what the editing keys do to it, what can
//! be undone, and how its lines go on into rows when they are wider than the view. It holds no keys, pixels or clipboard:
//! whoever has it turns a key press into a call ([`TextEditor::move_cursor`], [`TextEditor::insert`] and the like), takes
//! what [`TextEditor::cut`] and [`TextEditor::selected_text`] give to the clipboard, and draws it with
//! [`crate::draw_editor`]. The script box of the chat is one user; books, notes and files are meant to be others.
//!
//! Places in the text are byte offsets between letters. Columns count letters, and every letter is as wide as every other.

use std::ops::Range;

/// What is being written, which decides what Enter, Tab and Backspace do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writing {
    /// A new line starts at the left.
    Prose,
    /// A new line keeps the indentation of the one before, one stop further after a `:`, and Backspace in the indentation
    /// takes back a stop.
    Code,
}

/// How far apart the stops of the indentation are, in columns.
pub const TAB_WIDTH: usize = 4;

/// How many steps can be undone.
const MAXIMUM_UNDO_STEPS: usize = 1000;

/// Somewhere the cursor can be moved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    /// The start of the row, which is the line unless it is wider than the view.
    RowStart,
    RowEnd,
    TextStart,
    TextEnd,
    PageUp,
    PageDown,
}

/// One row as it is shown: a line of the text, or a piece of a line that is wider than the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The line it is of, counted from 0.
    pub line: usize,
    /// The bytes of the text it holds (never the end of the line).
    pub start: usize,
    pub end: usize,
    /// Whether it goes on from the row above.
    pub continued: bool,
}

/// Which changes can be taken back together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Typed,
    Erased,
    Other,
}

/// One step that can be undone: `removed` at `at` was replaced by `inserted`.
#[derive(Clone, Debug)]
struct Change {
    at: usize,
    removed: String,
    inserted: String,
    /// The other end of the selection and the cursor, before and after.
    before: (usize, usize),
    after: (usize, usize),
    kind: Kind,
}

#[derive(Clone, Debug)]
pub struct TextEditor {
    writing: Writing,
    maximum_bytes: usize,
    text: String,
    cursor: usize,
    /// The other end of the selection; the cursor itself when nothing is selected.
    anchor: usize,
    /// The column that moving up and down aims for, from the first of a run of such moves.
    goal: Option<usize>,
    columns: usize,
    view_rows: usize,
    first_row: usize,
    done: Vec<Change>,
    undone: Vec<Change>,
    /// Whether the next change may become one step with the last.
    joinable: bool,
}

/// What a text is made of before it goes in: one kind of line end, no tabs, no other control characters.
fn cleaned(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\r' => {
                letters.next_if_eq(&'\n');
                cleaned.push('\n');
            }
            '\n' => cleaned.push('\n'),
            '\t' => cleaned.extend(std::iter::repeat_n(' ', TAB_WIDTH)),
            letter if letter.is_control() => {}
            letter => cleaned.push(letter),
        }
    }
    cleaned
}

/// Whether a line of code, up to its comment, ends with a `:`.
fn ends_with_a_colon(line: &str) -> bool {
    let mut last = None;
    let mut quote = None;
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) if letter == '\\' => {
                letters.next();
            }
            Some(_) => {}
            None if letter == '#' => break,
            None if letter == '\'' || letter == '"' => quote = Some(letter),
            None => {}
        }
        if !letter.is_whitespace() {
            last = Some(letter);
        }
    }
    last == Some(':')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    LineEnd,
    Blank,
    Word,
    Mark,
}

fn class(letter: char) -> Class {
    match letter {
        '\n' => Class::LineEnd,
        letter if letter.is_whitespace() => Class::Blank,
        letter if letter.is_alphanumeric() || letter == '_' => Class::Word,
        _ => Class::Mark,
    }
}

/// How many bytes of `line` go in its first row.
fn first_row_of(line: &str, columns: usize) -> usize {
    let Some((limit, _)) = line.char_indices().nth(columns) else {
        return line.len();
    };
    let head = &line[..limit];
    // after the last space that fits, but never between the spaces of the indentation
    match (head.find(|letter| letter != ' '), head.rfind(' ')) {
        (Some(word), Some(space)) if space > word => space + 1,
        _ => limit,
    }
}

impl TextEditor {
    /// An empty text that may grow to `maximum_bytes`.
    pub fn new(writing: Writing, maximum_bytes: usize) -> Self {
        Self {
            writing,
            maximum_bytes,
            text: String::new(),
            cursor: 0,
            anchor: 0,
            goal: None,
            columns: 80,
            view_rows: 10,
            first_row: 0,
            done: Vec::new(),
            undone: Vec::new(),
            joinable: false,
        }
    }

    /// Starts over with `text` (as much of it as fits), the cursor at its end and nothing to undo.
    pub fn set_text(&mut self, text: &str) {
        let mut text = cleaned(text);
        let mut end = text.len().min(self.maximum_bytes);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        self.text = text;
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.goal = None;
        self.first_row = 0;
        self.done.clear();
        self.undone.clear();
        self.joinable = false;
        self.follow_cursor();
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn maximum_bytes(&self) -> usize {
        self.maximum_bytes
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The line and the column of the cursor, both counted from 1.
    pub fn position(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor];
        let line_start = before.rfind('\n').map_or(0, |end| end + 1);
        (
            before.matches('\n').count() + 1,
            before[line_start..].chars().count() + 1,
        )
    }

    pub fn selection(&self) -> Option<Range<usize>> {
        (self.anchor != self.cursor)
            .then(|| self.anchor.min(self.cursor)..self.anchor.max(self.cursor))
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|selection| &self.text[selection])
    }

    /// What typing and deleting replace: the selection, or the place of the cursor.
    fn selected_or_here(&self) -> Range<usize> {
        self.selection().unwrap_or(self.cursor..self.cursor)
    }

    // === changing the text ===

    /// Replaces `range` with `new` as one step (or part of the last), unless the text would grow past its limit. The
    /// cursor goes after what was put in, or where `after` says.
    fn replace(
        &mut self,
        range: Range<usize>,
        new: &str,
        kind: Kind,
        after: Option<(usize, usize)>,
    ) -> bool {
        if self.text.len() - range.len() + new.len() > self.maximum_bytes {
            return false;
        }
        if range.is_empty() && new.is_empty() {
            return true;
        }
        let at = range.start;
        let removed = self.text[range.clone()].to_owned();
        let before = (self.anchor, self.cursor);
        let after = after.unwrap_or((at + new.len(), at + new.len()));
        self.text.replace_range(range, new);
        if !self.join(at, &removed, new, kind, after) {
            self.done.push(Change {
                at,
                removed,
                inserted: new.to_owned(),
                before,
                after,
                kind,
            });
            if self.done.len() > MAXIMUM_UNDO_STEPS {
                self.done.remove(0);
            }
        }
        self.undone.clear();
        self.joinable = true;
        (self.anchor, self.cursor) = after;
        self.goal = None;
        self.follow_cursor();
        true
    }

    /// Makes a change part of the last step, where they belong together: letters typed one after another (a new word is
    /// a new step), and letters erased one after another.
    fn join(
        &mut self,
        at: usize,
        removed: &str,
        inserted: &str,
        kind: Kind,
        after: (usize, usize),
    ) -> bool {
        let Some(last) = self.done.last_mut() else {
            return false;
        };
        if !self.joinable || last.kind != kind {
            return false;
        }
        match kind {
            Kind::Typed => {
                let new_word = inserted.starts_with(' ') && !last.inserted.ends_with(' ');
                if !removed.is_empty() || last.at + last.inserted.len() != at || new_word {
                    return false;
                }
                last.inserted.push_str(inserted);
            }
            Kind::Erased => {
                if at + removed.len() == last.at {
                    last.removed.insert_str(0, removed);
                    last.at = at;
                } else if at == last.at {
                    last.removed.push_str(removed);
                } else {
                    return false;
                }
            }
            Kind::Other => return false,
        }
        last.after = after;
        true
    }

    /// Types `text` where the cursor is, in place of what is selected. False if it does not fit, and then nothing
    /// changes.
    pub fn insert(&mut self, text: &str) -> bool {
        let text = cleaned(text);
        if text.is_empty() {
            return true;
        }
        let kind = if text.chars().count() == 1 && text != "\n" {
            Kind::Typed
        } else {
            Kind::Other
        };
        self.replace(self.selected_or_here(), &text, kind, None)
    }

    /// As [`TextEditor::insert`], for text that comes all at once: it is a step of its own.
    pub fn paste(&mut self, text: &str) -> bool {
        let text = cleaned(text);
        if text.is_empty() {
            return true;
        }
        self.replace(self.selected_or_here(), &text, Kind::Other, None)
    }

    /// Enter: ends the line where the cursor is. False if there is no room.
    pub fn new_line(&mut self) -> bool {
        let range = self.selected_or_here();
        let mut new = "\n".to_owned();
        if self.writing == Writing::Code {
            let line = &self.text[self.line_start(range.start)..range.start];
            let mut indentation = line.len() - line.trim_start_matches(' ').len();
            if ends_with_a_colon(line) {
                indentation += TAB_WIDTH;
            }
            new.extend(std::iter::repeat_n(' ', indentation));
        }
        self.replace(range, &new, Kind::Other, None)
    }

    /// Tab: spaces up to the next stop; with a selection over several lines, those lines one stop further in.
    pub fn tab(&mut self) -> bool {
        if self
            .selected_text()
            .is_some_and(|selected| selected.contains('\n'))
        {
            return self.shift_lines(|line| {
                if line.is_empty() {
                    0
                } else {
                    TAB_WIDTH as isize
                }
            });
        }
        let range = self.selected_or_here();
        let column = self.text[self.line_start(range.start)..range.start]
            .chars()
            .count();
        let spaces = " ".repeat(TAB_WIDTH - column % TAB_WIDTH);
        self.replace(range, &spaces, Kind::Other, None)
    }

    /// Shift and Tab: the line of the cursor, or the lines selected, one stop less far in.
    pub fn back_tab(&mut self) -> bool {
        self.shift_lines(|line| {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            -(spaces.min(TAB_WIDTH) as isize)
        })
    }

    /// Moves each line of the selection (or of the cursor) by as many spaces as `by` says: put in front, or (negative)
    /// taken from the front.
    fn shift_lines(&mut self, by: impl Fn(&str) -> isize) -> bool {
        let selected = self.selected_or_here();
        let start = self.line_start(selected.start);
        // (a selection that ends at the start of a line does not take that line along)
        let last = if !selected.is_empty() && self.text[..selected.end].ends_with('\n') {
            selected.end - 1
        } else {
            selected.end
        };
        let end = self.text[last..]
            .find('\n')
            .map_or(self.text.len(), |length| last + length);
        let mut shifted = String::new();
        // (where each old line began, where it begins now, and by how much it moved)
        let mut lines = Vec::new();
        let mut old_start = start;
        for (index, line) in self.text[start..end].split('\n').enumerate() {
            if index > 0 {
                shifted.push('\n');
            }
            let moved = by(line);
            lines.push((old_start, start + shifted.len(), moved));
            if moved < 0 {
                shifted.push_str(&line[moved.unsigned_abs()..]);
            } else {
                shifted.extend(std::iter::repeat_n(' ', moved.unsigned_abs()));
                shifted.push_str(line);
            }
            old_start += line.len() + 1;
        }
        if shifted == self.text[start..end] {
            return true;
        }
        let longer = shifted.len() as isize - (end - start) as isize;
        let place = |at: usize| -> usize {
            if at > end {
                return at.saturating_add_signed(longer);
            }
            let &(old, new, moved) = lines
                .iter()
                .rev()
                .find(|(old, _, _)| *old <= at)
                .expect("a place in the block is in one of its lines");
            // (a place at the start of a line stays there)
            let column = at - old;
            if column == 0 {
                new
            } else {
                new + column.saturating_add_signed(moved)
            }
        };
        let after = (place(self.anchor), place(self.cursor));
        self.replace(start..end, &shifted, Kind::Other, Some(after))
    }

    fn erase(&mut self, range: Range<usize>) {
        // (taking away never runs into the limit)
        self.replace(range, "", Kind::Erased, None);
    }

    pub fn backspace(&mut self) {
        if let Some(selection) = self.selection() {
            return self.erase(selection);
        }
        let line = &self.text[self.line_start(self.cursor)..self.cursor];
        let length = if self.writing == Writing::Code
            && !line.is_empty()
            && line.bytes().all(|byte| byte == b' ')
        {
            (line.len() - 1) % TAB_WIDTH + 1
        } else {
            self.text[..self.cursor]
                .chars()
                .next_back()
                .map_or(0, char::len_utf8)
        };
        self.erase(self.cursor - length..self.cursor);
    }

    pub fn delete(&mut self) {
        if let Some(selection) = self.selection() {
            return self.erase(selection);
        }
        let length = self.text[self.cursor..]
            .chars()
            .next()
            .map_or(0, char::len_utf8);
        self.erase(self.cursor..self.cursor + length);
    }

    pub fn backspace_word(&mut self) {
        let range = self
            .selection()
            .unwrap_or_else(|| self.word_left(self.cursor)..self.cursor);
        self.erase(range);
    }

    pub fn delete_word(&mut self) {
        let range = self
            .selection()
            .unwrap_or_else(|| self.cursor..self.word_right(self.cursor));
        self.erase(range);
    }

    /// Takes the selection out and returns it, if there is one.
    pub fn cut(&mut self) -> Option<String> {
        let selection = self.selection()?;
        let cut = self.text[selection.clone()].to_owned();
        self.joinable = false;
        self.erase(selection);
        self.joinable = false;
        Some(cut)
    }

    /// Takes back the last step. False if there is none.
    pub fn undo(&mut self) -> bool {
        let Some(change) = self.done.pop() else {
            return false;
        };
        self.text.replace_range(
            change.at..change.at + change.inserted.len(),
            &change.removed,
        );
        (self.anchor, self.cursor) = change.before;
        self.undone.push(change);
        self.joinable = false;
        self.goal = None;
        self.follow_cursor();
        true
    }

    /// Does again the last step undone. False if there is none.
    pub fn redo(&mut self) -> bool {
        let Some(change) = self.undone.pop() else {
            return false;
        };
        self.text.replace_range(
            change.at..change.at + change.removed.len(),
            &change.inserted,
        );
        (self.anchor, self.cursor) = change.after;
        self.done.push(change);
        self.joinable = false;
        self.goal = None;
        self.follow_cursor();
        true
    }

    // === moving about ===

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |end| end + 1)
    }

    fn word_left(&self, at: usize) -> usize {
        let mut before = self.text[..at].char_indices().rev().peekable();
        if before.peek().is_some_and(|(_, letter)| *letter == '\n') {
            return at - 1;
        }
        let mut place = at;
        while let Some((index, _)) = before.next_if(|(_, letter)| class(*letter) == Class::Blank) {
            place = index;
        }
        if let Some(&(_, letter)) = before.peek()
            && class(letter) != Class::LineEnd
        {
            let word = class(letter);
            while let Some((index, _)) = before.next_if(|(_, letter)| class(*letter) == word) {
                place = index;
            }
        }
        place
    }

    fn word_right(&self, at: usize) -> usize {
        let mut after = self.text[at..].chars().peekable();
        let Some(&first) = after.peek() else {
            return at;
        };
        if first == '\n' {
            return at + 1;
        }
        let mut place = at;
        if class(first) != Class::Blank {
            while let Some(letter) = after.next_if(|letter| class(*letter) == class(first)) {
                place += letter.len_utf8();
            }
        }
        while let Some(letter) = after.next_if(|letter| class(*letter) == Class::Blank) {
            place += letter.len_utf8();
        }
        place
    }

    /// Puts the cursor at the byte `at` (or the letter boundary before it), keeping the other end of the selection if
    /// `extend` says so.
    pub fn set_cursor(&mut self, at: usize, extend: bool) {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.cursor = at;
        if !extend {
            self.anchor = at;
        }
        self.goal = None;
        self.joinable = false;
        self.follow_cursor();
    }

    /// A cursor key, with Shift if `extend`.
    pub fn move_cursor(&mut self, motion: Motion, extend: bool) {
        if !extend && let Some(selection) = self.selection() {
            match motion {
                Motion::Left => return self.set_cursor(selection.start, false),
                Motion::Right => return self.set_cursor(selection.end, false),
                _ => {}
            }
        }
        let page = self.view_rows as isize;
        let at = match motion {
            Motion::Left => {
                self.cursor
                    - self.text[..self.cursor]
                        .chars()
                        .next_back()
                        .map_or(0, char::len_utf8)
            }
            Motion::Right => {
                self.cursor
                    + self.text[self.cursor..]
                        .chars()
                        .next()
                        .map_or(0, char::len_utf8)
            }
            Motion::WordLeft => self.word_left(self.cursor),
            Motion::WordRight => self.word_right(self.cursor),
            Motion::TextStart => 0,
            Motion::TextEnd => self.text.len(),
            Motion::RowStart | Motion::RowEnd => {
                let rows = self.rows();
                let (row, _) = self.cell_in(&rows);
                let column = if motion == Motion::RowStart {
                    0
                } else {
                    usize::MAX
                };
                self.place_in(&rows, row, column)
            }
            Motion::Up => return self.move_by_rows(-1, extend),
            Motion::Down => return self.move_by_rows(1, extend),
            Motion::PageUp => return self.move_by_rows(-page, extend),
            Motion::PageDown => return self.move_by_rows(page, extend),
        };
        self.set_cursor(at, extend);
    }

    fn move_by_rows(&mut self, by: isize, extend: bool) {
        let rows = self.rows();
        let (row, column) = self.cell_in(&rows);
        let goal = self.goal.unwrap_or(column);
        let last = rows.len() - 1;
        // (from the first row up is the start of the text, from the last down its end)
        let at = if by < 0 && row == 0 {
            0
        } else if by > 0 && row == last {
            self.text.len()
        } else {
            self.place_in(&rows, row.saturating_add_signed(by).min(last), goal)
        };
        self.set_cursor(at, extend);
        self.goal = Some(goal);
    }

    /// A press of the mouse, or a drag with `extend`: at a row counted from the first one in view (negative above it) and
    /// a column. The nearest letter there is takes the cursor.
    pub fn place_cursor(&mut self, row_in_view: isize, column: usize, extend: bool) {
        let rows = self.rows();
        let row = self
            .first_row
            .saturating_add_signed(row_in_view)
            .min(rows.len() - 1);
        let at = self.place_in(&rows, row, column);
        self.set_cursor(at, extend);
    }

    // === the view ===

    /// The rows the whole text makes at the width of the view.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut line_start = 0;
        for (line, mut rest) in self.text.split('\n').enumerate() {
            let length = rest.len();
            let mut start = line_start;
            let mut continued = false;
            loop {
                let taken = first_row_of(rest, self.columns);
                rows.push(Row {
                    line,
                    start,
                    end: start + taken,
                    continued,
                });
                if taken == rest.len() {
                    break;
                }
                start += taken;
                rest = &rest[taken..];
                continued = true;
            }
            line_start += length + 1;
        }
        rows
    }

    fn cell_in(&self, rows: &[Row]) -> (usize, usize) {
        let row = rows
            .iter()
            .rposition(|row| row.start <= self.cursor)
            .expect("the first row starts the text");
        (row, self.text[rows[row].start..self.cursor].chars().count())
    }

    /// The row and column the cursor is shown at, among all the rows.
    pub fn cursor_cell(&self) -> (usize, usize) {
        self.cell_in(&self.rows())
    }

    /// The place at a column of a row, or the last place of that row if it is shorter.
    fn place_in(&self, rows: &[Row], row: usize, column: usize) -> usize {
        let Row { start, end, .. } = rows[row];
        let text = &self.text[start..end];
        let mut last = text.chars().count();
        // (the place after the last letter of a row that goes on is the start of the next)
        if rows.get(row + 1).is_some_and(|next| next.continued) {
            last -= 1;
        }
        let column = column.min(last);
        start
            + text
                .char_indices()
                .nth(column)
                .map_or(text.len(), |(at, _)| at)
    }

    /// Says how many columns a row has and how many rows are seen.
    pub fn set_view(&mut self, columns: usize, rows: usize) {
        let (columns, rows) = (columns.max(1), rows.max(1));
        if (columns, rows) == (self.columns, self.view_rows) {
            return;
        }
        (self.columns, self.view_rows) = (columns, rows);
        self.goal = None;
        self.follow_cursor();
    }

    /// The first row that is seen.
    pub fn first_row(&self) -> usize {
        self.first_row
    }

    /// Moves what is seen down by `rows` (up if negative), leaving the cursor where it is.
    pub fn scroll(&mut self, rows: isize) {
        let furthest = self.rows().len().saturating_sub(self.view_rows);
        self.first_row = self.first_row.saturating_add_signed(rows).min(furthest);
    }

    fn follow_cursor(&mut self) {
        let rows = self.rows();
        let (row, _) = self.cell_in(&rows);
        if row < self.first_row {
            self.first_row = row;
        } else if row >= self.first_row + self.view_rows {
            self.first_row = row + 1 - self.view_rows;
        }
        self.first_row = self
            .first_row
            .min(rows.len().saturating_sub(self.view_rows));
    }

    pub fn select_all(&mut self) {
        self.set_cursor(0, false);
        self.set_cursor(self.text.len(), true);
    }
}
