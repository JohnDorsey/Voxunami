# Screens that scripts and packs write: a specification

**Status: approved by the owner 2026-12-08, with the safer rule for buttons (5.2); built the same day (section 11).** It is the first phase of the proposal in `docs/history/interface-survey.md` ("scripts reach the screen"). The owner approved the names (section 9).

## 1. What is decided

- **One format.** A screen is a tree of parts: **JSON in a pack file, Python dicts and lists in a script**, never a JSON string given to the game (owner, 2026-12-08).
- The game's own screens become files that a pack may replace; leaving, settings and "who made this" stay the engine's (owner, 2026-12-08). Phase 2.
- **A button press never uses the presser's permissions** (owner, 2026-12-08).
- Text is translatable from phase 1; more alphabets come in phase 4 (owner, 2026-12-08).
- Pictures and lettering from packs are pixel grids and plain pictures, no font files (owner, 2026-12-08). Phase 2.
- Gamepad and screen reader are designed for now and built later (owner, 2026-12-08).

Pack files are phase 2. Phase 1 builds the format and the script side, so that a file later is the same tree.

## 2. What a script writes

```python
def go_up(screen):
    commands.tp(0, 200, 0)
    screen.set(visits=1)

menu = server.screens.show(get_calling_player(), {
    "type": "screen", "title": "Travel", "children": [
        {"type": "label", "text": {"value": "visits"}},
        {"type": "button", "text": "Up high", "action": "up"},
    ]}, actions={"up": go_up}, values={"visits": 0})
```

The tree **names** what a button asks for (`"up"`); the call that shows it says **which function** that is. So a tree that came from somebody else (a shared variable, a pasted file) can ask only for what the one showing it wired up. Its labels are still theirs (5.1).

## 3. The tree

Every part is a dictionary with a `type`. Any part may have a `name` (letters, digits and `_`, at most 32, unique in the screen); a part without one is known by where it is.

| `type` | Keys of its own | Notes |
|---|---|---|
| `screen` | `title`, `children`, `place`, `direction`, `style`, `takes_input` | the root, and only the root |
| `panel` | `title`, `children`, `direction`, `style` | `direction` is `"column"` (the default) or `"row"` |
| `label` | `text`, `style` | |
| `button` | `text`, `action` | `action` is a name, unique in the screen |
| `bar` | `fraction`, `width`, `style` | `fraction` from 0 to 1; `width` in letters |
| `swatch` | `block`, `count`, `selected` | the block by its identifier (`base_blocks:stone`); one there is no block of is drawn magenta |
| `space` | `size` | |

- **Anything unknown is refused, saying where:** `children[1]: a button has no "txt" (it has type, name, text, action)`. A wrong type and a missing key are refused the same way. Nothing is ignored in silence.
- **Places** are `center`, `top`, `bottom`, `start`, `end`, `top_start`, `top_end`, `bottom_start`, `bottom_end`. "Start" is the left in a language read left to right.
- **Looks are names**, never colour numbers: `default`, `muted`, `good`, `warning`, `bad`. Packs add to them and change them in phase 2.
- **A screen takes input** (frees the mouse, has Escape) if it has a button, or if it says `takes_input`.

**Text** is one of three things:
- a string, shown as it is (braces and all);
- `{"value": "visits"}`, filled in by the server from the values;
- `{"key": "mypack:coins", "fallback": "Coins: {gold}", "with": {"gold": {"value": "gold"}}}`, which the client translates. Until packs bring languages (phase 2) it shows the fallback.

**Values** are texts, numbers and truths, and may stand where a text or a bar's `fraction` is expected. The screen holds them. A tree that asks for a value nobody gave is refused, and so is setting a name that the tree does not ask for and `show` was not given. Repeating a part for each item and showing a part only sometimes come with pack files (phase 2); a script has loops and `if`.

## 4. Showing, changing, closing

- `server.screens.show(player, tree, actions={}, values={})` gives a **screen**. A button whose action is not in `actions` is an error.
- On a screen: `set(**values)`, `replace(tree)`, `close()`, `is_open()`, `viewer`, `owner`. `replace` keeps the values and the actions: **what a screen's buttons can reach is fixed by `show`**, so a menu of several pages wires all of its actions at the start.
- `server.screens.get_all()`: the screens you have up, to anyone.
- **A shared function has no `server.screens` in phase 1**: it runs in a session that is gone when it returns, and run for another player it could rewrite their screens. The one exception is the screen a press hands it (5.2).
- A screen is gone when it is closed, put away with Escape, or when its viewer or its owner leaves. `set` or `replace` on one that is gone is `LookupError: that screen is closed`; `close` is then quiet. Nothing about screens is saved.

**Changes resend the whole screen in phase 1**, and the keyboard's place is kept by the button's action. The survey proposed sending only differences; that matters once there is typing and scrolling to keep (phase 3), and it changes the protocol, not the format anybody writes. Names are in the format from the start for it. **[my choice]**

## 5. Pressing a button

A press carries the screen, its version and the action. The server ignores it unless that screen is open for that player, has that button, and **nothing the player saw about it has changed** since that version: the button's text, its action, or the line under the screen (5.2). At most one press in 5 ticks is taken from a player; the rest are dropped. **[my numbers]** A handler that fails is told to the owner in words, and the presser is told the button did not work. A recording shows screens and takes no presses.

The handler is called with one argument, the screen, within the bounds of a run (steps, memory, commands).

### 5.1 On your own screen

The press runs your function **in your own session, as if you had typed the call**. Any function does, a lambda or a closure too, and it sees your variables. It gives no power you did not have, and it needs the right to run code at the time of the press.

**One thing to know:** if you show a tree, or values, that somebody else can write (from a shared variable, say), they write the words on your buttons. "Close" can then be the button that runs your `delete_everything`.

### 5.2 On a screen you show to somebody else

Each action must be **a shared function of yours** (`server.shared_functions`), and `show` refuses anything else at once, not at the first press.

**A press runs that function as if you had typed it, cut to its mark** (owner, 2026-12-08: the safer rule). So it can do to the one who pressed only what you could do to them yourself.

- **A command acts on you** unless it names somebody: `commands.tp(0, 200, 0, player=get_calling_player())` moves the presser, and needs `tp.others`, held by you and in the mark (`scripting-spec.md`, "commands that name a player"). `get_calling_player()` is the presser.
- **Permissions are yours, cut to the mark.** Nothing is taken from the presser. A function with no mark may use **no command at all**.
- **What it reads, you read:** the presser's place or inventory only if you may observe other players and the mark says so.
- **Shared variables: only what the function was lent,** and no `create` or `delete`.
- **It calls no other shared function,** has no `eval` or `exec`, and **every press is in the log** of calls (`/shared_function calls`), marked or not.
- **Screens: this one only.** The server holds which function each action is, and checks every screen call against the function's owner and the pressed screen. (A script can reach anything in its own session, so nothing there is trusted.)
- **The function is the one that was shown.** If it has since been changed or deleted, the press is refused and the screen closed. Somebody you let `write` it cannot put their code behind your button.

A travel menu is then: `/shared_function mark go_up tp tp.others`. What the function prints, the presser sees. The presser needs no grant to press: opening the screen and pressing is the consent.

**Under the screen the client writes whose it is and what its buttons may use** (`From Alex. Its buttons may use: /tp, /tp on another player`), outside the tree, where the screen cannot cover or imitate it (as built: at the top of the window, section 11). A change of a mark resends it.

## 6. Other people's screens

- Showing one to somebody else needs **`engine:script.show_screens_to_others`** (a permission that is no command; for ops until an administrator says otherwise). Showing yourself one needs only the right to run code.
- **Somebody else's screen never takes the keyboard or mouse by itself.** One with buttons waits behind a line (`Alex has a screen for you`) until the viewer opens it with a key. Without this, a screen that appears while you pick blocks is pressed by your number key (1 to 9, Space and Enter press buttons), and any player allowed to show one can take the controls from a pilot. **[my choice]**
- Screens of players are counted **apart from the game's own** (8, as now), so nobody can crowd out the inventory. A viewer has at most 4 from other players, 2 from one of them, and 4 of their own. **[my numbers]**
- Escape puts away an open screen. For one that takes no input (a bar, a readout), **`/screen dismiss`** takes down every screen other players have shown you, and is for everyone.

## 7. What changes in the code

- **`ui` crate:** parts get names; colours become style names (a swatch is drawn in its block's colour); text becomes literal or keyed; places become start and end; buttons are known by action name, not number. One reader turns plain data into a screen, for scripts now and pack files later.
- **`plugin_host`:** screens have an owner; `server.screens`; the press as a kind of run (5.2); a screen as something a shared function can be handed (today only plain data and players, ships, planets and levels can be); the permission; `/screen`.
- **Protocol:** the three `engine:ui_*` messages change, with a version bump. No recording we keep shows a form.
- **Client:** the line of whose screen it is; waiting screens and the key that opens one; the keyboard's place by action.
- **Cave:** its hotbar and inventory move to the new types and must look as they do now.

Rust plugins keep `show_ui`, `update_ui` and `close_ui`; their events name the action.

## 8. Build steps

Each ends with its tests, clippy and rustfmt, and a commit. **Built first (2026-12-08):** commands that name a player.

1. The `ui` crate's new tree, with the pinned pictures unchanged. Cave moved to it.
2. The reader from plain data: every refusal with its place; any tree it accepts survives the wire unchanged (a property test).
3. Server screens with owners and limits, the messages, the client's line and waiting screens, `/screen dismiss`.
4. `server.screens` for your own screens.
5. Screens for others: the permission and the rules of 5.2, with a test for each thing a press must not do: use the presser's command, variable or inventory; run a command with no mark; reach the presser with a command that does not name them or without `.others`; call a second function; `eval`; run code that changed after `show`; touch another screen.

A button press is **the first thing that makes code run without a line being typed**. The rule here (an event runs a function its owner wired, with that owner's marked power and nothing of anyone else's) is meant to be what the review of triggers builds on for events, timers and command blocks (`scripting-spec.md`, gap 1).

## 9. The owner's answers (2026-12-08)

1. **The names are approved:** `server.screens.show`, `get_all`; `set`, `replace`, `close`, `is_open`, `viewer`, `owner`; `actions=` and `values=`; the keys and styles of section 3; `/screen dismiss`; `engine:script.show_screens_to_others`.
2. **The safer rule for buttons:** a press does only what the screen's owner could do to the presser by typing, so commands learned to name a player (5.2). The draft had a press act on the presser.
3. **On your own screen a button may run any function of yours** (5.1).

Choices of mine to overrule if wanted: other players' screens wait to be opened; style names and no colour numbers (adding numbers later is easy, taking them away is not); screens close when their owner leaves; whole screens resent for now; the numbers in sections 5 and 6; `player=` and `.others` as the words for naming a player; which commands take it.

## 10. What was checked

- Run in the script host (2026-12-08, throwaway tests, since deleted): a dict reaches the game as data; a function of a script's cannot; a prelude can keep a script's functions, lambdas and closures included, call them in a later run, and take values as keywords, with nothing of that saved in the session's record.
- Read in the code: today's forms, their messages and limits; that an unmarked function's checks fall back to its caller (`plugin_host/src/host.rs`, `Caller::check`); that a caller's grants are tried before a loan (`plugin_host/src/script_sharing.rs`, `doing_as`); that number keys, Space and Enter press buttons (`game_shell/src/windowed.rs`).
- A second reader went through a first draft against the code and found the gaps that sections 4, 5 and 6 now close.
- **Not checked:** what a press costs in a tick; that the pictures stay unchanged under style names.

## 11. As built (2026-12-08)

All five steps of section 8, after commands learned to name a player. Where it differs from what is above:

- **Two trees, not one.** `ui::Screen` is the format (names, looks, block identifiers, actions, values) and is what is sent. `ui::Ui`, the tree there was before, stays as what a client lays out, made by `Screen::drawn`. So the client's own panels and Cave's hotbar and inventory were **not** moved (section 7 said they would be); they move when packs can replace them (phase 2).
- **The protocol is version 20.** 16 to 19 are in use on another branch.
- **The key that opens a waiting screen is O.** `[my choice]`
- **A press on another's screen fails to the presser only as `that button did not work`;** why is told to the screen's owner. What the function prints, the presser sees. What a command does to the presser is not echoed to the owner.
- **A changed function, or the owner's lost right to show screens, closes the screen** at the next press.
- **Whose a screen is stands at the top of the window, not under the screen:** a second reader showed that a tall or wide screen pushed a line under it off the window, and could then show a false one. It is drawn over everything of the screen, and a button it hides cannot be clicked. What reaches another player is listed first; a list too long says how many it leaves out.
- **That line** is looked at again after every line anyone types, so a mark changed that way is said at once.
- **Bounds** (also from the second reader): a screen holds at most 64 values of 80 letters and 64 actions; a run shows and changes screens at most 100 times, and each screen is sent once, when the run is over.
- **A button's function with no mark reads nothing as its owner's own,** since somebody given `write` may have changed it before the screen was shown; and it reads no shared function.
- **The right to show screens and the right to run code** are looked at again at each press, and the first at each change of a screen that is up.
- **Only the game's own screens** (Rust plugins) are heard as `UiResponded`, and the limit of one press in 5 ticks is for scripts' screens only.
- **`/help` and `/perm` work** in a button's function as anywhere; `/help` needs no permission, and only the owner reads what it says.

- **`commands.tp(0, 200, 0)` from code did not work** (also on `main`: the first word of `/tp` took only text), which would have left the example's button doing nothing. Fixed. **A button of your own that gives back a command that failed** now says why.

**Checked.** Tests through a real server for each thing section 8 says a press must not do. Each safeguard was then broken on purpose (eight ways) and a test failed for each. Two pictures rendered off screen, of another player's screen waiting and opened, looked as meant. **Not checked:** nothing was tried by hand in a window, so the O key, clicking and Escape are as the code reads; what a press costs in a tick (each press on another's screen starts an interpreter, as a shared function call does); Linux.

**Since:** the owner tried it in a window ("it works great") and it was merged into `main` the same day, where CI passed on Linux and Windows. The next phase is drafted in `pack-screens-spec.md`.
