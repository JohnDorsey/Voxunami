//! A small user interface that a server can describe and a client can draw: a tree of panels, labels, buttons, bars and
//! swatches (see [`Ui`]), the limits that keep a hostile description cheap, and
//! a layout that turns it into rectangles and text at whole pixels. Nothing here draws or knows of a window.
//! See `docs/specs/ui-spec.md`.
//!
//! Beside what a server describes there is what the client itself puts up to be written in: [`TextEditor`], drawn by
//! [`draw_editor`].

mod editor;
mod editor_view;
mod layout;
mod model;
mod paint;
mod reader;
mod screen;
mod screen_codec;
mod screen_file;
mod styles;
mod wrap;

pub use editor::{Motion, Row, TAB_WIDTH, TextEditor, Writing};
pub use editor_view::{
    CURSOR_COLOR, ColoredRange, EditorDrawing, EditorLook, SCROLL_BAR_COLOR, SELECTION_COLOR,
    draw_editor,
};
pub use layout::{
    BACKDROP_COLOR, BAR_BACKGROUND, BORDER_COLOR, BUTTON_COLOR, ButtonArea, Draw,
    FOCUSED_BUTTON_COLOR, GLYPH, Layout, PartArea, Rect, layout, layout_beside, scale_for_height,
};
pub use model::{
    Anchor, Color, Direction, MAXIMUM_BAR_CELLS, MAXIMUM_DEPTH, MAXIMUM_NODES, MAXIMUM_SPACE,
    MAXIMUM_TEXT_CHARACTERS, Node, Panel, Ui, UiError, next_button,
};
pub use paint::{Painted, paint};
pub use reader::{Data, PART_KINDS, ReadError, SCREEN_KEYS};
pub use screen::{
    Fault, Flow, Fraction, MAXIMUM_FIELDS, MAXIMUM_NAME, MAXIMUM_PARAMETERS, Origin, Part,
    PartKind, Place, Screen, ScreenError, Section, Slot, Style, Text, Trace, is_name, is_reference,
};
pub use screen_file::{Does, ENGINE_KEYS, Interface, MAXIMUM_BUTTON_COMMAND, ScreenFile};
pub use styles::{Look, StyleChange, Styles};
pub use wrap::{NO_BREAK_SPACE, wrap_text};
