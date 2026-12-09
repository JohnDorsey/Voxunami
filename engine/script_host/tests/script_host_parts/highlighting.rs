//! What is coloured in code as it is written.

use proptest::prelude::*;
use script_host::{HIGHLIGHTED_BUILTINS, HighlightKind as Kind, highlight};

use super::Fixture;

/// What is highlighted in `code`: the text of each piece, and what it is.
fn pieces(code: &str) -> Vec<(&str, Kind)> {
    highlight(code)
        .into_iter()
        .map(|piece| (&code[piece.range], piece.kind))
        .collect()
}

#[test]
fn numbers_strings_comments_and_the_names_python_gives() {
    assert_eq!(
        pieces("x = 12.5 + len('ab') - 3j  # a note"),
        [
            ("12.5", Kind::Number),
            ("len", Kind::Builtin),
            ("'ab'", Kind::String),
            ("3j", Kind::Number),
            ("# a note", Kind::Comment),
        ]
    );
    // a name of Python's after a dot is the name of something else
    assert_eq!(pieces("ship.len + a.print()"), []);
}

#[test]
fn keywords_and_the_three_constants() {
    assert_eq!(
        pieces("if x is not None and True or False:\n    pass"),
        [
            ("if", Kind::Keyword),
            ("is", Kind::Keyword),
            ("not", Kind::Keyword),
            ("None", Kind::Constant),
            ("and", Kind::Keyword),
            ("True", Kind::Constant),
            ("or", Kind::Keyword),
            ("False", Kind::Constant),
            ("pass", Kind::Keyword),
        ]
    );
}

#[test]
fn the_name_a_definition_gives_and_the_decorator_before_it() {
    assert_eq!(
        pieces("@functools.cache\ndef add(a):\n    return a\nclass Box: pass"),
        [
            ("@functools.cache", Kind::Decorator),
            ("def", Kind::Keyword),
            ("add", Kind::Definition),
            ("return", Kind::Keyword),
            ("class", Kind::Keyword),
            ("Box", Kind::Definition),
            ("pass", Kind::Keyword),
        ]
    );
    // an `@` in the middle of a line multiplies, and a decorator's arguments are code
    assert_eq!(pieces("a @ b"), []);
    assert_eq!(
        pieces("  @shared(2)"),
        [("@shared", Kind::Decorator), ("2", Kind::Number)]
    );
}

#[test]
fn match_case_and_type_are_keywords_only_where_they_are_used_as_such() {
    assert_eq!(
        pieces("match x:\n    case 1: return\n    case _:\n        pass"),
        [
            ("match", Kind::Keyword),
            ("case", Kind::Keyword),
            ("1", Kind::Number),
            ("return", Kind::Keyword),
            ("case", Kind::Keyword),
            ("pass", Kind::Keyword),
        ]
    );
    assert_eq!(pieces("match (a, b):"), [("match", Kind::Keyword)]);
    assert_eq!(pieces("case [x]:"), [("case", Kind::Keyword)]);
    assert_eq!(
        pieces("type Point = int"),
        [("type", Kind::Keyword), ("int", Kind::Builtin)]
    );
    // as names
    for code in [
        "match = case",
        "match.group()",
        "x = match",
        "match in found",
        "case(a, b)",
        "match[0] = a",
        "match: str",
        // a colon further on is not enough: it has to be the line's own, and the word the line's first
        "if match(a): pass",
        "{case(a): 1}",
        "match(a[1:2])",
        "case({1: 2})",
    ] {
        let keywords: Vec<_> = pieces(code)
            .into_iter()
            .filter(|(text, kind)| *kind == Kind::Keyword && matches!(*text, "match" | "case"))
            .collect();
        assert_eq!(keywords, [], "{code}");
    }
    assert_eq!(pieces("type(x)"), [("type", Kind::Builtin)]);
}

#[test]
fn the_code_inside_an_f_string_is_code() {
    assert_eq!(
        pieces("f'a{x + 1}b'"),
        [
            ("f'a", Kind::String),
            ("1", Kind::Number),
            ("b'", Kind::String),
        ]
    );
    // doubled braces are letters of the string
    assert_eq!(pieces("f'{{x}}'"), [("f'{{x}}'", Kind::String)]);
}

#[test]
fn what_is_not_finished_is_coloured_as_far_as_it_goes() {
    // a string that is not closed runs to the end of its line, and the next line is code again
    assert_eq!(
        pieces("x = 'abc\ny = 2"),
        [("'abc", Kind::String), ("2", Kind::Number)]
    );
    // one of three quotes runs to the end of everything
    assert_eq!(
        pieces("x = \"\"\"abc\ndef x\n  1"),
        [("\"\"\"abc\ndef x\n  1", Kind::String)]
    );
    assert_eq!(pieces("f'abc"), [("f'abc", Kind::String)]);
    // brackets that are open or wrong, characters Python has none of, indentation that fits nothing
    assert_eq!(
        pieces("(1,\nif $ ?"),
        [("1", Kind::Number), ("if", Kind::Keyword)]
    );
    assert_eq!(
        pieces("if x:\n        1\n    2\n3"),
        [
            ("if", Kind::Keyword),
            ("1", Kind::Number),
            ("2", Kind::Number),
            ("3", Kind::Number),
        ]
    );
    // letters of more than one byte
    assert_eq!(
        pieces("é = 'ü' # ï"),
        [("'ü'", Kind::String), ("# ï", Kind::Comment)]
    );
}

#[test]
fn deep_nesting_takes_no_stack() {
    // The window colours what is typed on its own thread, so this must not recurse.
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            for opening in ["(", "[", "f'{", "-", "not ", "lambda:"] {
                highlight(&opening.repeat(8192 / opening.len()));
            }
        })
        .expect("a thread starts")
        .join()
        .expect("nothing overflows");
}

#[test]
fn every_name_coloured_as_pythons_own_is_one_the_interpreter_has() {
    let mut fixture = Fixture::new();
    for name in HIGHLIGHTED_BUILTINS {
        let outcome = fixture.run(&format!("kept = {name}"));
        assert!(outcome.result.is_ok(), "{name}: {:?}", outcome.result);
    }
    assert!(HIGHLIGHTED_BUILTINS.is_sorted(), "they are searched");
}

/// Any text, and text made of what the colouring looks at, so that those come together in every order.
fn text() -> impl Strategy<Value = String> {
    let word = proptest::sample::select(vec![
        "match ", "case ", "type ", "def ", "x", "1", " ", "\n", "    ", "(", ")", "[", "]", "{",
        "}", ":", "=", ".", "@", "#", "'", "\"\"\"", "f'", "f\"\"\"", "\\", "!", "é", "$",
    ]);
    prop_oneof![
        any::<String>(),
        proptest::collection::vec(word, 0..60).prop_map(|words| words.concat()),
    ]
}

proptest! {
    #[test]
    fn any_text_gives_pieces_in_order_that_lie_inside_it(code in text()) {
        let mut after = 0;
        for piece in highlight(&code) {
            prop_assert!(piece.range.start >= after, "{piece:?} overlaps in {code:?}");
            prop_assert!(piece.range.end > piece.range.start);
            prop_assert!(code.get(piece.range.clone()).is_some(), "{piece:?} of {code:?}");
            after = piece.range.end;
        }
    }
}
