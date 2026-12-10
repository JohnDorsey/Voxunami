//! What a screen file says beyond a screen: when it is shown, its key and what its buttons have the window do
//! (`docs/specs/pack-screens-spec.md`, sections 3 and 5).

use ui::{Data, Does, ScreenFile};

fn text(text: &str) -> Data {
    Data::Text(text.to_owned())
}

fn map(entries: &[(&str, Data)]) -> Data {
    Data::Map(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    )
}

fn button(key: &str, value: Data) -> Data {
    map(&[("type", text("button")), ("text", text("Go")), (key, value)])
}

fn file(more: &[(&str, Data)], children: Vec<Data>) -> Result<ScreenFile, String> {
    let mut all = vec![("type", text("screen")), ("children", Data::List(children))];
    all.extend_from_slice(more);
    ScreenFile::read(&map(&all)).map_err(|error| error.to_string())
}

#[test]
fn what_a_windows_buttons_do_is_kept_by_the_file_and_not_by_the_screen() {
    let panel = map(&[
        ("type", text("panel")),
        (
            "children",
            Data::List(vec![button("open", text("pack:other"))]),
        ),
    ]);
    let read = file(
        &[("key", text("KeyJ"))],
        vec![
            button("command", text("/fly")),
            panel,
            button("close", Data::Truth(true)),
        ],
    )
    .unwrap();
    assert!(read.is_for_a_window());
    assert_eq!(read.key.as_deref(), Some("KeyJ"));
    let does: Vec<&Does> = read
        .screen
        .actions()
        .iter()
        .map(|action| &read.does[*action])
        .collect();
    assert_eq!(
        does,
        [
            &Does::Command("/fly".to_owned()),
            &Does::Open("pack:other".parse().unwrap()),
            &Does::Close
        ]
    );
    // the screen itself says nothing of the command
    assert!(!format!("{:?}", read.screen).contains("fly"));
}

#[test]
fn a_command_is_a_slash_line_with_nothing_in_it_that_runs_something_else() {
    let refused = |line: &str| file(&[], vec![button("command", text(line))]).unwrap_err();
    for line in ["fly", ".shadows off", ">1+1", ""] {
        assert_eq!(
            refused(line),
            "children[0].command: a button's command must be a line that starts with /",
            "{line:?}"
        );
    }
    for line in ["/say {>steal()}", "/tp {.where}", "/say a\n/say b"] {
        assert!(refused(line).contains("must have no holes"), "{line:?}");
    }
    assert!(refused(&format!("/say {}", "a".repeat(200))).contains("at most 200 letters"));
}

#[test]
fn a_screen_is_for_a_window_or_for_a_script_and_not_both() {
    let wired = button("action", text("buy"));
    let script = file(&[], vec![wired.clone()]).unwrap();
    assert!(!script.is_for_a_window());
    let both = "a button's action is for a script to wire up";
    for refused in [
        file(&[("key", text("KeyJ"))], vec![wired.clone()]),
        file(&[], vec![wired.clone(), button("close", Data::Truth(true))]),
    ] {
        assert!(refused.unwrap_err().starts_with(both));
    }
    assert_eq!(
        file(
            &[],
            vec![map(&[
                ("type", text("button")),
                ("text", text("x")),
                ("action", text("a")),
                ("command", text("/fly")),
            ])]
        )
        .unwrap_err(),
        "children[0]: a button must have only one of these: action, command, open, close"
    );
    // a window's screen has no values anybody could give it
    assert!(
        file(
            &[
                ("key", text("KeyJ")),
                ("title", map(&[("value", text("coins"))]))
            ],
            vec![]
        )
        .unwrap_err()
        .contains("must use only live values")
    );
}

#[test]
fn a_key_is_one_the_engine_leaves_free() {
    for key in ["KeyJ", "Digit5", "F6", "F12"] {
        file(&[("key", text(key))], vec![]).unwrap();
    }
    for key in ["j", "KeyJJ", "F13", "F06", "Escape", "Enter"] {
        assert!(
            file(&[("key", text(key))], vec![])
                .unwrap_err()
                .starts_with("key: must be a letter, digit or function key"),
            "{key}"
        );
    }
    assert_eq!(
        file(&[("key", text("KeyW"))], vec![]).unwrap_err(),
        "key: must not be KeyW, which the engine uses"
    );
}

/// The window draws only ASCII, and a no-break space as a space: anything else would not be what the player is shown.
#[test]
fn a_command_is_only_letters_the_window_can_show_as_they_are() {
    for line in [
        "/say caf\u{e9}",
        "/tp\u{a0}0 0 0",
        "/say a\u{200b}b",
        "/say \u{202e}x",
    ] {
        let refused = file(&[], vec![button("command", text(line))]).unwrap_err();
        assert_eq!(
            refused,
            "children[0].command: a button's command must be plain ASCII, so that the player is shown exactly what is run",
            "{line:?}"
        );
    }
}
