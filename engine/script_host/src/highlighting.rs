//! Which parts of code to colour as it is written. The tokens are those of the tokenizer the interpreter reads code with.
//! Only the tokenizer, not the parser: it goes through the text once without recursing, so no code, however deeply
//! nested, can overflow the stack of the window that colours it, and it gives something for code that is half typed.

use std::ops::Range;

use ruff_python_ast::token::TokenKind;
use ruff_python_parser::{Mode, lexer::lex};

/// What a part of the code is, for the colour it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightKind {
    Keyword,
    /// `True`, `False` and `None`.
    Constant,
    /// A name Python itself gives: `len`, `ValueError` (see [`HIGHLIGHTED_BUILTINS`]).
    Builtin,
    /// The name a `def` or a `class` gives.
    Definition,
    /// `@` at the start of a line, and the dotted name after it.
    Decorator,
    String,
    Number,
    Comment,
}

/// A part of the code, in bytes, and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub range: Range<usize>,
    pub kind: HighlightKind,
}

/// The names of Python's own that are coloured, in the order they are searched in. A test holds each against the
/// interpreter, so that none is coloured as there which is not.
pub const HIGHLIGHTED_BUILTINS: &[&str] = &[
    "ArithmeticError",
    "AssertionError",
    "AttributeError",
    "BaseException",
    "Exception",
    "ImportError",
    "IndexError",
    "KeyError",
    "LookupError",
    "MemoryError",
    "ModuleNotFoundError",
    "NameError",
    "NotImplementedError",
    "OSError",
    "OverflowError",
    "PermissionError",
    "RecursionError",
    "RuntimeError",
    "StopIteration",
    "SyntaxError",
    "TimeoutError",
    "TypeError",
    "ValueError",
    "ZeroDivisionError",
    "abs",
    "all",
    "any",
    "bin",
    "bool",
    "bytes",
    "chr",
    "dict",
    "divmod",
    "enumerate",
    "filter",
    "float",
    "format",
    "frozenset",
    "getattr",
    "hasattr",
    "hash",
    "hex",
    "id",
    "int",
    "isinstance",
    "issubclass",
    "iter",
    "len",
    "list",
    "map",
    "max",
    "min",
    "next",
    "oct",
    "ord",
    "pow",
    "print",
    "range",
    "repr",
    "reversed",
    "round",
    "set",
    "slice",
    "sorted",
    "str",
    "sum",
    "tuple",
    "type",
    "zip",
];

type Token = (TokenKind, Range<usize>);

fn tokens(code: &str) -> Vec<Token> {
    let mut lexer = lex(code, Mode::Module);
    let mut tokens = Vec::new();
    // (more than any text has: every token takes a byte but the few that end lines and blocks)
    for _ in 0..4 * code.len() + 8 {
        let kind = lexer.next_token();
        if kind == TokenKind::EndOfFile {
            break;
        }
        let range = lexer.current_range();
        tokens.push((kind, range.start().to_usize()..range.end().to_usize()));
    }
    tokens
}

fn is_a_name(kind: TokenKind) -> bool {
    kind == TokenKind::Identifier || kind.is_soft_keyword()
}

fn first_on_its_line(code: &str, at: usize) -> bool {
    code[..at]
        .rsplit('\n')
        .next()
        .is_some_and(|before| before.trim().is_empty())
}

/// Whether a `:` outside all brackets comes before the line (as Python counts lines) is over.
fn a_colon_follows(tokens: &[Token]) -> bool {
    let mut open = 0usize;
    for (kind, _) in tokens {
        match kind {
            TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => open += 1,
            TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => open = open.saturating_sub(1),
            TokenKind::Colon if open == 0 => return true,
            TokenKind::Newline => return false,
            _ => {}
        }
    }
    false
}

/// Whether the `match`, `case` or `type` at `index` is the keyword and not a name someone chose.
fn is_used_as_a_keyword(code: &str, tokens: &[Token], index: usize) -> bool {
    let (kind, range) = &tokens[index];
    if !first_on_its_line(code, range.start) {
        return false;
    }
    let Some((next, _)) = tokens.get(index + 1) else {
        return false;
    };
    let next = *next;
    match kind {
        TokenKind::Type => is_a_name(next),
        TokenKind::Match | TokenKind::Case => match next {
            // two things side by side: no expression goes on so
            TokenKind::Int
            | TokenKind::Float
            | TokenKind::Complex
            | TokenKind::String
            | TokenKind::FStringStart
            | TokenKind::TStringStart
            | TokenKind::True
            | TokenKind::False
            | TokenKind::None => true,
            next if is_a_name(next) => true,
            // these could go on with a call, a place in a list or a sum: the keyword if a colon ends what they start
            TokenKind::Lpar
            | TokenKind::Lsqb
            | TokenKind::Lbrace
            | TokenKind::Minus
            | TokenKind::Star
            | TokenKind::Tilde
            | TokenKind::Not
            | TokenKind::Ellipsis => a_colon_follows(&tokens[index + 1..]),
            _ => false,
        },
        _ => false,
    }
}

/// The parts of `code` to colour, in order and none over another. What is not in any of them is plain.
pub fn highlight(code: &str) -> Vec<Highlight> {
    let tokens = tokens(code);
    let mut pieces: Vec<Highlight> = Vec::new();
    // the last token that was not the end of a line or of a block
    let mut before = None;
    let mut index = 0;
    while index < tokens.len() {
        let index_of_this = index;
        let (token, mut range) = tokens[index].clone();
        let mut next = index + 1;
        let kind = match token {
            TokenKind::Comment => Some(HighlightKind::Comment),
            TokenKind::Int | TokenKind::Float | TokenKind::Complex => Some(HighlightKind::Number),
            TokenKind::String
            | TokenKind::FStringStart
            | TokenKind::FStringMiddle
            | TokenKind::FStringEnd
            | TokenKind::TStringStart
            | TokenKind::TStringMiddle
            | TokenKind::TStringEnd => Some(HighlightKind::String),
            TokenKind::True | TokenKind::False | TokenKind::None => Some(HighlightKind::Constant),
            TokenKind::At if first_on_its_line(code, range.start) => {
                while let Some((kind, name)) = tokens.get(next)
                    && (is_a_name(*kind) || *kind == TokenKind::Dot)
                {
                    range.end = name.end;
                    next += 1;
                }
                Some(HighlightKind::Decorator)
            }
            name if is_a_name(name) => {
                let word = &code[range.clone()];
                if matches!(before, Some(TokenKind::Def | TokenKind::Class)) {
                    Some(HighlightKind::Definition)
                } else if is_used_as_a_keyword(code, &tokens, index) {
                    Some(HighlightKind::Keyword)
                } else if before != Some(TokenKind::Dot)
                    && HIGHLIGHTED_BUILTINS.binary_search(&word).is_ok()
                {
                    Some(HighlightKind::Builtin)
                } else {
                    None
                }
            }
            keyword if keyword.is_non_soft_keyword() => Some(HighlightKind::Keyword),
            _ => None,
        };
        if !token.is_any_newline() && !matches!(token, TokenKind::Indent | TokenKind::Dedent) {
            before = Some(token);
        }
        index = next;
        let Some(kind) = kind else { continue };
        // (the end of a piece is never before the end of the one before it, whatever the tokenizer says of a broken text)
        let after = pieces.last().map_or(0, |piece| piece.range.end);
        range.start = range.start.max(after);
        if range.end <= range.start || code.get(range.clone()).is_none() {
            continue;
        }
        match pieces.last_mut() {
            // An f-string comes in several tokens, which are one piece where no field stands between them. (Doubled
            // braces leave a letter between two of them that is part of the string.)
            Some(last) if goes_on_a_string(&tokens, index_of_this) => last.range.end = range.end,
            _ => pieces.push(Highlight { range, kind }),
        }
    }
    pieces
}

/// Whether the token at `index` is more of the f-string that the token before it is part of.
fn goes_on_a_string(tokens: &[Token], index: usize) -> bool {
    let more = matches!(
        tokens[index].0,
        TokenKind::FStringMiddle
            | TokenKind::FStringEnd
            | TokenKind::TStringMiddle
            | TokenKind::TStringEnd
    );
    let part = index.checked_sub(1).is_some_and(|before| {
        matches!(
            tokens[before].0,
            TokenKind::FStringStart
                | TokenKind::FStringMiddle
                | TokenKind::TStringStart
                | TokenKind::TStringMiddle
        )
    });
    more && part
}
