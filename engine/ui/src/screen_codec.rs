//! The byte form of a filled screen, for the messages that carry one. Canonical (one screen, one byte string), and a decoder
//! that refuses anything the limits refuse before it has built it. A value that was not filled in has no byte form.

use std::collections::BTreeMap;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;

use crate::model::{MAXIMUM_DEPTH, MAXIMUM_NODES};
use crate::screen::{
    Flow, Fraction, MAXIMUM_PARAMETERS, Part, PartKind, Place, Screen, Section, Slot, Style, Text,
};

const PANEL: u8 = 0;
const LABEL: u8 = 1;
const BUTTON: u8 = 2;
const BAR: u8 = 3;
const SWATCH: u8 = 4;
const SPACE: u8 = 5;

const PLAIN: u8 = 0;
const KEYED: u8 = 1;

/// The least bytes a part takes: whether it has a name, its kind and something more.
const PART_BYTES: usize = 3;

const BROKEN: DecodeError = DecodeError::Invalid("a screen is not one that can be sent");

fn read_flag(reader: &mut ByteReader<'_>) -> Result<bool, DecodeError> {
    match reader.read_u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(DecodeError::Invalid("a flag is neither 0 nor 1")),
    }
}

fn write_optional(writer: &mut ByteWriter, text: Option<&str>) {
    match text {
        Some(text) => {
            writer.write_u8(1);
            writer.write_string(text);
        }
        None => writer.write_u8(0),
    }
}

fn read_optional(reader: &mut ByteReader<'_>) -> Result<Option<String>, DecodeError> {
    Ok(if read_flag(reader)? {
        Some(reader.read_string()?.to_owned())
    } else {
        None
    })
}

fn read_id(reader: &mut ByteReader<'_>) -> Result<NamespacedId, DecodeError> {
    reader
        .read_string()?
        .parse()
        .map_err(|_| DecodeError::Invalid("an identifier cannot be read"))
}

/// The byte before the name of a look that is not one of the engine's.
const NAMED_STYLE: u8 = Style::ALL.len() as u8;

fn read_style(reader: &mut ByteReader<'_>) -> Result<Style, DecodeError> {
    let byte = reader.read_u8()?;
    if byte == NAMED_STYLE {
        return Ok(Style::Named(read_id(reader)?));
    }
    Style::ALL
        .into_iter()
        .nth(usize::from(byte))
        .ok_or(DecodeError::Invalid("a style is not one there is"))
}

fn write_style(writer: &mut ByteWriter, style: &Style) {
    match style {
        Style::Named(name) => {
            writer.write_u8(NAMED_STYLE);
            writer.write_string(name.as_str());
        }
        engines => writer.write_u8(
            Style::ALL
                .iter()
                .position(|other| other == engines)
                .expect("every style of the engine's is in the list") as u8,
        ),
    }
}

fn write_text(writer: &mut ByteWriter, text: &Text) {
    match text {
        Text::Plain(text) => {
            writer.write_u8(PLAIN);
            writer.write_string(text);
        }
        // (nothing sends a screen it has not filled; what is written is then refused by the reader)
        Text::Value(_) => writer.write_u8(u8::MAX),
        Text::Keyed {
            key,
            fallback,
            with,
        } => {
            writer.write_u8(KEYED);
            writer.write_string(&key.to_string());
            writer.write_string(fallback);
            writer.write_varint(with.len() as u64);
            for (name, inner) in with {
                writer.write_string(name);
                write_text(writer, inner);
            }
        }
    }
}

fn read_text(reader: &mut ByteReader<'_>, inside_a_keyed: bool) -> Result<Text, DecodeError> {
    match reader.read_u8()? {
        PLAIN => Ok(Text::Plain(reader.read_string()?.to_owned())),
        KEYED if !inside_a_keyed => {
            let key = read_id(reader)?;
            let fallback = reader.read_string()?.to_owned();
            let count = reader.read_count(2)?;
            if count > MAXIMUM_PARAMETERS {
                return Err(BROKEN);
            }
            let mut with = BTreeMap::new();
            let mut last: Option<String> = None;
            for _ in 0..count {
                let name = reader.read_string()?.to_owned();
                // in order and each once, so that a screen has one byte string
                if last.as_ref().is_some_and(|last| *last >= name) {
                    return Err(BROKEN);
                }
                last = Some(name.clone());
                with.insert(name, read_text(reader, true)?);
            }
            Ok(Text::Keyed {
                key,
                fallback,
                with,
            })
        }
        _ => Err(BROKEN),
    }
}

fn write_section(writer: &mut ByteWriter, section: &Section) {
    match &section.title {
        Some(title) => {
            writer.write_u8(1);
            write_text(writer, title);
        }
        None => writer.write_u8(0),
    }
    writer.write_u8(match section.direction {
        Flow::Column => 0,
        Flow::Row => 1,
    });
    write_style(writer, &section.style);
    writer.write_varint(section.children.len() as u64);
    for part in &section.children {
        write_part(writer, part);
    }
}

fn write_part(writer: &mut ByteWriter, part: &Part) {
    write_optional(writer, part.name.as_deref());
    match &part.kind {
        PartKind::Panel(section) => {
            writer.write_u8(PANEL);
            write_section(writer, section);
        }
        PartKind::Label { text, style } => {
            writer.write_u8(LABEL);
            write_text(writer, text);
            write_style(writer, style);
        }
        PartKind::Button { text, action } => {
            writer.write_u8(BUTTON);
            write_text(writer, text);
            writer.write_string(action);
        }
        PartKind::Bar {
            fraction,
            width,
            style,
        } => {
            writer.write_u8(BAR);
            writer.write_varint(match fraction {
                Fraction::Permille(permille) => u64::from(*permille),
                Fraction::Value(_) => u64::MAX,
            });
            writer.write_varint(u64::from(*width));
            write_style(writer, style);
        }
        PartKind::Swatch {
            block,
            count,
            selected,
        } => {
            writer.write_u8(SWATCH);
            // (as for a text: what was not filled in is written so that the reader refuses it)
            match block {
                Slot::Given(block) => writer.write_string(&block.to_string()),
                Slot::Value(_) => writer.write_string(""),
            }
            match count {
                Some(Slot::Given(count)) => {
                    writer.write_u8(1);
                    writer.write_varint(u64::from(*count));
                }
                Some(Slot::Value(_)) => writer.write_u8(u8::MAX),
                None => writer.write_u8(0),
            }
            writer.write_u8(match selected {
                Slot::Given(selected) => u8::from(*selected),
                Slot::Value(_) => u8::MAX,
            });
        }
        PartKind::Space(size) => {
            writer.write_u8(SPACE);
            writer.write_varint(u64::from(*size));
        }
        PartKind::Each { .. } | PartKind::When { .. } => writer.write_u8(u8::MAX),
    }
}

fn read_section(
    reader: &mut ByteReader<'_>,
    depth: usize,
    parts: &mut usize,
) -> Result<Section, DecodeError> {
    if depth > MAXIMUM_DEPTH {
        return Err(BROKEN);
    }
    let title = if read_flag(reader)? {
        Some(read_text(reader, false)?)
    } else {
        None
    };
    let direction = match reader.read_u8()? {
        0 => Flow::Column,
        1 => Flow::Row,
        _ => return Err(BROKEN),
    };
    let style = read_style(reader)?;
    let count = reader.read_count(PART_BYTES)?;
    let mut children = Vec::with_capacity(count.min(MAXIMUM_NODES));
    for _ in 0..count {
        *parts += 1;
        if *parts > MAXIMUM_NODES {
            return Err(BROKEN);
        }
        children.push(read_part(reader, depth, parts)?);
    }
    Ok(Section {
        title,
        direction,
        style,
        children,
    })
}

fn read_small(reader: &mut ByteReader<'_>) -> Result<u16, DecodeError> {
    u16::try_from(reader.read_varint()?).map_err(|_| DecodeError::Invalid("a number is too large"))
}

fn read_part(
    reader: &mut ByteReader<'_>,
    depth: usize,
    parts: &mut usize,
) -> Result<Part, DecodeError> {
    let name = read_optional(reader)?;
    let kind = match reader.read_u8()? {
        PANEL => PartKind::Panel(read_section(reader, depth + 1, parts)?),
        LABEL => PartKind::Label {
            text: read_text(reader, false)?,
            style: read_style(reader)?,
        },
        BUTTON => PartKind::Button {
            text: read_text(reader, false)?,
            action: reader.read_string()?.to_owned(),
        },
        BAR => PartKind::Bar {
            fraction: Fraction::Permille(read_small(reader)?),
            width: read_small(reader)?,
            style: read_style(reader)?,
        },
        SWATCH => PartKind::Swatch {
            block: Slot::Given(read_id(reader)?),
            count: if read_flag(reader)? {
                Some(Slot::Given(
                    u32::try_from(reader.read_varint()?)
                        .map_err(|_| DecodeError::Invalid("a count is too large"))?,
                ))
            } else {
                None
            },
            selected: Slot::Given(read_flag(reader)?),
        },
        SPACE => PartKind::Space(read_small(reader)?),
        _ => return Err(BROKEN),
    };
    Ok(Part { name, kind })
}

impl Screen {
    pub fn encode(&self, writer: &mut ByteWriter) {
        write_optional(writer, self.name.as_deref());
        writer.write_u8(
            Place::ALL
                .iter()
                .position(|place| *place == self.place)
                .expect("every place is in the list") as u8,
        );
        writer.write_u8(u8::from(self.takes_input));
        write_section(writer, &self.root);
    }

    /// Reads what [`Screen::encode`] wrote, and refuses what the limits refuse.
    pub fn decode(reader: &mut ByteReader<'_>) -> Result<Self, DecodeError> {
        let name = read_optional(reader)?;
        let place = *Place::ALL
            .get(usize::from(reader.read_u8()?))
            .ok_or(DecodeError::Invalid("a place is not one of the nine"))?;
        let takes_input = read_flag(reader)?;
        let root = read_section(reader, 1, &mut 0)?;
        let screen = Self {
            name,
            place,
            takes_input,
            shown_if: None,
            shown_unless: None,
            root,
        };
        screen.check().map_err(|_| BROKEN)?;
        Ok(screen)
    }
}
