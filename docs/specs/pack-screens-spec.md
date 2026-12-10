# Screen files in packs: a specification

**Status: approved by the owner 2026-12-08, with all four recommendations of section 9.** It is phase 2 of the proposal in `docs/history/interface-survey.md` ("screens and looks become pack files") and follows `screens-spec.md`, whose format it extends.

**What it gives:** with JSON files and no code, a pack author adds screens, restyles the game, replaces or adds to Cave's hotbar and inventory, and translates. A player may restyle their own game on any server.

## 1. Already decided

- One format: the same tree as JSON in a file and as dictionaries in a script (owner, 2026-12-08).
- The game's own screens become files a pack may replace; leaving, settings and "who made this" stay the engine's (owner, 2026-12-08).
- A button press never uses the presser's permissions. A pack file's command runs only if it is open to everyone, or after the presser sees the exact line and agrees (owner, 2026-12-08, survey question 3).
- Pictures and lettering from packs are pixel grids and plain pictures, no font files (owner, 2026-12-08).

## 2. What a pack holds

```
my_pack/
  screens/guide.json                  a new screen, my_pack:guide
  screens/voxunami_cave/hotbar.json   replaces Cave's hotbar (the pack depends on voxunami_cave)
  screen_additions/fuel.json          adds parts to a screen without replacing it
  styles/colours.json                 looks by name
  languages/de.json                   {"my_pack:coins": "Münzen: {gold}"}
  pictures/frame.png                  interface pictures (step 7)
```

The rules are the ones packs have: a pack adds in its own namespace and replaces in the namespaces it depends on, as pictures do (the later pack in dependency order wins, and a warning says so); every problem is reported with its file and the path inside it, all at once; `check-pack` runs the same loader as the server.

**Additions** are what lets two packs both put something in the inventory: `{"to": "voxunami_cave:inventory", "into": "name_of_a_panel", "children": [...]}`. Without `into`, the parts go at the end of the screen. An addition to a screen or panel that is not there is an error, unless it says `"optional": true`, as patches do.

## 3. What the format gains

Cave's inventory, written whole, shows nearly all of it:

```json
{ "type": "screen", "shown": "always",
  "if": {"value": "voxunami_cave:inventory_open"},
  "title": {"key": "voxunami_cave:inventory", "fallback": "Inventory"},
  "place": "end", "style": "voxunami_cave:panel",
  "children": [
    { "type": "each", "list": {"value": "voxunami_cave:carried"}, "as": "stack",
      "children": [
        { "type": "panel", "direction": "row", "style": "voxunami_cave:row", "children": [
          { "type": "swatch", "block": {"value": "stack.block"}, "count": {"value": "stack.count"} },
          { "type": "label", "text": {"value": "stack.name"} } ] } ],
      "empty": [ { "type": "label", "style": "muted",
                   "text": {"key": "voxunami_cave:nothing", "fallback": "nothing"} } ] } ] }
```

- **`each`** repeats its `children` for every item of a list, calling the item what `as` says; `empty` shows when there is none. Past the limit on parts (200) the rest are left out and a last line says how many. **[my choice]**
- **`if` and `unless`**, on any part, take a value that is true or false. There are no comparisons and no sums: a screen file cannot hold code.
- **A value is `name` or `name.field`.** A name with no namespace is **given** by whoever opens the screen. A namespaced one (`voxunami_cave:carried`) is **live**: the player's own window knows it and fills it every frame.
- **`shown: "always"`** makes a screen part of the head-up display. It never takes the keyboard or mouse, so it may have no buttons. One with nothing in it is not drawn.
- **`key`** (such as `"KeyJ"`) lets the player open and close a screen. The game's own keys win; `.keys` says which pack keys were not bound.
- A screen with neither is opened by `.screen NAME`, by a button of another screen, or by a script.

**Styles** replace the five fixed looks with a table that packs add to and change:

```json
{ "voxunami_cave:panel": {"panel": [15, 15, 20]},
  "voxunami_cave:row":   {"panel": [25, 25, 35]},
  "warning":             {"panel": [90, 60, 0], "text": [255, 210, 90]} }
```

A style says `panel`, `text` and `border`; what it leaves out comes from `default`. The five engine names keep their present colours until a pack changes them. Scripts use the same names; colour numbers stay in style files only.

**Languages:** the client's `.language de` chooses; a key with no translation shows its fallback. Block names become keyed texts, so they translate too.

## 4. The live values

Declared by the game with a description and a sample, so that `check-pack` catches a misspelt one, `pack-schema` documents them and a picture can be drawn with no world.

| Value | What it holds |
|---|---|
| `engine:position`, `engine:players` | the position text of the status line; how many are here |
| `voxunami_cave:placeable` | a list: `block`, `name`, `count` (none in creative), `selected` |
| `voxunami_cave:carried` | a list: `block`, `name`, `count` |
| `voxunami_cave:selected` | `block`, `name`, `shape` |
| `voxunami_cave:survival`, `voxunami_cave:inventory_open` | true or false |
| `voxunami_cave:flight` | `seated`, `lines` (the readout as it is now), `speed`, `distance`, `speed_away` as texts, `throttle` from 0 to 1 |

A cockpit dashboard is then a file: `"shown": "always"`, `"if": {"value": "voxunami_cave:flight.seated"}`. The numbers need the server to send them beside the lines it sends now (a new game message). 2048 and Eels offer none at first.

## 5. Who fills, and who opens

| | Opened by | Filled by | Buttons may |
|---|---|---|---|
| A player's screen | `shown`, `key`, `.screen`, `open` | the player's window, from live values | `command`, `open`, `close` |
| A script's screen | `server.screens.show(player, "my_pack:shop", ...)` | the server, from `values=` | `action`, wired by the script |

**A file uses live values or given ones, not both** (a first rule, to keep each side simple). A script's screen then travels as it does today, filled; its values may now be lists and dictionaries, so `screen.set(scores=...)` updates a scoreboard without rebuilding it. The rules of `screens-spec.md` (5 and 6) apply unchanged to a pack screen a script shows.

**Command buttons** (`{"type": "button", "text": "Fly", "command": "/fly"}`):

- **The window always shows the exact line and asks** before sending it as the player's typing. "Open to everyone" is not harmless: `/shared_function grant`, `mark` and `/shared_variable grant` are for everyone, and a silent button could give a stranger your things or your power. So I would not run any silently. **[my choice, question 2]**
- Only `/` lines with no holes (`{`), refused when the file loads. No `.` and no `>`.
- `open` and `close` ask nothing.
- A script's tree may not use `command`, `open` or `close`: they are for files.

**Not in this phase:** a button inside `each`. A press would have to say which row, which belongs with item grids and shops (phase 3). A script builds such a list with a loop, as today.

## 6. A player's own interface folder

`--interface DIRECTORY` holds the same files (`screens`, `screen_additions`, `styles`, `languages`, `pictures`) and applies on top of what the server sends, for this player only. It may restyle everything the format draws, and replace or add to the player's screens.

It is safe to download one from a stranger: it holds no code, it sends nothing without showing the line, and it cannot change the engine's own parts (the line saying whose a screen is, the question before a command).

## 7. For authors

- `voxunami draw-screen GAME SCREEN [--packs DIR] [--size WIDTHxHEIGHT]` writes a picture of a screen filled with the samples, with no window or graphics card.
- `.screen inspect` outlines the parts under the mouse and names each one's file and path.
- Reload without restart (step 8).

## 8. How it is built

Each step ends with its tests, clippy and rustfmt, and a commit. The riskiest claim, that our format can express Cave's own screens, is proved early.

1. `each`, `if`, `unless` and field values in the `ui` crate; filling from plain data. Property tests: filling never exceeds the limits.
2. Styles by name (the wire changes: protocol 22).
3. Cave's hotbar and inventory become files with live values, **drawn to the same pixels as now** (pictures pinned first).
4. Packs: the folders, replacing and adding, languages, the content package, `check-pack`, `pack-schema`, `draw-screen`.
5. Opening: `key`, `.screen`, command buttons with the question; scripts showing pack screens.
6. The player's own folder and the inspector.
7. Pictures: a `picture` part, and picture backgrounds that stretch, tile or keep their borders (the three ways of a Minecraft resource pack, so one can skin us later); replacement letters as a pixel grid. This needs textured drawing in the renderer.
8. Reload without restart.

Steps 1 to 5 are the core; 6 to 8 can follow in any order.

**The other branch** (`graphics-world-painting`: watching files, replacing the package while the world runs, pack archives sent to clients) was merged into `main` before the build began (question 4), with protocol 21.

**Not in this phase:** typing, scrolling, toggles, item grids, tabs, screens on blocks (phase 3); other alphabets (phase 4); importing Minecraft pictures; moving or resizing overlays; gamepad.

## 9. Questions for the owner (all four recommendations taken, 2026-12-08)

1. **The names.** Folders: `screens`, `screen_additions`, `styles`, `languages`, `pictures`. Keys: `shown`, `key`, `each`/`list`/`as`/`empty`, `if`/`unless`, `command`/`open`/`close`, `to`/`into`/`optional`, `panel`/`text`/`border`. Commands: `.screen NAME`, `.screen inspect`, `.language`, `draw-screen`, `--interface`. The values of section 4.
2. **Should a command button always ask first?** I recommend yes. The alternative you also approved earlier, running at once what is open to everyone, makes smoother menus and lets a button act on your own things unasked. A middle way is a short list of harmless commands that run at once, which somebody has to keep right.
3. **May a player's own folder restyle and rearrange their screens on any server?** I recommend yes (confidence high): it is the largest opening for players who run no server.
4. **Merge `graphics-world-painting` into `main` before this is built?** I recommend yes (confidence medium: I have not judged whether that branch is ready, only that the two overlap). The alternative is to build steps 1 to 7 now and pay for a harder merge later.

Choices of mine to overrule if wanted: a file uses live or given values but not both; `if` has no comparisons; long lists are cut with a count; the game's keys win over a pack's; no buttons inside `each` yet.

## 10. What this draft rests on

**Read in the code (2026-12-08):** Cave's hotbar and inventory are built by client plugins (`games/voxunami_cave/src/client.rs`); the flight readout reaches the client as lines of text; packs are read by the server only and reach clients in the content package; the five looks are fixed in `engine/ui/src/screen.rs`; letters are drawn as rectangles; identifiers cannot hold dots, so `name.field` is unambiguous. **Not checked:** that step 3 can match today's pixels; what filling screens every frame costs; how large a package with interface pictures gets (a frame holds at most 16 MiB, and block pictures already travel in it).

## 11. As built

**Step 1 (2026-12-08):** `each` (with `list`, `as`, `children`, `empty`), `if`, `unless` and values with fields, in the `ui` crate; scripts' trees have them too, and a script's values may be lists and dictionaries. Choices made while building:
- The parts a repeat makes lose their `name`s (two rows would share one), and a repeat counts as a level of nesting.
- A value that is missing, or a field that is, is an error; a value or field that **is** none shows nothing (a count of none is no count, a condition of none is false).
- The values of one screen are made of at most 1000 things (a list and each thing in it among them), 8 deep, so that what the server holds is bounded. **[my numbers]**
- A screen whose own condition fails is filled with nothing and takes no input.
- **Checked:** a property test fills repeats of up to 300 rows and the screen is within the limits every time, and what follows the rows is still there.

**Step 2 (2026-12-08):** looks are names, the engine's five or a pack's own; `ui::Styles` holds what files say of them (`panel`, `text`, `border`), and a screen is drawn with it. `text` also colours titles, which stay white until a file says otherwise. Protocol 22 (a look on the wire may be a name). The byte form of the drawn tree (`ui::Ui`), which nothing had sent since phase 1, is gone. **Checked:** the five looks pinned to their old colours; the golden sessions pass with the version put back to 21.

**Step 3 (2026-12-08):** Cave's hotbar and inventory are `games/voxunami_cave/data/screens/`, with their looks in `data/styles/`. Packs have `screens` and `styles` folders (a screen of another pack is replaced by `screens/THEIRS/NAME.json`); the content package carries the files' text, written compactly, and the client reads it with the same reader. A client plugin offers live values by name (`ClientRegistrar::value`). A block's name is a keyed text whose key is the block's own identifier. Not yet: the flight's numbers (`voxunami_cave:flight` has `seated` and `lines`).
- A screen that is always shown may use only live values, and no button.
- **Checked:** the whole drawn tree of both screens was pinned against the Rust code first and the files give the same, to the colour. The golden stream and package lengths grew by what was predicted from the files (Cave 1,103 bytes, the others 2).

**Step 4 (2026-12-08):** `screen_additions` (applied after every pack's replacements, so one pack's addition outlives another's replacement) and `languages` (`.language CODE`); the game declares its live values with samples, and a screen file is checked against them as it loads (a misspelt value or field, or live and given values mixed, is an error); `check-pack` counts screen files; `draw-screen`; the flight's numbers (a game message beside the readout lines); the guide in `pack-format.md`, whose examples the launcher's test loads and draws. (`pack-schema` writes their schemas since step 9.)

**Step 5 (2026-12-08):** a file's `key`, `command`, `open` and `close`; `.screen [NAME|close]`; the window's own question before a command ("Run this command?", changed from "Send" as the owner asked; *No* is button 1 and Escape is no; **no number says yes**: it is clicked, or chosen with Tab or the arrows and pressed); `server.screens.show(player, "pack:name", ...)`. Where it differs or adds:
- A file is a window's or a script's, never both: `command`, `open`, `close`, `key` and `shown` on one side, `action` on the other.
- What a window's buttons do is held by the file and is not in the screen format, so nothing a server or a script sends can carry a command.
- A command is a `/` line of at most 200 plain ASCII letters with no `{` or `}`.
- A key is a letter, a digit or F1 to F12, not one the engine takes (W, A, S, D, T, O). **[my list]**
- One screen of a pack's is open at a time. `open` must name a screen a player can open, checked when the packs load.
- **Checked** in a Cave session: key, question (no, Escape, yes), pages, `.screen`, the game's key winning, a script showing a pack's screen and the refusals.

**Step 6 (2026-12-08):** `--interface DIRECTORY` holds `screens`, `screen_additions`, `styles` and `languages` over what the server sends, for that window; its own new screens are `my:name`, and it may change any namespace. A folder with anything wrong in it is left out whole and each problem is printed. (`.screen inspect` was built at step 10.)

**Step 8 (2026-12-08):** `/reload` and `--watch` on a server already carried the screens, being part of the package; a script can show a screen that a reload added. A window's `.reload interface` (and `--watch`) reads the player's own folder again. **Checked** through a real server thread for the server's half; the window's own reload was not tried (it needs a window).

**Step 7 (pictures and lettering): not built.** It needs textured drawing in the renderer, which today draws every letter and panel as flat rectangles; it is held for the owner to ask for after trying the rest.

**Step 9 (2026-12-10): wording and schemas.** What a message says of a file's rule is said as what must be ("a button must have only one of these: action, command, open, close"), never in the plain present, which reads as a report of what the author did; the owner asked for it, with the question before a command as "Run this command?". `pack-schema` writes `screen.schema.json`, `screen_addition.schema.json`, `style.schema.json` and `language.schema.json`: the keys of every part come from `ui::PART_KINDS`, the table the reader goes by, the limits from the reader's own constants, and the game's live values (with what each holds) are listed beside every `{"value": ...}`.
- **Checked:** a corpus of 109 files and five sweeps (a good file damaged in every place by each of 17 replacements, 1,853 in all, all tried) show the schema and the loader judging alike; what only the loader can know (a value or screen that is not there, a file for a window and a script at once) is listed with its reason and must be accepted by the schema and refused by the loader. 16 mutations of the generator were tried: 15 caught, 1 equivalent. The limits are pinned to the letter (80 letters, 8 parameters, a command of 200).
- **A finding:** the reader takes a key that holds `null` as left out (a script's `None`); the schema refuses it, since in a JSON file it is almost always a slip. Said in the guide.
- Cave's own screens and looks are checked against the schemas written for Cave.

**Step 10 (2026-12-10): the inspector.** `Screen::filled_traced` says, for every part of what it makes, its place in the file (`children[1].children[0]`, `empty[0]`) and which row of each repeat around it it was made for (`Trace`, `Origin`, the shape of the tree `drawn` makes; `Trace::at` follows a place down it). The layout (`Layout::areas`, `part_at`, `area_of`) says where every part landed by its place in the tree as it was given, so text broken into lines is one part and what was cut is not named. `.screen inspect` keeps the traces of the always-shown screens and the open one only while it is on, and the window outlines the part under the pointer (the crosshair while the mouse is captured, as paint mode has it) and names it at the bottom; a screen a script shows and what the game's code draws say so. `draw-screen --inspect` outlines every part and prints a line for each.
- **Checked:** by tests for each layer (traces 9, areas 10, the window's screen 7, Cave's hotbar and an opened screen 2, `draw-screen` 2 and an end-to-end run); mutations of the new code in all three layers, all caught but two that are equivalent in the layout (a `pop` that a `zip` makes no difference to, and a minimum of equal numbers), after tests were added for four that survived at first (the rows left out by the work limit, the outline's bottom edge, a question's areas, two screens' traces). **Looked at**, by writing a picture with `--inspect` and reading it: Cave's inventory has its screen, row panel, swatch and label outlined in four colours. **Not tried in a real window:** the pointer, the crosshair and the caption over a live frame.
- **Cost:** none while it is off (the traces are not made); on, a path string and a vector for each part of an always-shown screen, each frame.
- **A choice of mine:** rows are counted from 0, like the places in the file, and said in words (`row 1, then row 4`).

**A second reader (2026-12-08)** attacked steps 1 to 8 and found what the tests had not; each now has a test that failed first, but for the two noted.
- A tall pack screen pushed the question below the window, where a pack could then have it answered unseen. The engine's questions are now laid out by themselves, over everything, and nothing under them can be clicked.
- The question could be answered by the key or click meant for the button under it. Numbers no longer say yes, a held key presses nothing again, and a yes within half a second of the question is dropped. (The held key is the window's, not tested.)
- Repeats nested over long lists that made nothing ran for hours, **on the server** for any script that shows a screen. Filling a screen is now at most 10,000 steps.
- The same froze a client; also a window now draws at most 32 always-shown screens and works each live value out once a frame. **[my numbers]** (The 32 is not tested.)
- Non-ASCII in a command did not draw as what was sent. Commands are ASCII.
