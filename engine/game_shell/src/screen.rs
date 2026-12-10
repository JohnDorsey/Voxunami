//! What is on the player's screen besides the world, and what their keys and mouse do to it.
//!
//! The shell builds a list of interfaces from the state of the session: its status lines (where the player is, the
//! HUD lines of the client plugins), the command being typed and the reply to the last one, the forms the server has
//! shown, and the question the server is waiting for an answer to. Everything here is a pure function of that state and
//! of what the keys and the mouse did, so it can be tested without a window; the window only feeds it input and draws what
//! [`ui::layout`] makes of it.
//!
//! The topmost modal interface (the last one in the list that is modal) takes the player's input, but for the keys that
//! open the chat or a command and what is then typed (`command_entry::key_goes_to`): the world hears
//! nothing while there is one.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use namespaced_id::NamespacedId;
use plugin_host::{FormId, Prompt, PromptId, Sender, UiAction, UiShow};
use ui::{
    Anchor, Color, Direction, Layout, MAXIMUM_TEXT_CHARACTERS, Node, Panel, Styles, Ui, next_button,
};

const STATUS_COLOR: Color = Color([20, 20, 30]);
const COMMAND_COLOR: Color = Color([10, 10, 10]);
const QUESTION_COLOR: Color = Color([30, 30, 70]);
/// Text that is not for the player to read closely: where they are and how the game feels.
const DIM_TEXT: Color = Color([210, 210, 210]);
const REPLY_TEXT: Color = Color([255, 230, 150]);
/// Around another player's screen and the line that says whose it is.
const SENDER_COLOR: Color = Color([45, 35, 10]);
/// The buttons of the question before a command is sent.
const KEEP_BUTTON: u32 = 1;
const SEND_BUTTON: u32 = 2;
/// The key that opens another player's screen, as it is said to the player.
pub const OPEN_WAITING_SCREEN: &str = "O";

/// A screen the server has shown and not closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownForm {
    pub id: FormId,
    /// Which edition of it this is, which a press says.
    pub version: u32,
    /// Whose it is, when it is another player's.
    pub from: Option<Sender>,
    /// What is laid out.
    pub ui: Ui,
    /// What each button of `ui` asks for, by its identifier. An action keeps its identifier through every edition, so
    /// that the keyboard's place stays on it.
    pub actions: BTreeMap<u32, String>,
    /// Whether the player has opened it: another player's screen that takes input is not drawn until they have.
    pub opened: bool,
    next_button: u32,
}

impl ShownForm {
    /// A screen seen for the first time. `styles` says what its looks are, and `block_color` what colour a block is
    /// drawn in.
    pub fn new(
        show: UiShow,
        styles: &Styles,
        block_color: &dyn Fn(&NamespacedId) -> Color,
    ) -> Self {
        let mut form = Self {
            id: show.id,
            version: 0,
            from: None,
            ui: Ui {
                modal: false,
                anchor: Anchor::Center,
                root: Panel {
                    title: None,
                    color: Color::BLACK,
                    title_color: Color::WHITE,
                    border: Color::BORDER,
                    direction: Direction::Column,
                    children: Vec::new(),
                },
            },
            actions: BTreeMap::new(),
            opened: false,
            next_button: 0,
        };
        form.replace(show, styles, block_color);
        form
    }

    /// A new edition of it.
    pub fn replace(
        &mut self,
        show: UiShow,
        styles: &Styles,
        block_color: &dyn Fn(&NamespacedId) -> Color,
    ) {
        let before = std::mem::take(&mut self.actions);
        let (actions, next_button) = (&mut self.actions, &mut self.next_button);
        self.ui = show.screen.drawn(styles, block_color, &mut |action| {
            let kept = before
                .iter()
                .find(|(_, other)| *other == action)
                .map(|(id, _)| *id);
            let id = kept.unwrap_or_else(|| {
                *next_button = next_button.wrapping_add(1);
                *next_button
            });
            actions.insert(id, action.to_owned());
            id
        });
        self.version = show.version;
        self.from = show.from;
        // one that stops taking input has to be opened again if it takes it up again
        self.opened &= self.ui.modal;
    }

    /// Whether it waits for the player to open it.
    pub fn waits(&self) -> bool {
        self.from.is_some() && self.ui.modal && !self.opened
    }
}

/// The text the window supplies for what it knows and the session does not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenText {
    /// Lines of status, top left: where the player is, the HUD lines of the plugins.
    pub status: Vec<String>,
    /// The command being typed, with its cursor, if one is.
    pub typing: Option<String>,
    /// The latest lines of chat and answers to commands, oldest first, while they are still worth reading.
    pub messages: Vec<String>,
}

/// Where an interface on the screen came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Status,
    /// A panel a client plugin asked for, by its place in the list.
    Overlay(usize),
    Reply,
    Typing,
    Form(FormId),
    Question(PromptId),
    /// A screen of the package's that the player has open.
    Opened,
    /// The window's own question before a command of a screen's button is sent.
    Confirm,
}

/// What the player's input did to the screen, for the session to tell the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenAction {
    /// Chose option `choice` (counted from 0) of the question.
    Answer { question: PromptId, choice: u32 },
    /// Did something with a form, of the edition they saw.
    Form {
        form: FormId,
        version: u32,
        action: UiAction,
    },
    /// Pressed this button of the screen the player has open.
    Opened { action: String },
    /// Put the open screen away.
    CloseOpened,
    /// Said whether the command a button asked for is to be sent.
    Confirm { send: bool },
}

/// How long the question before a command has to have been up before a yes is taken: longer than a double click.
const CONFIRM_ARMS_AFTER: Duration = Duration::from_millis(500);

/// Keeps a yes that was meant for something else from answering the question before a command: one that comes with the
/// question, as the second half of a double click does. (This is the window's handling of input, by its own clock.)
#[derive(Clone, Copy, Debug, Default)]
pub struct ConfirmGuard {
    asked: Option<Instant>,
}

impl ConfirmGuard {
    /// The question has appeared.
    pub fn asked(&mut self, now: Instant) {
        self.asked = Some(now);
    }

    /// It is gone.
    pub fn gone(&mut self) {
        self.asked = None;
    }

    /// Whether the window is to act on this.
    pub fn takes(&self, action: &ScreenAction, now: Instant) -> bool {
        !matches!(action, ScreenAction::Confirm { send: true })
            || self
                .asked
                .is_some_and(|asked| now.duration_since(asked) >= CONFIRM_ARMS_AFTER)
    }
}

/// Where a screen of the package's was written, kept while the window is asked to say what is under the pointer
/// (`.screen inspect`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traced {
    pub screen: NamespacedId,
    pub trace: ui::Trace,
}

/// Whose a part under the pointer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Written in a file of a game, a pack or the player's own folder, at this place.
    File {
        screen: NamespacedId,
        origin: ui::Origin,
    },
    /// Of a screen a script shows, which no file of the player's holds.
    Script,
    /// Made by the window's own code or a plugin's.
    Code,
}

/// What is under the pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspected {
    pub whose: Whose,
    /// All of the part, if it is in several lines.
    pub area: ui::Rect,
}

impl Inspected {
    /// What to say of it: the screen, the place in its file, and which rows of its repeats it is made for, counted from 0
    /// as the places are.
    pub fn caption(&self) -> String {
        match &self.whose {
            Whose::File { screen, origin } => format!("{screen} {}", said(origin)),
            Whose::Script => "a screen a script shows".to_owned(),
            Whose::Code => "drawn by the game's code, not by a file".to_owned(),
        }
    }
}

/// Where a part was written, in words: its place in the file and the rows of the repeats it was made for, counted from 0 as
/// the places are (`children[0].children[0] (row 1, then row 4)`).
pub fn said(origin: &ui::Origin) -> String {
    if origin.path.is_empty() {
        return "(the screen itself)".to_owned();
    }
    let mut rows = origin.rows.iter();
    match rows.next() {
        None => origin.path.clone(),
        Some(first) => {
            let rest: String = rows.map(|row| format!(", then row {row}")).collect();
            format!("{} (row {first}{rest})", origin.path)
        }
    }
}

/// The colour of the outline of the part under the pointer.
const INSPECTOR_COLOR: [u8; 4] = [255, 220, 0, 255];

/// The interfaces to draw, in order (later over earlier), and where each came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub uis: Vec<Ui>,
    pub sources: Vec<Source>,
    /// What is said about other players' screens: whose each one that is drawn is, and that one waits. It is at the top of
    /// the window and drawn over everything in `uis`, so that no screen can cover it, move it off or pass for it.
    pub banner: Vec<Ui>,
    /// For each form drawn, its edition and what its buttons ask for.
    forms: BTreeMap<FormId, (u32, BTreeMap<u32, String>)>,
    /// What the buttons of the open screen of the package's ask for.
    opened: BTreeMap<u32, String>,
    /// Where each screen of the package's here was written, by where it came from: only while the window is asked to
    /// say (`.screen inspect`).
    pub traces: Vec<(Source, Traced)>,
}

/// The most letters a line of the window's own text (its status, the command typed, the reply to the last one) may have. The layout breaks it into lines that fit the screen
/// (`ui::layout`), so this is only a limit on what a server's very long reply can make the client draw.
const MAXIMUM_LINE_CHARACTERS: usize = 2000;

fn shortened(text: &str) -> String {
    cut_to(text, MAXIMUM_TEXT_CHARACTERS)
}

/// `text`, or its first letters and dots if it has more than `limit`.
fn cut_to(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit - 3).collect();
    format!("{kept}...")
}

fn lines(anchor: Anchor, color: Color, text_color: Color, lines: &[String]) -> Ui {
    Ui {
        modal: false,
        anchor,
        root: Panel {
            title: None,
            color,
            title_color: Color::WHITE,
            border: Color::BORDER,
            direction: Direction::Column,
            children: lines
                .iter()
                .map(|line| Node::Label {
                    text: cut_to(line, MAXIMUM_LINE_CHARACTERS),
                    color: text_color,
                })
                .collect(),
        },
    }
}

/// The question the server is waiting for an answer to, as a modal panel: its options are buttons, numbered, and if others
/// are waiting after it the panel says how many.
fn question_ui(question: &Prompt, waiting: usize) -> Ui {
    let mut children: Vec<Node> = question
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| Node::Button {
            id: index as u32,
            text: shortened(&format!("{}) {option}", index + 1)),
        })
        .collect();
    if waiting > 1 {
        children.push(Node::Label {
            text: format!("{} more waiting", waiting - 1),
            color: DIM_TEXT,
        });
    }
    Ui {
        modal: true,
        anchor: Anchor::Center,
        root: Panel {
            title: Some(if question.title.is_empty() {
                "Question".to_owned()
            } else {
                shortened(&question.title)
            }),
            color: QUESTION_COLOR,
            title_color: Color::WHITE,
            border: Color::BORDER,
            direction: Direction::Column,
            children,
        },
    }
}

/// Builds the screen: the status at the top left, the panels of the client plugins, what the server has shown (panels first,
/// then modal forms), the command line and its reply at the bottom, and the question over everything.
pub fn build(
    questions: &[Prompt],
    forms: &[ShownForm],
    overlays: &[Ui],
    text: &ScreenText,
) -> Screen {
    let mut screen = Screen::default();
    for form in forms.iter().filter(|form| !form.waits()) {
        screen
            .forms
            .insert(form.id, (form.version, form.actions.clone()));
    }
    let mut add = |source: Source, ui: Ui| {
        screen.sources.push(source);
        screen.uis.push(ui);
    };
    if !text.status.is_empty() {
        add(
            Source::Status,
            lines(Anchor::TopLeft, STATUS_COLOR, DIM_TEXT, &text.status),
        );
    }
    for (index, overlay) in overlays.iter().enumerate() {
        add(Source::Overlay(index), overlay.clone());
    }
    // (another player's screen that takes no input is under what the player types and is told)
    for form in forms
        .iter()
        .filter(|form| form.from.is_some() && !form.ui.modal)
    {
        add(Source::Form(form.id), form.ui.clone());
    }
    // The command line sits closest to the bottom edge and the reply stacks above it.
    let mut said_and_typed = Vec::new();
    if let Some(typing) = &text.typing {
        said_and_typed.push((
            Source::Typing,
            lines(
                Anchor::BottomLeft,
                COMMAND_COLOR,
                Color::WHITE,
                std::slice::from_ref(typing),
            ),
        ));
    }
    if !text.messages.is_empty() {
        said_and_typed.push((
            Source::Reply,
            lines(
                Anchor::BottomLeft,
                COMMAND_COLOR,
                REPLY_TEXT,
                &text.messages,
            ),
        ));
    }
    // While a line is being typed they are over the menus, so that a menu open behind does not dim or cover them; else
    // under.
    let over_the_menus = if text.typing.is_some() {
        std::mem::take(&mut said_and_typed)
    } else {
        Vec::new()
    };
    for (source, ui) in said_and_typed {
        add(source, ui);
    }
    for modal in [false, true] {
        for form in forms.iter().filter(|form| {
            form.ui.modal == modal && !form.waits() && (form.from.is_none() || modal)
        }) {
            add(Source::Form(form.id), form.ui.clone());
        }
    }
    for (source, ui) in over_the_menus {
        add(source, ui);
    }
    if let Some(oldest) = questions.first() {
        add(
            Source::Question(PromptId::new(oldest.id.get())),
            question_ui(oldest, questions.len()),
        );
    }
    let mut said: Vec<String> = forms
        .iter()
        .filter(|form| !form.waits())
        .filter_map(|form| form.from.as_ref())
        .map(|sender| sender.line.clone())
        .collect();
    let mut waiting = forms.iter().filter(|form| form.waits());
    if let Some(sender) = waiting.next().and_then(|first| first.from.as_ref()) {
        let more = match waiting.count() {
            0 => String::new(),
            count => format!(" ({count} more)"),
        };
        said.push(format!(
            "{} has a screen for you: press {OPEN_WAITING_SCREEN}{more}",
            sender.name
        ));
    }
    if !said.is_empty() {
        screen
            .banner
            .push(lines(Anchor::Top, SENDER_COLOR, REPLY_TEXT, &said));
    }
    screen
}

impl Screen {
    /// The index of the interface that has the player's input: the last modal one.
    pub fn modal(&self) -> Option<usize> {
        self.uis.iter().rposition(|ui| ui.modal)
    }

    /// What pressing a button of the interface at `index` does.
    fn pressed(&self, index: usize, button: u32) -> Option<ScreenAction> {
        match self.sources.get(index)? {
            Source::Question(question) => Some(ScreenAction::Answer {
                question: *question,
                choice: button,
            }),
            Source::Form(form) => {
                let (version, actions) = self.forms.get(form)?;
                Some(ScreenAction::Form {
                    form: *form,
                    version: *version,
                    action: UiAction::Pressed(actions.get(&button)?.clone()),
                })
            }
            Source::Opened => Some(ScreenAction::Opened {
                action: self.opened.get(&button)?.clone(),
            }),
            Source::Confirm => Some(ScreenAction::Confirm {
                send: button == SEND_BUTTON,
            }),
            _ => None,
        }
    }

    /// What is under a pixel, if anything is: the innermost part, and whose it is.
    pub fn inspected(&self, layout: &Layout, x: i32, y: i32) -> Option<Inspected> {
        let part = layout.part_at(x, y)?;
        let source = *self.sources.get(part.ui)?;
        let area = layout.area_of(part.ui, &part.path)?;
        let written = self
            .traces
            .iter()
            .find(|(traced, _)| *traced == source)
            .and_then(|(_, traced)| {
                Some(Whose::File {
                    screen: traced.screen.clone(),
                    origin: traced.trace.at(&part.path)?.origin.clone(),
                })
            });
        let whose = match (written, source) {
            (Some(written), _) => written,
            (None, Source::Form(_)) => Whose::Script,
            (None, _) => Whose::Code,
        };
        Some(Inspected { whose, area })
    }

    /// What to draw over everything while the window is asked to say: an outline round the part under the pointer, and at
    /// the bottom the words that say whose it is.
    pub fn inspector_draws(
        &self,
        layout: &Layout,
        pointer: (i32, i32),
        size: (i32, i32),
        scale: i32,
    ) -> Vec<ui::Draw> {
        let Some(found) = self.inspected(layout, pointer.0, pointer.1) else {
            return Vec::new();
        };
        let (area, thickness) = (found.area, scale.max(1));
        let bar = |x: i32, y: i32, width: i32, height: i32| ui::Draw::Rect {
            area: ui::Rect {
                x,
                y,
                width,
                height,
            },
            color: INSPECTOR_COLOR,
        };
        let mut draws = vec![
            bar(area.x, area.y, area.width, thickness),
            bar(
                area.x,
                area.y + area.height - thickness,
                area.width,
                thickness,
            ),
            bar(area.x, area.y, thickness, area.height),
            bar(
                area.x + area.width - thickness,
                area.y,
                thickness,
                area.height,
            ),
        ];
        let caption = lines(
            Anchor::Bottom,
            COMMAND_COLOR,
            Color::WHITE,
            &[cut_to(&found.caption(), MAXIMUM_LINE_CHARACTERS)],
        );
        draws.extend(ui::layout(&[caption], size, scale, None).draws);
        draws
    }

    /// Puts the player's open screen of the package's over what the server shows, and under any question of the
    /// server's. `buttons` says what each of its buttons asks for.
    pub fn show_opened(&mut self, ui: Ui, buttons: BTreeMap<u32, String>) {
        let at = self
            .sources
            .iter()
            // (under a line being typed too)
            .position(|source| matches!(source, Source::Question(_) | Source::Typing))
            .unwrap_or(self.sources.len());
        self.sources.insert(at, Source::Opened);
        self.uis.insert(at, ui);
        self.opened = buttons;
    }

    /// Asks, over everything, whether `line` is to be sent: a button of a screen asked for it, and the player sees exactly
    /// what it would send. No number says yes: the key that pressed the button under it, held or pressed again, sends
    /// nothing. Yes is clicked, or chosen with the keyboard and pressed.
    pub fn ask_to_send(&mut self, line: &str) {
        self.sources.push(Source::Confirm);
        self.uis.push(Ui {
            modal: true,
            anchor: Anchor::Center,
            root: Panel {
                title: Some("Run this command?".to_owned()),
                color: QUESTION_COLOR,
                title_color: Color::WHITE,
                border: Color::BORDER,
                direction: Direction::Column,
                children: vec![
                    Node::Label {
                        text: line.to_owned(),
                        color: REPLY_TEXT,
                    },
                    Node::Button {
                        id: KEEP_BUTTON,
                        text: "1) No".to_owned(),
                    },
                    Node::Button {
                        id: SEND_BUTTON,
                        text: "Yes, send it".to_owned(),
                    },
                ],
            },
        });
    }

    /// Lays the screen out for a window of `size` pixels, with the banner on top of everything and a button it hides not
    /// there to be clicked. `taken` is what else is on the window already (the script box).
    pub fn layout(
        &self,
        size: (i32, i32),
        scale: i32,
        focus: Option<u32>,
        taken: &[(Anchor, ui::Rect)],
    ) -> Layout {
        let banner = ui::layout(&self.banner, size, scale, None);
        let areas: Vec<ui::Rect> = banner
            .draws
            .iter()
            .filter_map(|draw| match draw {
                ui::Draw::Rect { area, .. } => Some(*area),
                ui::Draw::Text { .. } => None,
            })
            .collect();
        let mut taken = taken.to_vec();
        if let Some(bottom) = areas.iter().map(|area| area.y + area.height).max() {
            let area = ui::Rect {
                x: 0,
                y: 0,
                width: size.0,
                height: bottom,
            };
            taken.extend(
                [Anchor::TopLeft, Anchor::Top, Anchor::TopRight].map(|anchor| (anchor, area)),
            );
        }
        // A question of the engine's that has the input is laid out by itself, so that nothing else in the middle of the
        // window can push it out of sight, and over everything.
        let question = self.modal().filter(|&index| {
            matches!(
                self.sources.get(index),
                Some(Source::Question(_) | Source::Confirm)
            )
        });
        let mut rest = self.uis.clone();
        if let Some(index) = question {
            // (left in its place as nothing, so that every other button still says which interface it is of)
            rest[index] = Ui {
                modal: false,
                anchor: Anchor::Center,
                root: Panel {
                    title: None,
                    color: Color::BLACK,
                    title_color: Color::WHITE,
                    border: Color::BORDER,
                    direction: Direction::Column,
                    children: Vec::new(),
                },
            };
            rest.truncate(index);
        }
        let mut laid = ui::layout_beside(&rest, size, scale, focus, &taken);
        laid.buttons.retain(|button| {
            let button = button.area;
            !areas.iter().any(|area| {
                button.x < area.x + area.width
                    && area.x < button.x + button.width
                    && button.y < area.y + area.height
                    && area.y < button.y + button.height
            })
        });
        laid.draws.extend(banner.draws);
        if let Some(index) = question {
            let alone = ui::layout(std::slice::from_ref(&self.uis[index]), size, scale, focus);
            laid.draws.extend(alone.draws);
            laid.areas.extend(
                alone
                    .areas
                    .into_iter()
                    .map(|part| ui::PartArea { ui: index, ..part }),
            );
            laid.buttons = alone
                .buttons
                .into_iter()
                .map(|button| ui::ButtonArea {
                    ui: index,
                    ..button
                })
                .collect();
        }
        laid
    }

    /// Leaves out the interfaces whose source `keep` does not want.
    pub fn retain(&mut self, keep: impl Fn(&Source) -> bool) {
        let mut kept = self
            .sources
            .iter()
            .map(&keep)
            .collect::<Vec<_>>()
            .into_iter();
        self.uis.retain(|_| kept.next().unwrap_or(false));
        self.sources.retain(keep);
    }

    /// What a click at a pixel does: presses the button there, if it is one of the interface that has the input.
    pub fn click(&self, layout: &Layout, x: i32, y: i32) -> Option<ScreenAction> {
        let modal = self.modal()?;
        let button = layout.button_at(x, y).filter(|button| button.ui == modal)?;
        self.pressed(modal, button.id)
    }
}

/// What a key means to the interface that has the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKey {
    Next,
    Previous,
    /// Press the button that has the focus.
    Activate,
    /// Put the interface away.
    Dismiss,
    /// Press the button with this place in the interface, counted from 1.
    Number(usize),
}

impl Screen {
    /// What a key does: moves the focus among the buttons of the interface that has the input, or presses one, or puts it
    /// away (only a form can be put away: a question has to be answered). `focus` is the button that has the keyboard focus
    /// and is changed here; it is `None` when none has it.
    pub fn key(&self, focus: &mut Option<u32>, key: ScreenKey) -> Option<ScreenAction> {
        let modal = self.modal()?;
        let ids = self.uis[modal].button_ids();
        match key {
            ScreenKey::Next | ScreenKey::Previous => {
                *focus = next_button(&ids, *focus, key == ScreenKey::Next);
                None
            }
            ScreenKey::Activate => {
                let button = focus.filter(|button| ids.contains(button))?;
                self.pressed(modal, button)
            }
            ScreenKey::Number(number) => {
                if self.sources[modal] == Source::Confirm && number != 1 {
                    return None;
                }
                let button = *ids.get(number.checked_sub(1)?)?;
                *focus = Some(button);
                self.pressed(modal, button)
            }
            ScreenKey::Dismiss => match self.sources[modal] {
                Source::Form(form) => Some(ScreenAction::Form {
                    form,
                    version: self.forms.get(&form)?.0,
                    action: UiAction::Dismissed,
                }),
                Source::Opened => Some(ScreenAction::CloseOpened),
                Source::Confirm => Some(ScreenAction::Confirm { send: false }),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use plugin_host::PromptId as Id;
    use ui::{Direction as Way, Draw, layout};

    use super::*;

    /// A screen of the middle of the window, as tall as a hostile file would make it.
    fn tall(buttons: u32) -> Ui {
        let mut children: Vec<Node> = (0..4).map(|_| Node::Space(64)).collect();
        children.extend((1..=buttons).map(|id| Node::Button {
            id,
            text: "go".to_owned(),
        }));
        Ui {
            modal: true,
            anchor: Anchor::Center,
            root: Panel {
                title: Some("Tall".to_owned()),
                color: Color::BLACK,
                title_color: Color::WHITE,
                border: Color::BORDER,
                direction: Way::Column,
                children,
            },
        }
    }

    #[test]
    fn the_question_before_a_command_is_whole_on_the_window_whatever_else_is_in_the_middle() {
        let line = format!("/say {}", "a".repeat(190));
        for size in [(1280, 720), (320, 180)] {
            let questions = [Prompt {
                id: Id::new(1),
                title: "A question of the server's".to_owned(),
                options: vec!["a".to_owned(); 8],
            }];
            let mut screen = build(
                &questions,
                &[],
                std::slice::from_ref(&tall(0)),
                &ScreenText::default(),
            );
            screen.show_opened(
                tall(2),
                BTreeMap::from([(1, "a".to_owned()), (2, "b".to_owned())]),
            );
            screen.ask_to_send(&line);
            let confirm = screen.modal().expect("the question has the input");
            assert_eq!(screen.sources[confirm], Source::Confirm);
            let laid = screen.layout(size, ui::scale_for_height(size.1 as u32), None, &[]);
            assert_eq!(
                laid.buttons.len(),
                2,
                "{size:?}: nothing under it can be clicked"
            );
            for button in &laid.buttons {
                assert_eq!(button.ui, confirm);
                let area = button.area;
                assert!(
                    area.x >= 0
                        && area.y >= 0
                        && area.x + area.width <= size.0
                        && area.y + area.height <= size.1,
                    "{size:?}: {area:?}"
                );
            }
            // every letter of the line is drawn, and inside the window
            let drawn: String = laid
                .draws
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text { text, y, .. } if *y >= 0 && *y < size.1 => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(
                drawn.matches('a').count() >= 190,
                "{size:?}: the whole line is there to read"
            );
        }
    }

    #[test]
    fn a_number_key_says_no_to_the_question_and_never_yes() {
        let mut screen = Screen::default();
        screen.ask_to_send("/fly");
        let mut focus = None;
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Number(1)),
            Some(ScreenAction::Confirm { send: false })
        );
        assert_eq!(screen.key(&mut None, ScreenKey::Number(2)), None);
        assert_eq!(
            screen.key(&mut None, ScreenKey::Activate),
            None,
            "nothing is chosen yet"
        );
        // moving to it and pressing it is a thing done on purpose
        let mut focus = None;
        screen.key(&mut focus, ScreenKey::Next);
        screen.key(&mut focus, ScreenKey::Next);
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Activate),
            Some(ScreenAction::Confirm { send: true })
        );
    }

    #[test]
    fn a_yes_that_comes_as_soon_as_the_question_does_is_not_taken() {
        let start = std::time::Instant::now();
        let later = |milliseconds| start + std::time::Duration::from_millis(milliseconds);
        let yes = ScreenAction::Confirm { send: true };
        let no = ScreenAction::Confirm { send: false };
        let mut guard = ConfirmGuard::default();
        assert!(!guard.takes(&yes, start), "no question has been seen");
        guard.asked(start);
        assert!(!guard.takes(&yes, later(100)), "a double click");
        assert!(guard.takes(&no, later(100)), "no is always taken");
        assert!(guard.takes(&yes, later(600)));
        guard.gone();
        assert!(!guard.takes(&yes, later(700)));
        // anything but the question's answer is none of its business
        assert!(guard.takes(&ScreenAction::CloseOpened, start));
    }

    fn build_without_overlays(
        questions: &[Prompt],
        forms: &[(FormId, Ui)],
        text: &ScreenText,
    ) -> Screen {
        let forms: Vec<ShownForm> = forms.iter().map(|(id, ui)| shown(*id, ui)).collect();
        build(questions, &forms, &[], text)
    }

    /// A screen of the game's own, drawn as `ui`; its button `n` asks for `bn`.
    fn shown(id: FormId, ui: &Ui) -> ShownForm {
        ShownForm {
            id,
            version: 1,
            from: None,
            actions: ui
                .button_ids()
                .into_iter()
                .map(|button| (button, format!("b{button}")))
                .collect(),
            ui: ui.clone(),
            opened: false,
            next_button: 0,
        }
    }

    fn question(id: u64, title: &str, options: &[&str]) -> Prompt {
        Prompt {
            id: Id::new(id),
            title: title.to_owned(),
            options: options.iter().map(|option| (*option).to_owned()).collect(),
        }
    }

    fn menu(modal: bool, buttons: &[u32]) -> Ui {
        Ui {
            modal,
            anchor: Anchor::Center,
            root: Panel {
                title: Some("menu".to_owned()),
                color: Color::BLACK,
                title_color: Color::WHITE,
                border: Color::BORDER,
                direction: Way::Column,
                children: buttons
                    .iter()
                    .map(|id| Node::Button {
                        id: *id,
                        text: format!("b{id}"),
                    })
                    .collect(),
            },
        }
    }

    /// The press of the button `n` of a screen made by [`shown`].
    fn pressed(button: u32) -> UiAction {
        UiAction::Pressed(format!("b{button}"))
    }

    fn text(status: &[&str], typing: Option<&str>, reply: Option<&str>) -> ScreenText {
        ScreenText {
            status: status.iter().map(|line| (*line).to_owned()).collect(),
            typing: typing.map(str::to_owned),
            messages: reply.into_iter().map(str::to_owned).collect(),
        }
    }

    #[test]
    fn nothing_to_show_is_an_empty_screen_and_each_thing_has_its_place_in_the_order() {
        assert_eq!(
            build_without_overlays(&[], &[], &ScreenText::default()),
            Screen::default()
        );
        let screen = build_without_overlays(
            &[question(4, "Delete?", &["Keep", "Delete"])],
            &[
                (FormId::new(2), menu(true, &[1])),
                (FormId::new(1), menu(false, &[])),
            ],
            &text(&["players 1"], Some("/gamemode"), Some("done")),
        );
        // The status, then the panels of the server before its modals, then what is being typed and its reply over them,
        // then the question.
        assert_eq!(
            screen.sources,
            [
                Source::Status,
                Source::Form(FormId::new(1)),
                Source::Form(FormId::new(2)),
                Source::Typing,
                Source::Reply,
                Source::Question(Id::new(4)),
            ]
        );
        assert_eq!(screen.uis.len(), 6);
        assert_eq!(screen.modal(), Some(5), "the question has the input");
    }

    #[test]
    fn a_question_is_a_modal_panel_with_a_numbered_button_for_each_option_and_says_how_many_wait() {
        let one = build_without_overlays(
            &[question(7, "Delete the level?", &["Keep it", "Delete it"])],
            &[],
            &ScreenText::default(),
        );
        let ui = &one.uis[0];
        assert!(ui.modal);
        assert_eq!(ui.root.title.as_deref(), Some("Delete the level?"));
        let labels: Vec<(u32, &str)> = ui
            .root
            .children
            .iter()
            .filter_map(|node| match node {
                Node::Button { id, text } => Some((*id, text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(labels, [(0, "1) Keep it"), (1, "2) Delete it")]);
        assert_eq!(ui.root.children.len(), 2, "nothing else when none wait");

        let three = build_without_overlays(
            &[
                question(1, "", &["A"]),
                question(2, "second", &["B"]),
                question(3, "third", &["C"]),
            ],
            &[],
            &ScreenText::default(),
        );
        assert_eq!(
            three.sources,
            [Source::Question(Id::new(1))],
            "only the oldest is shown"
        );
        assert_eq!(
            three.uis[0].root.title.as_deref(),
            Some("Question"),
            "an empty title is a plain question"
        );
        assert!(matches!(
            three.uis[0].root.children.last(),
            Some(Node::Label { text, .. }) if text == "2 more waiting"
        ));
    }

    #[test]
    fn text_longer_than_an_interface_allows_is_cut_with_dots_so_that_what_a_server_describes_is_always_allowed()
     {
        // A question (a server's words) is cut at what a description may hold, and passes the check.
        let long = "x".repeat(300);
        let screen =
            build_without_overlays(&[question(1, &long, &[&long])], &[], &ScreenText::default());
        for ui in &screen.uis {
            assert_eq!(ui.check(), Ok(()));
        }
        // The window's own lines are wrapped to the screen by the layout and cut only at a very much longer length.
        let screen = build_without_overlays(&[], &[], &text(&[&long], Some(&long), Some(&long)));
        for ui in &screen.uis {
            let Node::Label { text, .. } = &ui.root.children[0] else {
                panic!("a line of text");
            };
            assert_eq!(text, &long, "300 letters are shown whole");
        }
        let endless = "y".repeat(5000);
        let screen = build_without_overlays(&[], &[], &text(&[&endless], Some(&endless), None));
        for ui in &screen.uis {
            let Node::Label { text, .. } = &ui.root.children[0] else {
                panic!("a line of text");
            };
            assert_eq!(text.chars().count(), 2000);
            assert!(text.ends_with("..."));
        }
    }

    /// The text drawn, with where each line starts.
    fn drawn_text(laid: &ui::Layout) -> Vec<(i32, i32, String)> {
        laid.draws
            .iter()
            .filter_map(|draw| match draw {
                ui::Draw::Text { x, y, text, .. } => Some((*x, *y, text.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_long_reply_and_long_coordinates_are_wrapped_to_the_screen_and_lose_nothing() {
        let places = "places: voxunami_cave:planet, moons:moon, base_blocks:great_river_narrowest, base_blocks:great_river_widest. /tp PLACE goes to the ground of a body nearest to you, or in view of a landmark; /tp PLACE LATITUDE LONGITUDE and /tp PLACE X Y Z (in the body's own axes) say where on a body; /tp X Y Z goes to coordinates of the level you are in";
        let coordinates = ["x", "y", "z"]
            .map(|axis| {
                format!(
                    "{axis}{}0x1fffffffffffffffffffffffffffff",
                    ui::NO_BREAK_SPACE
                )
            })
            .join(" ");
        let status = format!("players 1 | {coordinates}");
        let screen = build_without_overlays(&[], &[], &text(&[&status], None, Some(places)));
        // A window 1280 wide and 720 high draws at scale 2: 614 units of text, 76 letters.
        let (width, height, scale) = (1280, 720, 2);
        let laid = layout(&screen.uis, (width, height), scale, None);
        let drawn = drawn_text(&laid);
        for (x, y, line) in &drawn {
            assert!(line.chars().count() <= 76, "{line:?}");
            assert!(
                x + line.chars().count() as i32 * 8 * scale <= width,
                "{line:?} runs off the right"
            );
            assert!(
                *y >= 0 && y + 8 * scale <= height,
                "{line:?} runs off the top or bottom"
            );
        }
        let said: Vec<&str> = drawn.iter().map(|(_, _, line)| line.as_str()).collect();
        // Everything that was said is there, in order, once.
        let all = said.join(" ");
        assert!(all.contains("players 1 |"), "{all}");
        assert!(all.contains(places), "{all}");
        // The coordinates are on lines whole: a letter is never the last thing on a line.
        let status_lines: Vec<&&str> = said
            .iter()
            .filter(|line| !places.contains(**line))
            .collect();
        assert!(status_lines.len() >= 2, "{status_lines:?}");
        for line in &status_lines {
            assert!(
                !line.ends_with(" x") && !line.ends_with(" y") && !line.ends_with(" z"),
                "{line:?}"
            );
        }
    }

    #[test]
    fn a_click_presses_a_button_of_the_interface_that_has_the_input_and_of_no_other() {
        let screen = build_without_overlays(
            &[question(5, "Q", &["Yes", "No"])],
            &[(FormId::new(3), menu(true, &[10, 11]))],
            &ScreenText::default(),
        );
        let laid = layout(&screen.uis, (800, 600), 2, None);
        // The question is topmost: its buttons answer; the form's, though drawn, do not.
        let buttons: Vec<_> = laid.buttons.iter().collect();
        assert_eq!(buttons.len(), 4);
        for button in &buttons {
            let (x, y) = (button.area.x + 1, button.area.y + 1);
            let action = screen.click(&laid, x, y);
            if button.ui == 1 {
                assert_eq!(
                    action,
                    Some(ScreenAction::Answer {
                        question: Id::new(5),
                        choice: button.id
                    })
                );
            } else {
                assert_eq!(action, None, "a form beneath the question takes no clicks");
            }
        }
        // A click that is on nothing does nothing.
        assert_eq!(screen.click(&laid, 0, 0), None);
    }

    #[test]
    fn a_click_on_a_form_that_has_the_input_presses_its_button() {
        let screen = build_without_overlays(
            &[],
            &[(FormId::new(3), menu(true, &[10, 11]))],
            &ScreenText::default(),
        );
        let laid = layout(&screen.uis, (800, 600), 1, None);
        let second = laid.buttons.iter().find(|button| button.id == 11).unwrap();
        assert_eq!(
            screen.click(&laid, second.area.x, second.area.y),
            Some(ScreenAction::Form {
                form: FormId::new(3),
                version: 1,
                action: pressed(11)
            })
        );
        // Nothing modal: a click presses nothing, whatever is under it.
        let free = build_without_overlays(
            &[],
            &[(FormId::new(3), menu(false, &[]))],
            &text(&["x"], None, None),
        );
        let laid = layout(&free.uis, (800, 600), 1, None);
        assert_eq!(free.click(&laid, 5, 5), None);
        assert_eq!(free.modal(), None);
    }

    #[test]
    fn the_keyboard_moves_the_focus_round_the_buttons_and_presses_the_one_that_has_it() {
        let screen = build_without_overlays(
            &[],
            &[(FormId::new(3), menu(true, &[10, 11, 12]))],
            &ScreenText::default(),
        );
        let mut focus = None;
        let form = |action| {
            Some(ScreenAction::Form {
                form: FormId::new(3),
                version: 1,
                action,
            })
        };
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Activate),
            None,
            "nothing has the focus yet"
        );
        assert_eq!(screen.key(&mut focus, ScreenKey::Next), None);
        assert_eq!(focus, Some(10));
        screen.key(&mut focus, ScreenKey::Next);
        screen.key(&mut focus, ScreenKey::Next);
        screen.key(&mut focus, ScreenKey::Next);
        assert_eq!(focus, Some(10), "round the end");
        screen.key(&mut focus, ScreenKey::Previous);
        assert_eq!(focus, Some(12));
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Activate),
            form(pressed(12))
        );
        // A number presses the button in that place and gives it the focus.
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Number(2)),
            form(pressed(11))
        );
        assert_eq!(focus, Some(11));
        assert_eq!(screen.key(&mut focus, ScreenKey::Number(0)), None);
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Number(4)),
            None,
            "there is no fourth button"
        );
        // Escape puts a form away.
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Dismiss),
            form(UiAction::Dismissed)
        );
        // A focus on a button that has gone is not pressed.
        let mut stale = Some(99);
        assert_eq!(screen.key(&mut stale, ScreenKey::Activate), None);
    }

    #[test]
    fn a_question_has_to_be_answered_escape_does_not_put_it_away() {
        let screen = build_without_overlays(
            &[question(5, "Q", &["Yes", "No"])],
            &[],
            &ScreenText::default(),
        );
        let mut focus = None;
        assert_eq!(screen.key(&mut focus, ScreenKey::Dismiss), None);
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Number(2)),
            Some(ScreenAction::Answer {
                question: Id::new(5),
                choice: 1
            })
        );
    }

    #[test]
    fn with_nothing_modal_no_key_does_anything() {
        let screen = build_without_overlays(
            &[],
            &[(FormId::new(1), menu(false, &[]))],
            &text(&["a"], None, None),
        );
        let mut focus = None;
        for key in [
            ScreenKey::Next,
            ScreenKey::Previous,
            ScreenKey::Activate,
            ScreenKey::Dismiss,
            ScreenKey::Number(1),
        ] {
            assert_eq!(screen.key(&mut focus, key), None);
        }
        assert_eq!(focus, None);
    }

    #[test]
    fn the_status_is_at_the_top_left_and_the_command_line_at_the_bottom_with_the_reply_above_it() {
        let screen =
            build_without_overlays(&[], &[], &text(&["players 1"], Some("/ho"), Some("ok")));
        let laid = layout(&screen.uis, (800, 600), 1, None);
        let borders: Vec<ui::Rect> = laid
            .draws
            .iter()
            .filter_map(|draw| match draw {
                Draw::Rect { area, color } if *color == ui::BORDER_COLOR => Some(*area),
                _ => None,
            })
            .collect();
        assert_eq!(borders.len(), 3);
        let (status, typing, reply) = (borders[0], borders[1], borders[2]);
        assert_eq!((status.x, status.y), (8, 8));
        assert_eq!(typing.x, 8);
        assert_eq!(typing.y + typing.height, 600 - 8, "on the bottom margin");
        assert!(
            reply.y + reply.height < typing.y,
            "the reply is above what is typed"
        );
    }

    #[test]
    fn the_panels_of_client_plugins_come_after_the_status_before_the_command_line_and_take_no_input()
     {
        let hotbar = Ui {
            modal: false,
            anchor: Anchor::Bottom,
            root: Panel {
                title: None,
                color: Color::BLACK,
                title_color: Color::WHITE,
                border: Color::BORDER,
                direction: Way::Row,
                children: vec![Node::Button {
                    id: 4,
                    text: "a button that does nothing".to_owned(),
                }],
            },
        };
        let screen = build(
            &[],
            &[],
            &[hotbar.clone(), hotbar],
            &text(&["players 1"], Some("/x"), None),
        );
        assert_eq!(
            screen.sources,
            [
                Source::Status,
                Source::Overlay(0),
                Source::Overlay(1),
                Source::Typing
            ]
        );
        // Nothing modal: clicks and keys reach none of them.
        assert_eq!(screen.modal(), None);
        let laid = layout(&screen.uis, (800, 600), 1, None);
        let button = &laid.buttons[0];
        assert_eq!(
            screen.click(&laid, button.area.x + 1, button.area.y + 1),
            None
        );
        let mut focus = None;
        assert_eq!(screen.key(&mut focus, ScreenKey::Number(1)), None);
    }

    /// The message that shows buttons asking for these, as another player's when `from` names one.
    fn show(id: u64, version: u32, actions: &[&str], from: Option<&str>) -> UiShow {
        UiShow {
            id: FormId::new(id),
            version,
            screen: ui::Screen {
                root: ui::Section {
                    children: actions
                        .iter()
                        .map(|action| {
                            ui::PartKind::Button {
                                text: ui::Text::plain(*action),
                                action: (*action).to_owned(),
                            }
                            .into()
                        })
                        .collect(),
                    ..ui::Section::default()
                },
                ..ui::Screen::default()
            },
            from: from.map(|name| Sender {
                name: name.to_owned(),
                line: format!("From {name}. Its buttons may use: nothing"),
            }),
        }
    }

    fn banner_lines(screen: &Screen) -> Vec<String> {
        screen
            .banner
            .iter()
            .flat_map(|ui| &ui.root.children)
            .map(|node| match node {
                Node::Label { text, .. } => text.clone(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn black(_: &NamespacedId) -> Color {
        Color::BLACK
    }

    #[test]
    fn another_players_screen_waits_behind_a_line_until_it_is_opened() {
        let mut form = ShownForm::new(
            show(1, 1, &["go"], Some("Alex")),
            &Styles::default(),
            &black,
        );
        assert!(form.waits());
        let screen = build(
            &[],
            std::slice::from_ref(&form),
            &[],
            &ScreenText::default(),
        );
        assert_eq!(screen.sources, []);
        assert_eq!(screen.modal(), None, "it takes no key and no click");
        assert_eq!(
            banner_lines(&screen),
            ["Alex has a screen for you: press O"]
        );
        assert_eq!(screen.key(&mut None, ScreenKey::Number(1)), None);
        let two = [
            form.clone(),
            ShownForm::new(show(2, 1, &["x"], Some("Sam")), &Styles::default(), &black),
        ];
        let screen = build(&[], &two, &[], &ScreenText::default());
        assert_eq!(
            banner_lines(&screen),
            ["Alex has a screen for you: press O (1 more)"]
        );
        form.opened = true;
        let screen = build(
            &[],
            std::slice::from_ref(&form),
            &[],
            &ScreenText::default(),
        );
        assert_eq!(screen.sources, [Source::Form(FormId::new(1))]);
        assert_eq!(screen.modal(), Some(0));
        // the screen as it is, and whose it is outside it
        assert_eq!(screen.uis[0], form.ui);
        assert_eq!(
            banner_lines(&screen),
            ["From Alex. Its buttons may use: nothing"]
        );
        assert_eq!(
            screen.key(&mut None, ScreenKey::Number(1)),
            Some(ScreenAction::Form {
                form: FormId::new(1),
                version: 1,
                action: UiAction::Pressed("go".to_owned())
            })
        );
    }

    #[test]
    fn a_screen_with_nothing_to_press_and_ones_own_do_not_wait() {
        let quiet = ShownForm::new(show(1, 1, &[], Some("Alex")), &Styles::default(), &black);
        assert!(!quiet.waits());
        let own = ShownForm::new(show(2, 1, &["go"], None), &Styles::default(), &black);
        assert!(!own.waits());
        // one that grows a button waits then, though it was on the screen before
        let mut grown = quiet.clone();
        grown.replace(
            show(1, 2, &["go"], Some("Alex")),
            &Styles::default(),
            &black,
        );
        assert!(grown.waits());
        // and one that was opened stays open while it takes input, and is not once it has stopped
        grown.opened = true;
        grown.replace(
            show(1, 3, &["go", "stop"], Some("Alex")),
            &Styles::default(),
            &black,
        );
        assert!(!grown.waits());
        grown.replace(show(1, 4, &[], Some("Alex")), &Styles::default(), &black);
        grown.replace(
            show(1, 5, &["go"], Some("Alex")),
            &Styles::default(),
            &black,
        );
        assert!(grown.waits());
    }

    #[test]
    fn the_keyboards_place_stays_on_what_a_button_asks_for_through_a_new_edition() {
        let mut form = ShownForm::new(show(1, 1, &["a", "b"], None), &Styles::default(), &black);
        let mut focus = None;
        let screen = build(
            &[],
            std::slice::from_ref(&form),
            &[],
            &ScreenText::default(),
        );
        screen.key(&mut focus, ScreenKey::Next);
        screen.key(&mut focus, ScreenKey::Next);
        // a button comes before the two, and the one with the focus keeps it
        form.replace(
            show(1, 2, &["new", "a", "b"], None),
            &Styles::default(),
            &black,
        );
        let screen = build(
            &[],
            std::slice::from_ref(&form),
            &[],
            &ScreenText::default(),
        );
        assert_eq!(
            screen.key(&mut focus, ScreenKey::Activate),
            Some(ScreenAction::Form {
                form: FormId::new(1),
                version: 2,
                action: UiAction::Pressed("b".to_owned())
            })
        );
        // a button that has gone takes the focus with it, and no other inherits it
        form.replace(show(1, 3, &["new", "a"], None), &Styles::default(), &black);
        let screen = build(
            &[],
            std::slice::from_ref(&form),
            &[],
            &ScreenText::default(),
        );
        assert_eq!(screen.key(&mut focus, ScreenKey::Activate), None);
    }

    #[test]
    fn however_tall_another_players_screen_is_whose_it_is_stays_in_sight_over_it() {
        let mut message = show(1, 1, &["go"], Some("Alex"));
        for _ in 0..40 {
            message
                .screen
                .root
                .children
                .push(ui::PartKind::Space(64).into());
        }
        for place in ui::Place::ALL {
            message.screen.place = place;
            let mut form = ShownForm::new(message.clone(), &Styles::default(), &black);
            form.opened = true;
            let screen = build(
                &[],
                std::slice::from_ref(&form),
                &[],
                &ScreenText::default(),
            );
            let laid = screen.layout((320, 180), 1, None, &[]);
            let line = laid
                .draws
                .iter()
                .rposition(
                    |draw| matches!(draw, Draw::Text { text, .. } if text.starts_with("From")),
                )
                .expect("the line is drawn");
            let Draw::Text { x, y, .. } = &laid.draws[line] else {
                unreachable!()
            };
            assert!(
                (0..320).contains(x) && (0..180).contains(y),
                "{place:?} {x} {y}"
            );
            assert!(
                laid.draws[line..]
                    .iter()
                    .all(|draw| !matches!(draw, Draw::Text { text, .. } if text == "go")),
                "{place:?}: nothing of the screen is drawn after the line"
            );
        }
    }

    #[test]
    fn another_players_readout_is_under_what_the_player_types() {
        let readout = ShownForm::new(show(1, 1, &[], Some("Alex")), &Styles::default(), &black);
        let screen = build(
            &[],
            std::slice::from_ref(&readout),
            &[],
            &text(&[], Some("/screen dismiss"), None),
        );
        assert_eq!(
            screen.sources,
            [Source::Form(FormId::new(1)), Source::Typing]
        );
    }

    /// A screen of a pack's of one panel with two labels, written as the file `pack:menu` says.
    fn traced_menu() -> (Ui, Traced) {
        let label = |text: &str| Node::Label {
            text: text.to_owned(),
            color: Color::WHITE,
        };
        let origin = |path: &str, rows: &[usize]| ui::Origin {
            path: path.to_owned(),
            rows: rows.to_vec(),
        };
        let leaf = |path: &str, rows: &[usize]| ui::Trace {
            origin: origin(path, rows),
            children: Vec::new(),
        };
        let ui = Ui {
            modal: false,
            anchor: Anchor::Center,
            root: Panel {
                title: None,
                color: Color::BLACK,
                title_color: Color::WHITE,
                border: Color::BORDER,
                direction: Way::Column,
                children: vec![label("one"), label("two")],
            },
        };
        let trace = ui::Trace {
            origin: origin("", &[]),
            children: vec![
                leaf("children[0].children[0]", &[2]),
                leaf("children[1]", &[]),
            ],
        };
        (
            ui,
            Traced {
                screen: "pack:menu".parse().unwrap(),
                trace,
            },
        )
    }

    #[test]
    fn what_is_under_the_pointer_is_said_by_its_file_its_place_and_its_rows() {
        let (menu, traced) = traced_menu();
        let mut screen = build(
            &[],
            &[],
            std::slice::from_ref(&menu),
            &ScreenText::default(),
        );
        screen.traces.push((Source::Overlay(0), traced));
        let laid = screen.layout((640, 360), 1, None, &[]);
        let first = laid.area_of(0, &[0]).unwrap();
        let found = screen.inspected(&laid, first.x, first.y).unwrap();
        assert_eq!(found.caption(), "pack:menu children[0].children[0] (row 2)");
        assert_eq!(found.area, first);
        let second = laid.area_of(0, &[1]).unwrap();
        assert_eq!(
            screen
                .inspected(&laid, second.x, second.y)
                .unwrap()
                .caption(),
            "pack:menu children[1]"
        );
        let whole = laid.area_of(0, &[]).unwrap();
        assert_eq!(
            screen.inspected(&laid, whole.x, whole.y).unwrap().caption(),
            "pack:menu (the screen itself)"
        );
        assert_eq!(screen.inspected(&laid, 0, 0), None, "nothing is there");
    }

    #[test]
    fn rows_of_repeats_inside_repeats_are_said_outermost_first() {
        let found = Inspected {
            whose: Whose::File {
                screen: "pack:menu".parse().unwrap(),
                origin: ui::Origin {
                    path: "children[0].children[0]".to_owned(),
                    rows: vec![1, 4],
                },
            },
            area: ui::Rect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
        };
        assert_eq!(
            found.caption(),
            "pack:menu children[0].children[0] (row 1, then row 4)"
        );
    }

    #[test]
    fn what_no_file_made_is_said_to_be_the_games_or_a_scripts() {
        let (menu, traced) = traced_menu();
        // a screen a script shows, a line of the window's own, and a panel of a plugin's, none traced to a file
        let script = shown(FormId::new(7), &menu);
        let mut screen = build(
            &[],
            &[script],
            std::slice::from_ref(&menu),
            &text(&["where"], None, None),
        );
        // (the traced screen is taken to be of the overlay)
        let overlay = screen
            .sources
            .iter()
            .position(|source| *source == Source::Overlay(0))
            .unwrap();
        let laid = screen.layout((1280, 720), 1, None, &[]);
        let whose_at = |screen: &Screen, ui: usize| {
            let area = laid.area_of(ui, &[]).unwrap();
            screen.inspected(&laid, area.x, area.y).unwrap().whose
        };
        let form = screen
            .sources
            .iter()
            .position(|source| matches!(source, Source::Form(_)))
            .unwrap();
        let status = screen
            .sources
            .iter()
            .position(|source| *source == Source::Status)
            .unwrap();
        assert_eq!(whose_at(&screen, form), Whose::Script);
        assert_eq!(whose_at(&screen, status), Whose::Code);
        assert_eq!(whose_at(&screen, overlay), Whose::Code, "no trace was kept");
        screen.traces.push((Source::Overlay(0), traced));
        assert!(matches!(whose_at(&screen, overlay), Whose::File { .. }));
        // a trace that does not match what was drawn is not believed
        screen.traces[0].1.trace.children.clear();
        let first = laid.area_of(overlay, &[0]).unwrap();
        assert_eq!(
            screen.inspected(&laid, first.x, first.y).unwrap().whose,
            Whose::Code
        );
    }

    #[test]
    fn the_outline_is_round_the_part_and_the_words_are_over_everything_and_nothing_is_drawn_for_nothing()
     {
        let (menu, traced) = traced_menu();
        let mut screen = build(
            &[],
            &[],
            std::slice::from_ref(&menu),
            &ScreenText::default(),
        );
        screen.traces.push((Source::Overlay(0), traced));
        let laid = screen.layout((640, 360), 2, None, &[]);
        let second = laid.area_of(0, &[1]).unwrap();
        let draws = screen.inspector_draws(&laid, (second.x, second.y), (640, 360), 2);
        // four edges, two pixels thick at this scale, enclosing exactly the part
        let edges: Vec<ui::Rect> = draws
            .iter()
            .filter_map(|draw| match draw {
                Draw::Rect { area, color } if *color == INSPECTOR_COLOR => Some(*area),
                _ => None,
            })
            .collect();
        assert_eq!(edges.len(), 4);
        assert!(edges.iter().all(|edge| edge.width == 2 || edge.height == 2));
        assert_eq!(edges.iter().map(|edge| edge.x).min(), Some(second.x));
        assert_eq!(
            edges.iter().map(|edge| edge.x + edge.width).max(),
            Some(second.x + second.width)
        );
        assert_eq!(edges.iter().map(|edge| edge.y).min(), Some(second.y));
        assert_eq!(
            edges.iter().map(|edge| edge.y + edge.height).max(),
            Some(second.y + second.height),
            "the outline is inside the part, not round it"
        );
        assert!(draws.iter().any(
            |draw| matches!(draw, Draw::Text { text, .. } if text == "pack:menu children[1]")
        ));
        assert!(
            screen
                .inspector_draws(&laid, (0, 0), (640, 360), 2)
                .is_empty()
        );
    }

    #[test]
    fn a_question_over_a_traced_screen_is_found_as_the_questions_and_not_the_screens() {
        let (menu, traced) = traced_menu();
        let questions = [question(1, "Sure?", &["yes", "no"])];
        let mut screen = build(
            &questions,
            &[],
            std::slice::from_ref(&menu),
            &ScreenText::default(),
        );
        screen.traces.push((Source::Overlay(0), traced));
        let asked = screen
            .sources
            .iter()
            .position(|source| matches!(source, Source::Question(_)))
            .unwrap();
        // (a question that has the input is laid out by itself, over everything)
        let laid = screen.layout((640, 360), 1, None, &[]);
        let button = laid.buttons[0];
        assert_eq!(button.ui, asked);
        let found = screen
            .inspected(&laid, button.area.x, button.area.y)
            .expect("the button is a part");
        assert_eq!(found.whose, Whose::Code);
        assert_eq!(
            laid.part_at(button.area.x, button.area.y).unwrap().ui,
            asked
        );
    }

    #[test]
    fn two_screens_of_files_are_each_told_by_their_own_file() {
        let (menu, first) = traced_menu();
        let (other, mut second) = traced_menu();
        second.screen = "pack:other".parse().unwrap();
        let mut screen = build(
            &[],
            &[],
            &[
                menu,
                Ui {
                    anchor: Anchor::Top,
                    ..other
                },
            ],
            &ScreenText::default(),
        );
        screen.traces.push((Source::Overlay(0), first));
        screen.traces.push((Source::Overlay(1), second));
        let laid = screen.layout((640, 360), 1, None, &[]);
        for (ui, name) in [(0, "pack:menu"), (1, "pack:other")] {
            let area = laid.area_of(ui, &[1]).unwrap();
            let found = screen.inspected(&laid, area.x, area.y).unwrap();
            assert_eq!(found.caption(), format!("{name} children[1]"));
        }
    }

    #[test]
    fn while_a_line_is_typed_it_and_the_replies_are_drawn_over_the_menu_that_still_has_the_input() {
        let forms = [shown(FormId::new(1), &tall(1))];
        let typed = text(&["players 1"], Some("hello"), Some("a reply"));
        let mut screen = build(&[], &forms, &[], &typed);
        screen.show_opened(tall(1), BTreeMap::from([(1, "a".to_owned())]));
        assert_eq!(
            screen.sources,
            [
                Source::Status,
                Source::Form(FormId::new(1)),
                Source::Opened,
                Source::Typing,
                Source::Reply,
            ]
        );
        assert_eq!(screen.modal(), Some(2), "the menu has the input as before");
        // a question of the engine's or the server's stays over what is typed
        let asked = [question(1, "Sure?", &["yes"])];
        let mut screen = build(&asked, &[], &[], &typed);
        screen.show_opened(tall(1), BTreeMap::new());
        screen.ask_to_send("/fly");
        assert_eq!(
            screen.sources[1..],
            [
                Source::Opened,
                Source::Typing,
                Source::Reply,
                Source::Question(PromptId::new(1)),
                Source::Confirm,
            ]
        );
        // with nothing being typed the replies are under the menu, as before
        let quiet = text(&[], None, Some("a reply"));
        let mut screen = build(&[], &forms, &[], &quiet);
        screen.show_opened(tall(1), BTreeMap::new());
        assert_eq!(
            screen.sources,
            [Source::Reply, Source::Form(FormId::new(1)), Source::Opened]
        );
    }
}
