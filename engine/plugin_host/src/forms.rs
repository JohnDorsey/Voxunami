//! Showing a player an interface: a [`ui::Screen`] the server holds, which the player's client draws, and what the player
//! does with it, back.
//!
//! A plugin shows a screen with [`crate::Context::show_ui`] and hears what the player presses as the event [`UiResponded`];
//! a script shows one with `server.screens` (`docs/specs/screens-spec.md`). A screen stays until its owner changes or closes
//! it, the player puts it away, or the player leaves. The engine keeps which screens are open for whom, so that only the
//! player a screen was shown to can respond to it, and only with a button it has that has not changed since they saw it;
//! anything else is ignored.
//!
//! A screen with a button (or that says so) takes the player's input: the mouse is freed and the world stops hearing keys.
//! One from another player waits until the player opens it.
//!
//! The three messages are the engine's own, so every game's clients can draw a screen with no plugin of their own, and a
//! recording shows it.

use std::collections::BTreeMap;

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use namespaced_id::NamespacedId;
use protocol::{ClientId, Message};
use ui::{Screen, ScreenError};

use crate::scripts::Owner;

/// How many screens of the game's own plugins may be open for one player at once.
pub const MAXIMUM_FORMS_PER_PLAYER: usize = 8;
/// How many screens a player may have up of their own scripts.
pub const MAXIMUM_OWN_SCREENS: usize = 4;
/// How many screens other players may have up for one player, all of them together.
pub const MAXIMUM_SCREENS_OF_OTHERS: usize = 4;
/// And how many of those may be one other player's.
pub const MAXIMUM_SCREENS_OF_ONE_OTHER: usize = 2;
/// The ticks that must pass between two presses a player makes on screens of scripts.
pub const TICKS_BETWEEN_PRESSES: u64 = 5;
/// The longest line under a screen that says whose it is and what its buttons may use, in bytes.
pub const MAXIMUM_SENDER_LINE: usize = 600;

fn kind(text: &str) -> NamespacedId {
    text.parse().expect("constant identifier is valid")
}

/// Which screen. Numbered from 1 in the order they are shown, and not used again while the server runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FormId(u64);

impl FormId {
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for FormId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// Why a screen could not be shown or changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FormError {
    #[error(transparent)]
    Refused(#[from] ScreenError),
    #[error("a player has at most {MAXIMUM_FORMS_PER_PLAYER} forms open")]
    TooManyForms,
    #[error("you have {MAXIMUM_OWN_SCREENS} screens up already: close one")]
    TooManyOwnScreens,
    #[error(
        "that player has as many screens from others as they may: {MAXIMUM_SCREENS_OF_OTHERS}, and {MAXIMUM_SCREENS_OF_ONE_OTHER} of one player's"
    )]
    TooManyScreensOfOthers,
    #[error("there is no such player to show it to")]
    NotConnected,
    #[error("that form is not open for that player")]
    NotOpen,
}

/// What a player did with a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// Pressed the button that asks for this.
    Pressed(String),
    /// Put the screen away (Esc). Only one that takes input can be.
    Dismissed,
}

/// Whose a screen is, when it is another player's: what the client says of it, outside the screen itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    /// Who, as the client names them while the screen waits to be opened.
    pub name: String,
    /// The line under the screen: whose it is and what its buttons may use.
    pub line: String,
}

/// Server to client: show this screen, or replace the screen with this number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiShow {
    pub id: FormId,
    /// Which edition of the screen this is, counted from 1; a press says which it was made on.
    pub version: u32,
    pub screen: Screen,
    pub from: Option<Sender>,
}

impl Message for UiShow {
    fn kind() -> NamespacedId {
        kind("engine:ui_show")
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_varint(self.id.get());
        writer.write_varint(u64::from(self.version));
        match &self.from {
            Some(sender) => {
                writer.write_u8(1);
                writer.write_string(&sender.name);
                writer.write_string(&sender.line);
            }
            None => writer.write_u8(0),
        }
        self.screen.encode(&mut writer);
        writer.into_bytes()
    }

    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let id = FormId::new(reader.read_varint()?);
        let version = read_version(&mut reader)?;
        let from = match reader.read_u8()? {
            0 => None,
            1 => {
                let name = reader.read_string()?.to_owned();
                let line = reader.read_string()?.to_owned();
                if name.len() > MAXIMUM_SENDER_LINE || line.len() > MAXIMUM_SENDER_LINE {
                    return Err(DecodeError::Invalid("the line under a screen is too long"));
                }
                Some(Sender { name, line })
            }
            _ => return Err(DecodeError::Invalid("a flag is neither 0 nor 1")),
        };
        let screen = Screen::decode(&mut reader)?;
        reader.finish()?;
        Ok(Self {
            id,
            version,
            screen,
            from,
        })
    }

    fn samples() -> Vec<Self> {
        use ui::{Fraction, PartKind, Section, Style, Text};
        let button = |action: &str, text: &str| {
            PartKind::Button {
                text: Text::plain(text),
                action: action.to_owned(),
            }
            .into()
        };
        vec![
            Self {
                id: FormId::new(1),
                version: 1,
                screen: Screen {
                    root: Section {
                        title: Some(Text::plain("Delete the level?")),
                        children: vec![button("keep", "Keep it"), button("delete", "Delete it")],
                        ..Section::default()
                    },
                    ..Screen::default()
                },
                from: None,
            },
            Self {
                id: FormId::new(300),
                version: 70_000,
                screen: Screen {
                    root: Section {
                        children: vec![
                            PartKind::Bar {
                                fraction: Fraction::Permille(640),
                                width: 10,
                                style: Style::Bad,
                            }
                            .into(),
                        ],
                        ..Section::default()
                    },
                    ..Screen::default()
                },
                from: Some(Sender {
                    name: "Alex".to_owned(),
                    line: "From Alex. It has no buttons.".to_owned(),
                }),
            },
        ]
    }
}

fn read_version(reader: &mut ByteReader<'_>) -> Result<u32, DecodeError> {
    u32::try_from(reader.read_varint()?).map_err(|_| DecodeError::Invalid("a version is too large"))
}

/// Server to client: a form is over (closed by the plugin or dismissed), so the client stops showing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiClose(pub FormId);

impl Message for UiClose {
    fn kind() -> NamespacedId {
        kind("engine:ui_close")
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_varint(self.0.get());
        writer.into_bytes()
    }

    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let id = FormId::new(reader.read_varint()?);
        reader.finish()?;
        Ok(Self(id))
    }

    fn samples() -> Vec<Self> {
        vec![Self(FormId::new(1)), Self(FormId::new(1 << 40))]
    }
}

/// Client to server: what the player did with a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiResponse {
    pub id: FormId,
    /// The edition of the screen the player had when they did it.
    pub version: u32,
    pub action: UiAction,
}

impl Message for UiResponse {
    fn kind() -> NamespacedId {
        kind("engine:ui_response")
    }

    fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        writer.write_varint(self.id.get());
        writer.write_varint(u64::from(self.version));
        match &self.action {
            UiAction::Pressed(action) => {
                writer.write_u8(0);
                writer.write_string(action);
            }
            UiAction::Dismissed => writer.write_u8(1),
        }
        writer.into_bytes()
    }

    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(payload);
        let id = FormId::new(reader.read_varint()?);
        let version = read_version(&mut reader)?;
        let action = match reader.read_u8()? {
            0 => {
                let action = reader.read_string()?;
                if !ui::is_name(action) {
                    return Err(DecodeError::Invalid("an action is not a name"));
                }
                UiAction::Pressed(action.to_owned())
            }
            1 => UiAction::Dismissed,
            _ => return Err(DecodeError::Invalid("an action is not one that is known")),
        };
        reader.finish()?;
        Ok(Self {
            id,
            version,
            action,
        })
    }

    fn samples() -> Vec<Self> {
        vec![
            Self {
                id: FormId::new(1),
                version: 1,
                action: UiAction::Pressed("keep".to_owned()),
            },
            Self {
                id: FormId::new(70_000),
                version: 1 << 20,
                action: UiAction::Pressed("a_longer_name_2".to_owned()),
            },
            Self {
                id: FormId::new(3),
                version: 2,
                action: UiAction::Dismissed,
            },
        ]
    }
}

/// Whose a screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FormOwner {
    /// A plugin of the game.
    Game,
    /// A script, of this player or of the console.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "scripts show screens in the next step")
    )]
    Script(Owner),
}

/// What the engine remembers of a screen that is open.
#[derive(Debug)]
pub(crate) struct Open {
    pub(crate) owner: FormOwner,
    pub(crate) screen: Screen,
    pub(crate) from: Option<Sender>,
    pub(crate) version: u32,
    /// For each button, the edition since which what the player sees of it has been the same.
    since: BTreeMap<String, u32>,
}

/// The screens that are open, and the numbering of them.
#[derive(Debug, Default)]
pub(crate) struct Forms {
    last: u64,
    open: BTreeMap<(ClientId, FormId), Open>,
    /// When each player last pressed a button of a script's screen, by the time of the world.
    pressed: BTreeMap<ClientId, u64>,
}

impl Forms {
    fn of(&self, client: ClientId) -> impl Iterator<Item = &Open> {
        self.open
            .range((client, FormId(0))..=(client, FormId(u64::MAX)))
            .map(|(_, open)| open)
    }

    /// Whether `client`, who is `viewer`, may have one more screen of `owner`'s.
    fn room_for(&self, client: ClientId, viewer: Owner, owner: FormOwner) -> Result<(), FormError> {
        let count = |matches: &dyn Fn(FormOwner) -> bool| {
            self.of(client).filter(|open| matches(open.owner)).count()
        };
        match owner {
            FormOwner::Game => {
                if count(&|other| other == FormOwner::Game) >= MAXIMUM_FORMS_PER_PLAYER {
                    return Err(FormError::TooManyForms);
                }
            }
            FormOwner::Script(script) if script == viewer => {
                if count(&|other| other == owner) >= MAXIMUM_OWN_SCREENS {
                    return Err(FormError::TooManyOwnScreens);
                }
            }
            FormOwner::Script(_) => {
                let of_others =
                    count(&|other| matches!(other, FormOwner::Script(other) if other != viewer));
                if of_others >= MAXIMUM_SCREENS_OF_OTHERS
                    || count(&|other| other == owner) >= MAXIMUM_SCREENS_OF_ONE_OTHER
                {
                    return Err(FormError::TooManyScreensOfOthers);
                }
            }
        }
        Ok(())
    }

    /// Records a screen shown to `client` and numbers it, if the client may have another. The screen must be filled.
    pub(crate) fn show(
        &mut self,
        (client, viewer): (ClientId, Owner),
        owner: FormOwner,
        screen: Screen,
        from: Option<Sender>,
    ) -> Result<FormId, FormError> {
        screen.check()?;
        screen.filled(&BTreeMap::new())?;
        self.room_for(client, viewer, owner)?;
        self.last += 1;
        let id = FormId::new(self.last);
        let since = screen
            .actions()
            .into_iter()
            .map(|action| (action.to_owned(), 1))
            .collect();
        self.open.insert(
            (client, id),
            Open {
                owner,
                screen,
                from,
                version: 1,
                since,
            },
        );
        Ok(id)
    }

    /// Replaces an open screen's contents.
    pub(crate) fn update(
        &mut self,
        client: ClientId,
        id: FormId,
        screen: Screen,
        from: Option<Sender>,
    ) -> Result<(), FormError> {
        screen.check()?;
        screen.filled(&BTreeMap::new())?;
        let open = self.open.get_mut(&(client, id)).ok_or(FormError::NotOpen)?;
        let version = open.version.saturating_add(1);
        let same_line = open.from == from;
        let since = screen
            .actions()
            .into_iter()
            .map(|action| {
                let unchanged =
                    same_line && open.screen.button_text(action) == screen.button_text(action);
                let since = open
                    .since
                    .get(action)
                    .copied()
                    .filter(|_| unchanged)
                    .unwrap_or(version);
                (action.to_owned(), since)
            })
            .collect();
        open.screen = screen;
        open.from = from;
        open.version = version;
        open.since = since;
        Ok(())
    }

    pub(crate) fn get(&self, client: ClientId, id: FormId) -> Option<&Open> {
        self.open.get(&(client, id))
    }

    /// Whether a response is one the player may make: to a screen that is open for them, pressing a button it has that
    /// looks as it did in the edition they pressed, or putting away one that takes input. A screen that is put away is no
    /// longer open; one with a button pressed stays. `now` is the time of the world.
    pub(crate) fn respond(&mut self, client: ClientId, response: &UiResponse, now: u64) -> bool {
        let Some(open) = self.open.get(&(client, response.id)) else {
            return false;
        };
        match &response.action {
            UiAction::Pressed(action) => {
                let seen = open
                    .since
                    .get(action)
                    .is_some_and(|since| (*since..=open.version).contains(&response.version));
                if !seen {
                    return false;
                }
                if open.owner != FormOwner::Game {
                    let too_soon = self
                        .pressed
                        .get(&client)
                        .is_some_and(|last| now.saturating_sub(*last) < TICKS_BETWEEN_PRESSES);
                    if too_soon {
                        return false;
                    }
                    self.pressed.insert(client, now);
                }
                true
            }
            UiAction::Dismissed => {
                let takes_input = open.screen.wants_input();
                if takes_input {
                    self.open.remove(&(client, response.id));
                }
                takes_input
            }
        }
    }

    /// Closes a screen: whether it was open.
    pub(crate) fn close(&mut self, client: ClientId, id: FormId) -> bool {
        self.open.remove(&(client, id)).is_some()
    }

    /// Closes the screens that `wanted` picks, and says which they were.
    pub(crate) fn close_all(
        &mut self,
        wanted: impl Fn(ClientId, FormId, &Open) -> bool,
    ) -> Vec<(ClientId, FormId)> {
        let closed: Vec<(ClientId, FormId)> = self
            .open
            .iter()
            .filter(|((client, id), open)| wanted(*client, *id, open))
            .map(|(key, _)| *key)
            .collect();
        for key in &closed {
            self.open.remove(key);
        }
        closed
    }

    /// Closes every screen of a client, who has gone.
    pub(crate) fn forget(&mut self, client: ClientId) {
        self.open.retain(|(owner, _), _| *owner != client);
        self.pressed.remove(&client);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.open.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::PlayerKey;
    use ui::{PartKind, Section, Text};

    fn with_buttons(actions: &[&str]) -> Screen {
        labelled(
            &actions
                .iter()
                .map(|action| (*action, "b"))
                .collect::<Vec<_>>(),
        )
    }

    fn labelled(buttons: &[(&str, &str)]) -> Screen {
        Screen {
            root: Section {
                children: buttons
                    .iter()
                    .map(|(action, text)| {
                        PartKind::Button {
                            text: Text::plain(*text),
                            action: (*action).to_owned(),
                        }
                        .into()
                    })
                    .collect(),
                ..Section::default()
            },
            ..Screen::default()
        }
    }

    fn panel() -> Screen {
        Screen::default()
    }

    fn player(byte: u8) -> Owner {
        Owner::Player(PlayerKey::new([byte; 32]))
    }

    fn show(forms: &mut Forms, client: u32, screen: Screen) -> Result<FormId, FormError> {
        forms.show(
            (ClientId::new(client), player(client as u8)),
            FormOwner::Game,
            screen,
            None,
        )
    }

    fn press(forms: &mut Forms, client: u32, id: FormId, version: u32, action: &str) -> bool {
        let response = UiResponse {
            id,
            version,
            action: UiAction::Pressed(action.to_owned()),
        };
        forms.respond(ClientId::new(client), &response, 100)
    }

    fn dismiss(forms: &mut Forms, client: u32, id: FormId) -> bool {
        let response = UiResponse {
            id,
            version: 1,
            action: UiAction::Dismissed,
        };
        forms.respond(ClientId::new(client), &response, 100)
    }

    #[test]
    fn the_messages_round_trip_and_pass_the_generated_check() {
        assert_eq!(protocol::check_message::<UiShow>(), Ok(()));
        assert_eq!(protocol::check_message::<UiClose>(), Ok(()));
        assert_eq!(protocol::check_message::<UiResponse>(), Ok(()));
    }

    fn refuses_damaged<M: Message>() {
        for sample in M::samples() {
            let good = sample.encode();
            for length in 0..good.len() {
                assert!(
                    M::decode(&good[..length]).is_err(),
                    "{} cut to {length} bytes",
                    M::kind()
                );
            }
            let mut trailing = good;
            trailing.push(0);
            assert!(
                M::decode(&trailing).is_err(),
                "{} with a byte more",
                M::kind()
            );
        }
    }

    #[test]
    fn damaged_messages_are_errors_never_panics() {
        refuses_damaged::<UiShow>();
        refuses_damaged::<UiClose>();
        refuses_damaged::<UiResponse>();
        // An action number nobody has, and an action that is no name.
        let mut writer = ByteWriter::new();
        writer.write_varint(1);
        writer.write_varint(1);
        writer.write_u8(9);
        assert!(UiResponse::decode(&writer.into_bytes()).is_err());
        let odd = UiResponse {
            id: FormId::new(1),
            version: 1,
            action: UiAction::Pressed("a b".to_owned()),
        };
        assert!(UiResponse::decode(&odd.encode()).is_err());
    }

    #[test]
    fn forms_are_numbered_from_1_never_reused_and_at_most_eight_are_open_for_a_player() {
        let mut forms = Forms::default();
        let client = ClientId::new(1);
        let first = show(&mut forms, 1, panel()).unwrap();
        assert_eq!(first, FormId::new(1));
        assert!(forms.close(client, first));
        assert_eq!(
            show(&mut forms, 1, panel()).unwrap(),
            FormId::new(2),
            "not 1 again"
        );
        for _ in 0..MAXIMUM_FORMS_PER_PLAYER - 1 {
            show(&mut forms, 1, panel()).unwrap();
        }
        assert_eq!(show(&mut forms, 1, panel()), Err(FormError::TooManyForms));
        // Another player has their own eight.
        assert!(show(&mut forms, 2, panel()).is_ok());
        // Closing one makes room.
        assert!(forms.close(client, FormId::new(2)));
        assert!(show(&mut forms, 1, panel()).is_ok());
    }

    #[test]
    fn screens_of_scripts_are_counted_apart_from_the_games_own_and_from_each_other() {
        let mut forms = Forms::default();
        let viewer = (ClientId::new(1), player(1));
        let script = |forms: &mut Forms, owner: u8| {
            forms.show(viewer, FormOwner::Script(player(owner)), panel(), None)
        };
        for owner in [2, 2, 3, 3] {
            script(&mut forms, owner).unwrap();
        }
        for owner in [2, 4] {
            assert_eq!(
                script(&mut forms, owner),
                Err(FormError::TooManyScreensOfOthers),
                "{owner}"
            );
        }
        // one's own are not crowded out by others'
        for _ in 0..MAXIMUM_OWN_SCREENS {
            script(&mut forms, 1).unwrap();
        }
        assert_eq!(script(&mut forms, 1), Err(FormError::TooManyOwnScreens));
        // nor is the game's
        for _ in 0..MAXIMUM_FORMS_PER_PLAYER {
            show(&mut forms, 1, panel()).unwrap();
        }
        // and one other player alone has two
        let mut forms = Forms::default();
        for _ in 0..MAXIMUM_SCREENS_OF_ONE_OTHER {
            script(&mut forms, 2).unwrap();
        }
        assert_eq!(
            script(&mut forms, 2),
            Err(FormError::TooManyScreensOfOthers)
        );
    }

    #[test]
    fn only_a_button_the_screen_has_can_be_pressed_by_the_player_it_was_shown_to_and_it_stays() {
        let mut forms = Forms::default();
        let id = show(&mut forms, 1, with_buttons(&["a", "b"])).unwrap();
        assert!(press(&mut forms, 1, id, 1, "b"));
        assert!(
            press(&mut forms, 1, id, 1, "b"),
            "it stays open and can be pressed again"
        );
        assert!(!press(&mut forms, 1, id, 1, "c"), "a button it has not");
        assert!(!press(&mut forms, 2, id, 1, "a"), "another player's");
        assert!(
            !press(&mut forms, 1, FormId::new(77), 1, "a"),
            "no such screen"
        );
        assert!(
            !press(&mut forms, 1, id, 2, "a"),
            "an edition there is not yet"
        );
        assert_eq!(forms.len(), 1);
    }

    #[test]
    fn a_press_counts_only_if_the_button_looks_as_it_did_when_it_was_pressed() {
        let mut forms = Forms::default();
        let client = ClientId::new(1);
        let id = show(&mut forms, 1, labelled(&[("a", "one"), ("b", "two")])).unwrap();
        // b is relabelled, a is not
        forms
            .update(client, id, labelled(&[("a", "one"), ("b", "other")]), None)
            .unwrap();
        assert!(press(&mut forms, 1, id, 1, "a"), "a is as it was");
        assert!(
            !press(&mut forms, 1, id, 1, "b"),
            "b said something else then"
        );
        assert!(press(&mut forms, 1, id, 2, "b"));
        // another line under the screen is another screen to them
        let line = Sender {
            name: "x".to_owned(),
            line: "y".to_owned(),
        };
        forms
            .update(client, id, labelled(&[("a", "one")]), Some(line))
            .unwrap();
        assert!(!press(&mut forms, 1, id, 2, "a"));
        assert!(press(&mut forms, 1, id, 3, "a"));
        assert!(!press(&mut forms, 1, id, 3, "b"), "the old button is gone");
        assert_eq!(
            forms.update(client, FormId::new(9), panel(), None),
            Err(FormError::NotOpen)
        );
        assert_eq!(
            forms.update(ClientId::new(2), id, panel(), None),
            Err(FormError::NotOpen)
        );
    }

    #[test]
    fn presses_on_screens_of_scripts_are_a_few_ticks_apart() {
        let mut forms = Forms::default();
        let client = ClientId::new(1);
        let id = forms
            .show(
                (client, player(1)),
                FormOwner::Script(player(1)),
                with_buttons(&["a"]),
                None,
            )
            .unwrap();
        let response = UiResponse {
            id,
            version: 1,
            action: UiAction::Pressed("a".to_owned()),
        };
        assert!(forms.respond(client, &response, 10));
        assert!(!forms.respond(client, &response, 14));
        assert!(forms.respond(client, &response, 15));
    }

    #[test]
    fn a_screen_that_takes_input_can_be_dismissed_once_and_a_panel_cannot() {
        let mut forms = Forms::default();
        let modal = show(&mut forms, 1, with_buttons(&["a"])).unwrap();
        let panel_form = show(&mut forms, 1, panel()).unwrap();
        assert!(!dismiss(&mut forms, 1, panel_form));
        assert!(dismiss(&mut forms, 1, modal));
        assert!(!dismiss(&mut forms, 1, modal), "it is gone");
        assert!(!press(&mut forms, 1, modal, 1, "a"));
        assert_eq!(forms.len(), 1);
    }

    #[test]
    fn a_screen_beyond_the_limits_or_not_filled_is_refused() {
        let mut forms = Forms::default();
        let mut too_long = panel();
        too_long.root.title = Some(Text::plain("x".repeat(ui::MAXIMUM_TEXT_CHARACTERS + 1)));
        let unfilled = Screen {
            root: Section {
                title: Some(Text::Value("who".to_owned())),
                ..Section::default()
            },
            ..Screen::default()
        };
        for screen in [too_long, unfilled] {
            assert!(matches!(
                show(&mut forms, 1, screen),
                Err(FormError::Refused(_))
            ));
        }
        assert_eq!(forms.len(), 0, "nothing was recorded");
    }

    #[test]
    fn forgetting_a_client_closes_its_forms_and_nobody_elses() {
        let mut forms = Forms::default();
        show(&mut forms, 1, panel()).unwrap();
        show(&mut forms, 2, panel()).unwrap();
        forms.forget(ClientId::new(1));
        assert_eq!(forms.len(), 1);
    }
}
