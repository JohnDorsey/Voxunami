use std::fmt;

use binary_codec::{ByteReader, ByteWriter, DecodeError};

use crate::evaluate::MAXIMUM_RESULT_LENGTH;

/// The deepest a list may be inside lists in a value that is sent or filled into a line.
pub const MAXIMUM_VALUE_DEPTH: usize = 8;

const TAG_NONE: u8 = 0;
const TAG_BOOL: u8 = 1;
const TAG_INTEGER: u8 = 2;
const TAG_FLOAT: u8 = 3;
const TAG_TEXT: u8 = 4;
const TAG_LIST: u8 = 5;

/// What a command gives back, and so what a hole is worth: nothing, a truth, a whole number, a number, text, or a list of these
/// (scripting-spec.md 4.5 and 4.6). A command that gives back nothing in particular gives [`CommandValue::None`].
#[derive(Clone, Debug, PartialEq)]
pub enum CommandValue {
    None,
    Bool(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    List(Vec<CommandValue>),
}

impl CommandValue {
    /// What the value is, for a message that says what was given in place of what was wanted.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::None => "nothing (None)",
            Self::Bool(_) => "a truth value (True or False)",
            Self::Integer(_) => "a whole number",
            Self::Float(_) => "a number with a fraction",
            Self::Text(_) => "text",
            Self::List(_) => "a list",
        }
    }

    /// The value as text where a hole is joined to words: what Python's `str` gives (`None`, `True`, `2.0`, `[1, 'a']`).
    /// Text is itself.
    pub fn to_text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            other => other.render(false),
        }
    }

    /// The value as Python source that makes it: what Python's `repr` gives, except that a float that is not a number is written
    /// the way a program must (`float('nan')`, where `repr` says `nan`). Text gets quotes and the escapes it needs.
    ///
    /// This differs from Python in one place: Python escapes the characters it cannot print (a zero-width space, say) and this
    /// leaves every character above the controls as it is.
    pub fn to_python(&self) -> String {
        self.render(true)
    }

    /// Whether the value may be what a hole gives: not too deep a list, and not too long as text. The error says which.
    pub fn check_it_fits_a_hole(&self) -> Result<(), String> {
        if self.depth() > MAXIMUM_VALUE_DEPTH {
            return Err(format!(
                "its result is lists inside lists more than {MAXIMUM_VALUE_DEPTH} deep"
            ));
        }
        let length = self.to_text().len();
        if length > MAXIMUM_RESULT_LENGTH {
            return Err(format!(
                "its result is {length} bytes long and a result may be at most {MAXIMUM_RESULT_LENGTH}"
            ));
        }
        Ok(())
    }

    /// How many lists deep the value is: 0 for anything that is not a list.
    fn depth(&self) -> usize {
        match self {
            Self::List(items) => 1 + items.iter().map(Self::depth).max().unwrap_or(0),
            _ => 0,
        }
    }

    /// Writes the value so that [`CommandValue::decode`] reads it back. The same value always gives the same bytes.
    pub fn encode(&self, writer: &mut ByteWriter) {
        match self {
            Self::None => writer.write_u8(TAG_NONE),
            Self::Bool(truth) => {
                writer.write_u8(TAG_BOOL);
                writer.write_u8(u8::from(*truth));
            }
            Self::Integer(number) => {
                writer.write_u8(TAG_INTEGER);
                writer.write_signed_varint(*number);
            }
            Self::Float(number) => {
                writer.write_u8(TAG_FLOAT);
                writer.write_u64(number.to_bits());
            }
            Self::Text(text) => {
                writer.write_u8(TAG_TEXT);
                writer.write_string(text);
            }
            Self::List(items) => {
                writer.write_u8(TAG_LIST);
                writer.write_varint(items.len() as u64);
                for item in items {
                    item.encode(writer);
                }
            }
        }
    }

    /// Reads a value written by [`CommandValue::encode`]. A list deeper than [`MAXIMUM_VALUE_DEPTH`] is refused.
    pub fn decode(reader: &mut ByteReader<'_>) -> Result<Self, DecodeError> {
        Self::decode_within(reader, MAXIMUM_VALUE_DEPTH)
    }

    fn decode_within(reader: &mut ByteReader<'_>, depth: usize) -> Result<Self, DecodeError> {
        Ok(match reader.read_u8()? {
            TAG_NONE => Self::None,
            TAG_BOOL => match reader.read_u8()? {
                0 => Self::Bool(false),
                1 => Self::Bool(true),
                _ => return Err(DecodeError::Invalid("a truth value is neither")),
            },
            TAG_INTEGER => Self::Integer(reader.read_signed_varint()?),
            TAG_FLOAT => Self::Float(f64::from_bits(reader.read_u64()?)),
            TAG_TEXT => Self::Text(reader.read_string()?.to_owned()),
            TAG_LIST => {
                let Some(depth) = depth.checked_sub(1) else {
                    return Err(DecodeError::Invalid("a value is lists too deep"));
                };
                let count = reader.read_count(1)?;
                let items: Result<Vec<Self>, DecodeError> = (0..count)
                    .map(|_| Self::decode_within(reader, depth))
                    .collect();
                Self::List(items?)
            }
            _ => return Err(DecodeError::Invalid("a value of no kind there is")),
        })
    }

    fn render(&self, as_source: bool) -> String {
        match self {
            Self::None => "None".to_owned(),
            Self::Bool(true) => "True".to_owned(),
            Self::Bool(false) => "False".to_owned(),
            Self::Integer(number) => number.to_string(),
            Self::Float(number) => float_written(*number, as_source),
            Self::Text(text) => text_literal(text),
            Self::List(items) => {
                let items: Vec<String> = items.iter().map(|item| item.render(as_source)).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }
}

impl fmt::Display for CommandValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_text())
    }
}

fn float_written(number: f64, as_source: bool) -> String {
    let sign = if number < 0.0 { "-" } else { "" };
    match (number.is_nan(), number.is_infinite(), as_source) {
        (true, _, true) => "float('nan')".to_owned(),
        (true, _, false) => "nan".to_owned(),
        (_, true, true) => format!("{sign}float('inf')"),
        (_, true, false) => format!("{sign}inf"),
        _ => float_text(number),
    }
}

/// Python's `repr` of a finite float: the shortest digits that read back as the same number, in positional notation for numbers
/// from 1e-4 up to (not including) 1e16 and in scientific notation outside. Rust's own shortest-digits formatter gives the digits
/// (it uses no `libm`, so they are the same on every machine); only the layout is Python's.
fn float_text(number: f64) -> String {
    if number == 0.0 {
        return if number.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` of a finite float has an exponent");
    let exponent: i32 = exponent.parse().expect("the exponent is a whole number");
    let digits: String = mantissa.chars().filter(|&digit| digit != '.').collect();
    let sign = if number < 0.0 { "-" } else { "" };
    if (-4..16).contains(&exponent) {
        if exponent >= 0 {
            let before_the_point = exponent as usize + 1;
            if digits.len() <= before_the_point {
                let zeros = "0".repeat(before_the_point - digits.len());
                format!("{sign}{digits}{zeros}.0")
            } else {
                let (whole, fraction) = digits.split_at(before_the_point);
                format!("{sign}{whole}.{fraction}")
            }
        } else {
            let zeros = "0".repeat((-exponent - 1) as usize);
            format!("{sign}0.{zeros}{digits}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        format!(
            "{sign}{first}{point}{rest}e{exponent_sign}{:02}",
            exponent.abs()
        )
    }
}

/// A Python string literal for text: single quotes unless the text has a single quote and no double quote.
fn text_literal(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push(quote);
    for character in text.chars() {
        match character {
            '\\' => literal.push_str("\\\\"),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\t' => literal.push_str("\\t"),
            character if character == quote => {
                literal.push('\\');
                literal.push(character);
            }
            character if character.is_control() && (character as u32) < 0x100 => {
                literal.push_str(&format!("\\x{:02x}", character as u32));
            }
            character if character.is_control() => {
                literal.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => literal.push(character),
        }
    }
    literal.push(quote);
    literal
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each pair is a number and what `repr` of it gave when Python 3 was run on 2026-11-24 (not worked out from memory).
    #[test]
    fn a_float_is_written_as_python_writes_it() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-1.0, "-1.0"),
            (0.5, "0.5"),
            (0.1, "0.1"),
            (1.5, "1.5"),
            (100.0, "100.0"),
            (123456789.0, "123456789.0"),
            (1e15, "1000000000000000.0"),
            (9999999999999998.0, "9999999999999998.0"),
            (1e16, "1e+16"),
            (1.5e16, "1.5e+16"),
            (123456789012345678.0, "1.2345678901234568e+17"),
            (0.0001, "0.0001"),
            (0.00012345, "0.00012345"),
            (0.00001, "1e-05"),
            (1.5e-5, "1.5e-05"),
            (1e-7, "1e-07"),
            (1.234e-10, "1.234e-10"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (2.5, "2.5"),
            (12.75, "12.75"),
            (1e22, "1e+22"),
            (1e100, "1e+100"),
            (0.30000000000000004, "0.30000000000000004"),
            (1234.5678, "1234.5678"),
            (65.0, "65.0"),
            (-2.25, "-2.25"),
        ];
        for &(number, expected) in cases {
            assert_eq!(
                CommandValue::Float(number).to_text(),
                expected,
                "{number:e}"
            );
        }
    }

    #[test]
    fn a_float_that_is_not_a_number_is_written_as_code_must() {
        assert_eq!(CommandValue::Float(f64::NAN).to_python(), "float('nan')");
        assert_eq!(
            CommandValue::Float(f64::INFINITY).to_python(),
            "float('inf')"
        );
        assert_eq!(
            CommandValue::Float(f64::NEG_INFINITY).to_python(),
            "-float('inf')"
        );
        // as text, which is what `str` makes of them
        assert_eq!(CommandValue::Float(f64::NAN).to_text(), "nan");
        assert_eq!(CommandValue::Float(f64::INFINITY).to_text(), "inf");
        assert_eq!(CommandValue::Float(f64::NEG_INFINITY).to_text(), "-inf");
    }

    fn nested(depth: usize) -> CommandValue {
        (0..depth).fold(CommandValue::Integer(1), |inside, _| {
            CommandValue::List(vec![inside])
        })
    }

    fn read_back(bytes: &[u8]) -> Result<CommandValue, DecodeError> {
        let mut reader = ByteReader::new(bytes);
        let value = CommandValue::decode(&mut reader)?;
        reader.finish()?;
        Ok(value)
    }

    fn written(value: &CommandValue) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        value.encode(&mut writer);
        writer.into_bytes()
    }

    #[test]
    fn a_value_is_read_back_from_its_bytes_as_it_was() {
        for value in [
            CommandValue::None,
            CommandValue::Bool(false),
            CommandValue::Bool(true),
            CommandValue::Integer(i64::MIN),
            CommandValue::Integer(i64::MAX),
            CommandValue::Float(-0.0),
            CommandValue::Float(f64::INFINITY),
            CommandValue::Float(1.5e300),
            CommandValue::Text(String::new()),
            CommandValue::Text("é {/x}".to_owned()),
            CommandValue::List(Vec::new()),
            CommandValue::List(vec![CommandValue::None, nested(3)]),
            nested(MAXIMUM_VALUE_DEPTH),
        ] {
            let bytes = written(&value);
            let back = read_back(&bytes).unwrap();
            assert_eq!(back, value);
            assert_eq!(written(&back), bytes, "{value:?}");
        }
    }

    #[test]
    fn bytes_that_are_no_value_are_refused() {
        for bytes in [
            &[][..],
            &[9],
            &[TAG_BOOL, 2],
            &[TAG_FLOAT, 0, 0],
            &[TAG_LIST, 200],
        ] {
            assert!(read_back(bytes).is_err(), "{bytes:?}");
        }
        assert!(read_back(&written(&nested(MAXIMUM_VALUE_DEPTH + 1))).is_err());
    }

    #[test]
    fn a_value_fits_a_hole_if_it_is_neither_too_deep_nor_too_long() {
        assert_eq!(nested(MAXIMUM_VALUE_DEPTH).check_it_fits_a_hole(), Ok(()));
        assert!(
            nested(MAXIMUM_VALUE_DEPTH + 1)
                .check_it_fits_a_hole()
                .unwrap_err()
                .contains("deep")
        );
        let long = CommandValue::Text("y".repeat(MAXIMUM_RESULT_LENGTH));
        assert_eq!(long.check_it_fits_a_hole(), Ok(()));
        let longer = CommandValue::Text("y".repeat(MAXIMUM_RESULT_LENGTH + 1));
        assert!(
            longer
                .check_it_fits_a_hole()
                .unwrap_err()
                .contains("1025 bytes")
        );
    }

    #[test]
    fn text_is_quoted_as_python_quotes_it() {
        let cases: &[(&str, &str)] = &[
            ("plain", "'plain'"),
            ("it's", r#""it's""#),
            (r#"say "hi""#, r#"'say "hi"'"#),
            (r#"both ' and ""#, r#"'both \' and "'"#),
            (r"back\slash", r"'back\\slash'"),
            ("tab\there", r"'tab\there'"),
            ("line\nbreak", r"'line\nbreak'"),
            ("bell\u{7}", r"'bell\x07'"),
            ("del\u{7f}", r"'del\x7f'"),
            ("é", "'é'"),
        ];
        for &(text, expected) in cases {
            assert_eq!(
                CommandValue::Text(text.to_owned()).to_python(),
                expected,
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_value_is_text_the_way_str_makes_it_and_a_literal_the_way_repr_does() {
        let list = CommandValue::List(vec![
            CommandValue::Integer(1),
            CommandValue::Text("a".to_owned()),
            CommandValue::None,
            CommandValue::Bool(true),
            CommandValue::Float(2.5),
            CommandValue::List(vec![
                CommandValue::Integer(3),
                CommandValue::Text("b".to_owned()),
            ]),
        ]);
        assert_eq!(list.to_text(), "[1, 'a', None, True, 2.5, [3, 'b']]");
        assert_eq!(list.to_python(), list.to_text());
        let text = CommandValue::Text("a b".to_owned());
        assert_eq!(text.to_text(), "a b");
        assert_eq!(text.to_python(), "'a b'");
        assert_eq!(CommandValue::None.to_text(), "None");
        assert_eq!(CommandValue::Bool(false).to_text(), "False");
        assert_eq!(CommandValue::Integer(-7).to_text(), "-7");
        assert_eq!(text.to_string(), "a b");
    }
}
