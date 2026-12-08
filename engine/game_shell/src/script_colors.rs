//! The colors of the code in the script box: what Python makes of it ([`script_host::highlight`]), and the `{.}` holes
//! that the window fills in before the code is sent, which are the line language's and not Python's.

use std::ops::Range;

use line_language::{Segment, Sigil};
use script_host::{HighlightKind, highlight};
use ui::{Color, ColoredRange};

/// A `{.}` hole, whole.
const HOLE: Color = Color([255, 145, 80]);

fn color_of(kind: HighlightKind) -> Color {
    Color(match kind {
        HighlightKind::Keyword => [205, 140, 210],
        HighlightKind::Constant => [100, 165, 235],
        HighlightKind::Builtin => [80, 205, 180],
        HighlightKind::Definition | HighlightKind::Decorator => [225, 220, 140],
        HighlightKind::String => [225, 140, 140],
        HighlightKind::Number => [170, 220, 155],
        HighlightKind::Comment => [125, 165, 105],
    })
}

/// Where the holes of the window are in `code`; none where the line cannot be read yet (a hole not closed).
fn holes(code: &str) -> Vec<Range<usize>> {
    line_language::scan(Sigil::Code, code).map_or_else(
        |_| Vec::new(),
        |line| {
            line.layer
                .segments
                .iter()
                .filter_map(|segment| match segment {
                    Segment::Hole(hole) => Some(hole.start..hole.end),
                    Segment::Text(_) => None,
                })
                .collect()
        },
    )
}

/// The colored parts of the code of a script box, in the order they stand in it.
pub fn script_colors(code: &str) -> Vec<ColoredRange> {
    let holes = holes(code);
    // Python reads a name as long as each hole in its place, so that what is around it is read as it will be.
    let mut read = code.to_owned();
    for hole in &holes {
        read.replace_range(hole.clone(), &"_".repeat(hole.len()));
    }
    let mut colored: Vec<ColoredRange> = highlight(&read)
        .into_iter()
        .filter(|piece| {
            holes
                .iter()
                .all(|hole| piece.range.end <= hole.start || piece.range.start >= hole.end)
        })
        .map(|piece| ColoredRange {
            color: color_of(piece.kind),
            range: piece.range,
        })
        .chain(holes.iter().map(|hole| ColoredRange {
            range: hole.clone(),
            color: HOLE,
        }))
        .collect();
    colored.sort_by_key(|colored| colored.range.start);
    colored
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colored parts of `code`: the text of each, and its color.
    fn parts(code: &str) -> Vec<(&str, Color)> {
        script_colors(code)
            .into_iter()
            .map(|colored| (&code[colored.range], colored.color))
            .collect()
    }

    fn of(kind: HighlightKind) -> Color {
        color_of(kind)
    }

    #[test]
    fn a_hole_of_the_window_is_one_color_and_the_code_around_it_has_its_own() {
        assert_eq!(
            parts("x = {.name} + len('é')"),
            [
                ("{.name}", HOLE),
                ("len", of(HighlightKind::Builtin)),
                ("'é'", of(HighlightKind::String)),
            ]
        );
        // where Python would make something of the name that stands in for it
        assert_eq!(
            parts("def {.name}(): pass"),
            [
                ("def", of(HighlightKind::Keyword)),
                ("{.name}", HOLE),
                ("pass", of(HighlightKind::Keyword)),
            ]
        );
        assert_eq!(parts("{.say é}"), [("{.say é}", HOLE)]);
        // what is in a hole is not read as Python: a quote or a # there takes none of what follows with it
        assert_eq!(
            parts("a({.say it's #1}, len(b))"),
            [
                ("{.say it's #1}", HOLE),
                ("len", of(HighlightKind::Builtin)),
            ]
        );
    }

    #[test]
    fn braces_that_are_no_hole_are_python() {
        // in a string and in a comment there are none
        assert_eq!(
            parts("'{.name}' # {.name}"),
            [
                ("'{.name}'", of(HighlightKind::String)),
                ("# {.name}", of(HighlightKind::Comment)),
            ]
        );
        // a hole not closed yet, and a dictionary
        assert_eq!(parts("x = {.na"), []);
        assert_eq!(parts("{1: 2}").len(), 2);
    }

    #[test]
    fn each_kind_has_a_color_that_is_told_from_the_background_and_from_plain_text() {
        let kinds = [
            HighlightKind::Keyword,
            HighlightKind::Constant,
            HighlightKind::Builtin,
            HighlightKind::Definition,
            HighlightKind::String,
            HighlightKind::Number,
            HighlightKind::Comment,
        ];
        let mut colors: Vec<[u8; 3]> = kinds.iter().map(|kind| color_of(*kind).0).collect();
        colors.push(HOLE.0);
        colors.push(Color::WHITE.0);
        colors.sort_unstable();
        let distinct = colors.len();
        colors.dedup();
        assert_eq!(colors.len(), distinct);
        for [red, green, blue] in colors {
            assert!(u32::from(red) + u32::from(green) + u32::from(blue) > 300);
        }
    }
}
