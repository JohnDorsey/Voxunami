use super::*;

/// Presses a key that has a name, with Shift (`s`), Ctrl (`c`) and Alt (`a`) as `held` says.
fn named(entry: &mut CommandEntry, key: NamedKey, held: &str) -> Typed {
    entry.press(&Key::Named(key), KeyCode::KeyQ, None, modifiers(held))
}

/// Presses a key that types.
fn character(entry: &mut CommandEntry, letter: &str, held: &str) -> Typed {
    entry.press(
        &Key::Character(letter.into()),
        KeyCode::KeyQ,
        Some(letter),
        modifiers(held),
    )
}

fn modifiers(held: &str) -> Modifiers {
    Modifiers {
        shift: held.contains('s'),
        control: held.contains('c'),
        alt: held.contains('a'),
    }
}

fn type_all(entry: &mut CommandEntry, text: &str) {
    for letter in text.chars() {
        assert_eq!(
            character(entry, &letter.to_string(), ""),
            Typed::Nothing,
            "{letter}"
        );
    }
}

/// A script box holding what was typed into it.
fn script(text: &str) -> CommandEntry {
    let mut entry = CommandEntry::default();
    entry.begin(">");
    type_all(&mut entry, text);
    entry
}

fn held_text(entry: &CommandEntry) -> &str {
    entry.script().expect("the script box is open").text()
}

#[test]
fn only_a_fresh_press_of_slash_period_or_the_prompt_opens_a_line_with_it() {
    assert_eq!(opens_a_command(Some("/"), false, false, false), Some("/"));
    assert_eq!(opens_a_command(Some("."), false, false, false), Some("."));
    assert_eq!(opens_a_command(Some(">"), false, false, false), Some(">"));
    // Enter, and the keys that move the player or choose things, do not.
    assert_eq!(opens_a_command(None, false, false, false), None);
    assert_eq!(opens_a_command(Some("\r"), false, false, false), None);
    assert_eq!(opens_a_command(Some("w"), false, false, false), None);
    assert_eq!(opens_a_command(Some("1"), false, false, false), None);
    assert_eq!(opens_a_command(Some(","), false, false, false), None);
    assert_eq!(opens_a_command(Some("./"), false, false, false), None);
    // T opens a line with nothing typed in it, for chat; the letter itself is not typed.
    assert_eq!(opens_a_command(Some("t"), false, false, false), Some(""));
    assert_eq!(opens_a_command(Some("T"), false, false, false), Some(""));
    assert_eq!(opens_a_command(Some("tt"), false, false, false), None);
    // A held key repeating, a press made up on gaining focus, and a key already down do not.
    for first in ["/", ".", ">", "t"] {
        assert_eq!(opens_a_command(Some(first), true, false, false), None);
        assert_eq!(opens_a_command(Some(first), false, true, false), None);
        assert_eq!(opens_a_command(Some(first), false, false, true), None);
    }
}

#[test]
fn a_line_is_what_its_first_character_says_and_otherwise_chat() {
    assert_eq!(classify("/tp 1 2 3"), Line::ServerCommand("/tp 1 2 3"));
    assert_eq!(
        classify(".shadows off"),
        Line::ClientCommand(".shadows off")
    );
    assert_eq!(classify(">1 + 1"), Line::Script(">1 + 1"));
    assert_eq!(classify("hello there"), Line::Chat("hello there"));
    // Blanks before the first character do not hide it.
    assert_eq!(classify("   /tp"), Line::ServerCommand("/tp"));
    assert_eq!(classify("  hello "), Line::Chat("hello "));
    // A line that used to be run as a command because the slash was optional is chat now, and braces and backslashes are no sigil.
    assert_eq!(classify("level go nether"), Line::Chat("level go nether"));
    for chat in ["{>1+1}", "{/tp}", "\\{", "1/2", "a > b", "hello {.x}"] {
        assert_eq!(classify(chat), Line::Chat(chat), "{chat}");
    }
}

// === the line ===

#[test]
fn typing_editing_and_sending_a_command() {
    let mut entry = CommandEntry::default();
    assert!(!entry.is_active());
    assert_eq!(entry.display(), None);
    entry.begin("/");
    assert!(entry.is_active());
    type_all(&mut entry, "level go cellr");
    named(&mut entry, NamedKey::Backspace, "");
    type_all(&mut entry, "ar");
    assert_eq!(entry.display().as_deref(), Some("> /level go cellar_"));
    assert_eq!(
        named(&mut entry, NamedKey::Enter, ""),
        Typed::Run("/level go cellar".to_owned())
    );
    assert!(!entry.is_active());
    assert_eq!(entry.display(), None);
}

#[test]
fn a_line_can_start_empty_be_cancelled_and_be_nothing() {
    let mut entry = CommandEntry::default();
    entry.begin("");
    assert_eq!(entry.display().as_deref(), Some("> _"));
    entry.insert("abc");
    named(&mut entry, NamedKey::Escape, "");
    assert!(!entry.is_active());
    assert_eq!(entry.submit(), None);

    entry.begin("/");
    entry.backspace();
    entry.backspace(); // nothing left to remove
    entry.insert("   ");
    assert_eq!(entry.submit(), None, "spaces alone are not a command");
    assert!(!entry.is_active(), "but the line still ends");
}

#[test]
fn nothing_is_typed_unless_a_line_is_open_and_control_characters_are_ignored() {
    let mut entry = CommandEntry::default();
    entry.insert("ignored");
    entry.backspace();
    assert!(!entry.is_active());
    entry.begin("");
    entry.insert("a\r\n\u{8}\u{1b}b\tc");
    assert_eq!(entry.submit().as_deref(), Some("abc"));
}

#[test]
fn a_line_never_grows_past_the_longest_command_and_never_splits_a_character() {
    let mut entry = CommandEntry::default();
    entry.begin("");
    entry.insert(&"a".repeat(MAXIMUM_COMMAND_LENGTH - 1));
    entry.insert("é"); // two bytes: would be one too many
    entry.insert("b");
    let line = entry.submit().unwrap();
    assert_eq!(line.len(), MAXIMUM_COMMAND_LENGTH);
    assert!(line.ends_with('b'));
    entry.begin("");
    entry.insert(&"é".repeat(MAXIMUM_COMMAND_LENGTH));
    assert_eq!(entry.submit().unwrap().len(), MAXIMUM_COMMAND_LENGTH);
}

// === the script box ===

#[test]
fn a_line_that_comes_to_start_with_the_prompt_is_the_script_box() {
    let mut entry = CommandEntry::default();
    entry.begin(">");
    assert_eq!(held_text(&entry), "", "the prompt is not part of the code");
    assert_eq!(entry.display(), None);
    // typed into a line opened for chat, blanks and all
    entry.begin("");
    type_all(&mut entry, "  ");
    assert!(entry.script().is_none());
    type_all(&mut entry, ">1");
    assert_eq!(held_text(&entry), "1");
    // a prompt further on is chat
    entry.begin("");
    type_all(&mut entry, "a > b");
    assert!(entry.script().is_none());
    assert_eq!(entry.submit().as_deref(), Some("a > b"));
}

#[test]
fn backspace_in_an_empty_script_box_takes_the_prompt_back() {
    for held in ["", "c"] {
        let mut entry = script("x");
        named(&mut entry, NamedKey::Backspace, held);
        assert_eq!(held_text(&entry), "");
        named(&mut entry, NamedKey::Backspace, held);
        assert!(entry.script().is_none());
        assert_eq!(entry.display().as_deref(), Some("> _"));
    }
}

#[test]
fn enter_runs_a_whole_line_and_goes_on_to_another_where_the_line_wants_it() {
    let mut entry = script("1 + 1");
    assert_eq!(
        named(&mut entry, NamedKey::Enter, ""),
        Typed::Run(">1 + 1".to_owned())
    );
    assert!(!entry.is_active());
    // a whole line with a hole of the window is whole
    let mut entry = script("print({.name})");
    assert_eq!(
        named(&mut entry, NamedKey::Enter, ""),
        Typed::Run(">print({.name})".to_owned())
    );
    // a line that opens a block or a bracket, a comment, and nothing, go on
    for first in ["def f():", "x = [1,", "# a note", "", "if {.flag}:"] {
        let mut entry = script(first);
        assert_eq!(named(&mut entry, NamedKey::Enter, ""), Typed::Nothing);
        assert!(
            held_text(&entry).starts_with(&format!("{first}\n")),
            "{first:?}: {:?}",
            held_text(&entry)
        );
    }
    // and Alt makes any line go on
    let mut entry = script("x = 1");
    named(&mut entry, NamedKey::Enter, "a");
    assert_eq!(held_text(&entry), "x = 1\n");
    // Shift is not part of it: with Shift, Enter is Enter
    let mut entry = script("x = 1");
    assert_eq!(
        named(&mut entry, NamedKey::Enter, "s"),
        Typed::Run(">x = 1".to_owned())
    );
}

#[test]
fn a_script_of_several_lines_is_run_with_control_and_enter_only() {
    let mut entry = script("def f():");
    named(&mut entry, NamedKey::Enter, "");
    type_all(&mut entry, "return 2");
    // an empty line is part of the script
    named(&mut entry, NamedKey::Enter, "");
    named(&mut entry, NamedKey::Enter, "");
    named(&mut entry, NamedKey::Backspace, "");
    type_all(&mut entry, "f()");
    assert_eq!(held_text(&entry), "def f():\n    return 2\n    \nf()");
    assert_eq!(
        named(&mut entry, NamedKey::Enter, "c"),
        Typed::Run(">def f():\n    return 2\n    \nf()".to_owned())
    );
    assert!(!entry.is_active());
    // nothing but blanks is not run
    let mut entry = script("  ");
    assert_eq!(named(&mut entry, NamedKey::Enter, "c"), Typed::Nothing);
    assert!(!entry.is_active());
}

#[test]
fn the_cursor_keys_move_through_the_lines_and_select() {
    let mut entry = script("ab");
    named(&mut entry, NamedKey::Enter, "a");
    type_all(&mut entry, "cd ef");
    named(&mut entry, NamedKey::ArrowUp, "");
    type_all(&mut entry, "!");
    assert_eq!(held_text(&entry), "ab!\ncd ef");
    let cursor = |entry: &CommandEntry| entry.script().unwrap().position();
    for (key, held, wanted) in [
        (NamedKey::ArrowDown, "", (2, 4)),
        (NamedKey::ArrowRight, "", (2, 5)),
        (NamedKey::ArrowLeft, "", (2, 4)),
        (NamedKey::ArrowRight, "c", (2, 6)),
        (NamedKey::ArrowLeft, "c", (2, 4)),
        (NamedKey::Home, "", (2, 1)),
        (NamedKey::End, "", (2, 6)),
        (NamedKey::Home, "c", (1, 1)),
        (NamedKey::End, "c", (2, 6)),
        // a page is more rows than there are: the first and the last, at the column aimed for
        (NamedKey::PageUp, "", (1, 4)),
        (NamedKey::PageDown, "", (2, 6)),
        (NamedKey::Home, "", (2, 1)),
    ] {
        named(&mut entry, key, held);
        assert_eq!(cursor(&entry), wanted, "{key:?} {held}");
    }
    named(&mut entry, NamedKey::End, "s");
    assert_eq!(entry.script().unwrap().selected_text(), Some("cd ef"));
    named(&mut entry, NamedKey::Delete, "");
    assert_eq!(held_text(&entry), "ab!\n");
    named(&mut entry, NamedKey::Home, "c");
    named(&mut entry, NamedKey::Delete, "");
    assert_eq!(held_text(&entry), "b!\n");
    named(&mut entry, NamedKey::Delete, "c");
    assert_eq!(held_text(&entry), "!\n");
    named(&mut entry, NamedKey::Tab, "");
    assert_eq!(held_text(&entry), "    !\n");
    named(&mut entry, NamedKey::Tab, "s");
    assert_eq!(held_text(&entry), "!\n");
}

#[test]
fn the_space_bar_types_a_space() {
    let mut entry = script("a");
    entry.press(
        &Key::Named(NamedKey::Space),
        KeyCode::Space,
        Some(" "),
        Modifiers::default(),
    );
    assert_eq!(held_text(&entry), "a ");
}

#[test]
fn the_shortcuts_of_a_text_editor_and_the_clipboard() {
    let mut entry = script("one two");
    assert_eq!(character(&mut entry, "c", "c"), Typed::Nothing);
    assert_eq!(character(&mut entry, "a", "c"), Typed::Nothing);
    assert_eq!(
        character(&mut entry, "c", "c"),
        Typed::Copy("one two".to_owned())
    );
    assert_eq!(
        character(&mut entry, "X", "cs"),
        Typed::Copy("one two".to_owned()),
        "the letter whatever its case"
    );
    assert_eq!(held_text(&entry), "");
    assert_eq!(character(&mut entry, "x", "c"), Typed::Nothing);
    assert_eq!(character(&mut entry, "v", "c"), Typed::Paste);
    assert!(entry.paste("a\r\nb"));
    assert_eq!(held_text(&entry), "a\nb");
    character(&mut entry, "z", "c");
    assert_eq!(held_text(&entry), "");
    character(&mut entry, "z", "c");
    assert_eq!(held_text(&entry), "one two");
    character(&mut entry, "y", "c");
    assert_eq!(held_text(&entry), "");
    character(&mut entry, "z", "c");
    character(&mut entry, "z", "cs");
    assert_eq!(held_text(&entry), "");
    // other letters with Ctrl type nothing
    character(&mut entry, "q", "c");
    assert_eq!(held_text(&entry), "");
    // a keyboard that means no Latin letter there goes by where the key is
    let key = Key::Character("м".into());
    assert_eq!(
        entry.press(&key, KeyCode::KeyV, Some("м"), modifiers("c")),
        Typed::Paste
    );
    // Ctrl with Alt is how a brace is typed on some keyboards
    character(&mut entry, "{", "ca");
    assert_eq!(held_text(&entry), "{");
}

#[test]
fn what_does_not_fit_is_said_and_nothing_of_it_goes_in() {
    let mut entry = script("");
    assert!(entry.paste(&"a".repeat(MAXIMUM_SCRIPT_LENGTH - 1)));
    assert_eq!(character(&mut entry, "b", ""), Typed::DidNotFit);
    assert_eq!(named(&mut entry, NamedKey::Enter, "a"), Typed::DidNotFit);
    assert_eq!(named(&mut entry, NamedKey::Tab, ""), Typed::DidNotFit);
    assert!(!entry.paste("b"));
    let line = entry.submit().unwrap();
    assert_eq!(
        line.len(),
        MAXIMUM_SCRIPT_LENGTH,
        "the prompt is the last byte"
    );
}

#[test]
fn a_script_that_is_closed_or_run_can_be_had_again_with_control_and_up() {
    let mut entry = script("first = 1");
    named(&mut entry, NamedKey::Enter, "");
    entry.begin(">");
    type_all(&mut entry, "def kept():");
    named(&mut entry, NamedKey::Enter, "");
    named(&mut entry, NamedKey::Escape, "");
    assert!(!entry.is_active());
    // the box opens empty, so that a line typed in a hurry is a line
    entry.begin(">");
    assert_eq!(held_text(&entry), "");
    type_all(&mut entry, "unsent");
    named(&mut entry, NamedKey::ArrowUp, "c");
    assert_eq!(held_text(&entry), "def kept():\n    ");
    named(&mut entry, NamedKey::ArrowUp, "c");
    named(&mut entry, NamedKey::ArrowUp, "c");
    assert_eq!(held_text(&entry), "first = 1", "no further than the oldest");
    named(&mut entry, NamedKey::ArrowDown, "c");
    assert_eq!(held_text(&entry), "def kept():\n    ");
    named(&mut entry, NamedKey::ArrowDown, "c");
    assert_eq!(
        held_text(&entry),
        "unsent",
        "and back to what was being written"
    );
    named(&mut entry, NamedKey::ArrowDown, "c");
    assert_eq!(held_text(&entry), "unsent");
    // the same script twice in a row is kept once, and a window that loses the box keeps what was in it
    entry.cancel();
    entry.begin(">");
    type_all(&mut entry, "unsent");
    entry.cancel();
    entry.begin(">");
    named(&mut entry, NamedKey::ArrowUp, "c");
    named(&mut entry, NamedKey::ArrowUp, "c");
    assert_eq!(held_text(&entry), "def kept():\n    ");
}

#[test]
fn only_so_many_earlier_scripts_are_kept() {
    let mut entry = CommandEntry::default();
    for number in 0..EARLIER_SCRIPTS + 5 {
        entry.begin(">");
        entry.insert(&number.to_string());
        entry.cancel();
    }
    entry.begin(">");
    for _ in 0..EARLIER_SCRIPTS + 5 {
        named(&mut entry, NamedKey::ArrowUp, "c");
    }
    assert_eq!(held_text(&entry), "5");
}

#[test]
fn the_box_is_drawn_at_the_bottom_left_with_where_the_cursor_is() {
    let mut entry = script("x = 1");
    named(&mut entry, NamedKey::Enter, "a");
    let editor = entry.script_mut().unwrap();
    let drawn = draw_script_box(editor, (1280, 720));
    let placed: Vec<(i32, i32, &str)> = drawn
        .draws
        .iter()
        .filter_map(|draw| match draw {
            ui::Draw::Text { x, y, text, .. } => Some((*x, *y, text.as_str())),
            _ => None,
        })
        .collect();
    // the row is in two pieces, the number in its own color four letters after the start
    let (x, y, _) = *placed
        .iter()
        .find(|(_, _, text)| *text == "x = ")
        .unwrap_or_else(|| panic!("{placed:?}"));
    let letter = 8 * ui::scale_for_height(720);
    assert!(placed.contains(&(x + 4 * letter, y, "1")), "{placed:?}");
    let texts: Vec<&str> = placed.iter().map(|(_, _, text)| *text).collect();
    assert!(
        texts.contains(&"line 2, column 1  6/8191 bytes  Ctrl+Enter: run"),
        "{texts:?}"
    );
    assert_eq!(drawn.area.x, 16);
    assert_eq!(drawn.area.y + drawn.area.height, 720 - 16);
}

#[test]
fn the_code_in_the_box_is_colored() {
    let mut entry = script("if {.flag}: return 'a'");
    let editor = entry.script_mut().unwrap();
    let drawn = draw_script_box(editor, (1280, 720));
    let color_of = |wanted: &str| {
        drawn
            .draws
            .iter()
            .find_map(|draw| match draw {
                ui::Draw::Text { text, color, .. } if text == wanted => Some(*color),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{wanted:?} is drawn on its own"))
    };
    let plain = Color::WHITE;
    let (keyword, hole, string) = (color_of("if"), color_of("{.flag}"), color_of("'a'"));
    assert_eq!(color_of(": "), plain);
    assert_eq!(color_of("return"), keyword);
    assert!(keyword != plain && hole != plain && string != plain);
    assert!(keyword != hole && keyword != string && hole != string);
}

#[test]
fn while_a_line_is_being_typed_every_key_is_the_lines_and_no_menu_hears_it() {
    for modal in [false, true] {
        // (a `t` or a `/` in what is being typed is a letter of it, and opens nothing)
        for opens in [None, Some(""), Some("/")] {
            assert_eq!(key_goes_to(true, modal, opens), KeyGoesTo::Line);
        }
    }
}

#[test]
fn the_keys_that_open_the_chat_and_commands_open_them_over_a_menu_too() {
    for modal in [false, true] {
        for first in ["", "/", ".", ">"] {
            assert_eq!(
                key_goes_to(false, modal, Some(first)),
                KeyGoesTo::Opens(first)
            );
        }
    }
}

#[test]
fn any_other_key_is_the_menus_if_one_has_the_input_and_else_the_games() {
    assert_eq!(key_goes_to(false, true, None), KeyGoesTo::Menu);
    assert_eq!(key_goes_to(false, false, None), KeyGoesTo::Game);
}

#[test]
fn over_a_menu_the_script_box_has_the_pointer_only_where_it_is_or_while_a_drag_that_began_in_it_goes_on()
 {
    // (modal, pointer over the box, dragging)
    for (modal, over, dragging, its) in [
        (false, false, false, true),
        (false, true, false, true),
        (true, false, false, false),
        (true, true, false, true),
        (true, false, true, true),
    ] {
        assert_eq!(
            script_box_has_the_pointer(modal, over, dragging),
            its,
            "{modal} {over} {dragging}"
        );
    }
}
