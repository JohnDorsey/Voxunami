# Screens that scripts and packs write: a specification

**Status: a draft for the owner's review (2026-12-08). Nothing here is built.** It is the first phase of the proposal in `docs/history/interface-survey.md` ("scripts reach the screen"). Names that scripts, packs or players see are proposals until the owner says otherwise.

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
| `swatch` | `block`, `count`, `selected` | the block by its identifier (`voxunami_cave:stone`) |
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
- A screen is gone when it is closed, put away with Escape, or when its viewer or its owner leaves. Using one that is gone is `LookupError: that screen is closed`. Nothing about screens is saved.

**Changes resend the whole screen in phase 1**, and the keyboard's place is kept by the button's action. The survey proposed sending only differences; that matters once there is typing and scrolling to keep (phase 3), and it changes the protocol, not the format anybody writes. Names are in the format from the start for it. **[my choice]**

## 5. Pressing a button

A press carries the screen, its version and the action. The server ignores it unless that screen is open for that player, has that button, and **nothing the player saw about it has changed** since that version: the button's text, its action, or the line under the screen (5.2). At most one press in 5 ticks is taken from a player; the rest are dropped. **[my numbers]** A handler that fails is told to the owner in words, and the presser is told the button did not work. A recording shows screens and takes no presses.

The handler is called with one argument, the screen, within the bounds of a run (steps, memory, commands).

### 5.1 On your own screen

The press runs your function **in your own session, as if you had typed the call**. Any function does, a lambda or a closure too, and it sees your variables. It gives no power you did not have, and it needs the right to run code at the time of the press.

**One thing to know:** if you show a tree, or values, that somebody else can write (from a shared variable, say), they write the words on your buttons. "Close" can then be the button that runs your `delete_everything`.

### 5.2 On a screen you show to somebody else

Each action must be **a shared function of yours** (`server.shared_functions`), and `show` refuses anything else at once, not at the first press.

**A press is a kind of run of its own, and not today's marked call.** Today an unmarked function runs with its caller's rights, may use `eval`, and a function it calls inside does the same; a function also uses its caller's grants on shared variables before anything it was lent, and may read its caller's own things. None of that is acceptable for a press. So, **for the whole run, whatever calls what:**

- **Permissions are yours, cut to the function's mark.** Nothing falls back to the presser. A function with no mark may use **no command at all**.
- **It calls no other shared function.**
- **Shared variables: only what the function was lent.** None of the presser's grants, and no `create` or `delete`.
- **The presser's own things** (inventory, place, ship, what they may do) are read as another player's.
- No `eval` or `exec`, and **every press is in the log** of calls (`/shared_function calls`), marked or not.
- **Screens: this one only.** The server holds which function each action is, and checks every screen call against the function's owner and the pressed screen. (A script can reach anything in its own session, so nothing there is trusted.)
- **The function is the one that was shown.** If it has since been changed or deleted, the press is refused and the screen closed. Somebody you let `write` it cannot put their code behind your button.

`get_calling_player()` is the presser, **and a command acts on them**, as for any marked function. What the function prints, the presser sees. The presser needs no grant to press: opening the screen and pressing is the consent.

**Under the screen the client writes whose it is and what its buttons may use** (`From Alex. Its buttons may use: /tp`), outside the tree, where the screen cannot cover or imitate it. A change of a mark resends it.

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

Each ends with its tests, clippy and rustfmt, and a commit.

1. The `ui` crate's new tree, with the pinned pictures unchanged. Cave moved to it.
2. The reader from plain data: every refusal with its place; any tree it accepts survives the wire unchanged (a property test).
3. Server screens with owners and limits, the messages, the client's line and waiting screens, `/screen dismiss`.
4. `server.screens` for your own screens.
5. Screens for others: the permission and the rules of 5.2, with a test for each thing a press must not do: use the presser's command, variable or inventory; run a command with no mark; reach the presser through a second function; `eval`; run code that changed after `show`; touch another screen.

A button press is **the first thing that makes code run without a line being typed**. The rule here (an event runs a function its owner wired, with that owner's marked power and nothing of anyone else's) is meant to be what the review of triggers builds on for events, timers and command blocks (`scripting-spec.md`, gap 1).

## 9. For the owner

1. **The names:** `server.screens.show`, `get_all`; `set`, `replace`, `close`, `is_open`, `viewer`, `owner`; `actions=` and `values=`; the keys and styles of section 3; `/screen dismiss`; `engine:script.show_screens_to_others`. (The key that opens a waiting screen is still to be picked from the free ones.)
2. **When Bob presses Alex's button, should a command act on Bob?** As written it does, which is what lets a travel menu move him (`/tp` takes no player to move). It also means a button labelled "Claim prize" can do to Bob, or to the ship he is aboard, whatever Alex marked; the line under the screen is the guard. The safer alternative, where a press can only do what Alex could do to Bob by typing, needs commands that can name a player first. My recommendation: keep it as written.
3. **On your own screen, may a button run any function of yours** without sharing it (5.1)? I recommend yes.

Choices of mine to overrule if wanted: other players' screens wait to be opened; style names and no colour numbers (adding numbers later is easy, taking them away is not); screens close when their owner leaves; whole screens resent for now; the numbers in sections 5 and 6.

## 10. What was checked

- Run in the script host (2026-12-08, throwaway tests, since deleted): a dict reaches the game as data; a function of a script's cannot; a prelude can keep a script's functions, lambdas and closures included, call them in a later run, and take values as keywords, with nothing of that saved in the session's record.
- Read in the code: today's forms, their messages and limits; that an unmarked function's checks fall back to its caller (`plugin_host/src/host.rs`, `Caller::check`); that a caller's grants are tried before a loan (`plugin_host/src/script_sharing.rs`, `doing_as`); that number keys, Space and Enter press buttons (`game_shell/src/windowed.rs`).
- A second reader went through a first draft against the code and found the gaps that sections 4, 5 and 6 now close.
- **Not checked:** what a press costs in a tick; that the pictures stay unchanged under style names.
