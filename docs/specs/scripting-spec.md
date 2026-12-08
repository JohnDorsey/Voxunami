# Scripting and the command line: a specification

**Status: a draft written on 2026-11-23; the spikes of section 12 were run on 2026-11-24 and their findings are in sections 4.2, 4.4, 9.1 and 9.3 (the programs are in `docs/history/spikes/scripting/monty_line_spikes/`, the numbers in `docs/history/spikes/scripting/monty_line_spikes_results_2026-11-24.txt`); the owner answered S1 to S9 with yes on 2026-11-24; phase 1 (chat and nicknames, section 5) and phase 2 (the line language, after 4.7) are built.** It follows the owner's rule, "let's not build anything until we have a good design and plan". It makes concrete the decisions the owner gave in four rounds of questions (2026-11-22 and 2026-11-23) and in the answers to the ten questions at the end of `permissions-survey.md` (2026-11-23). Branch `scripting-integration`.

**What it is.** Monty (the owner's fork of a sandboxed Python-like interpreter, see `monty-step-budget-plan.md`) comes into the game by way of the chat and the command line: a line may hold *holes*, `{/slash_text}`, `{.dot_text}` and `{>monty_text}`, that nest in any structure, and later command blocks run the same lines. Players keep functions, scripts and shared variables that survive sign-off and restart. Under all of it sits a permission system, because a public server with strangers is expected.

**How to read the tags.** **[decided]** the owner chose it, with the date. **[read]** I read it in the code on 2026-11-22 or 2026-11-23; nothing was run. **[proposed]** my design, an opinion with a confidence where it matters. **[open]** nobody has decided and the section says what is needed. A claim about Monty's behaviour that I did not run is marked **[not run]**.

## 1. What this has to do

The owner's needs, in their words as far as they were given:

- A chat first (plain text to other players), then the holes. `{/tp 50 65 {>server.players.get_by_nickname("Alex").z + 5}}` is the model line: a Monty value inside a server command, inside a client command if you like. **[decided]**
- Later the same lines run in **command blocks**. **[decided]**
- Players **define functions and scripts that persist** across sign-off and server restart, and **share variables** between ships and blocks. **[decided]**
- **Privacy, collaboration and server automation** at once. **[decided]**
- It should **feel Pythonic**: `{>1+1}` prints `2` in the chat. **[decided]**
- Strangers on public servers someday, so **roles, teams and grants per command, per pack and (later) per tag**. **[decided]** Tags are **not in the first version** (P2).

The research behind the permission half is `permissions-survey.md`, with its five notes in `docs/history/permissions-survey/`. This spec does not repeat it; it cites decisions by their D and P numbers.

## 2. Words used

| Word | Meaning |
|---|---|
| **Line** | What one player types and sends: at most 1,024 bytes, control characters stripped **[read]**. |
| **Sigil** | The first character that says which language follows: `/` a server command, `.` a client command, `>` Monty code. |
| **Hole** | `{` sigil text `}` inside a line. Its value replaces it. |
| **Slot** | An argument of a command that has a kind (Word, Number, Integer, Identifier, Rest). A hole that is a whole argument fills a slot with a typed value. |
| **Actor** | Whoever the server says is doing something: a player, the console, a command block, a function. |
| **Group** | A named set of actors that permissions are given to. `op`, `everyone` are built in. |
| **Root** | The keys listed as owners of a dedicated server, and the console. They may do anything, and nothing may take that from them. |
| **Permission id** | The name of one thing that can be allowed or denied, `pack:command.subcommand`. |
| **Marked function** | A function whose owner marked it to run with the owner's power. |

## 3. What the code has today

All **[read]** on 2026-11-22 and 2026-11-23 unless said:

- **No chat.** The input is a command line that opens only on `/` or `.` (`command_entry.rs`). One line, at most 1,024 bytes (`MAXIMUM_COMMAND_LENGTH`; more is a protocol violation), 8x8 ASCII font, no text-input fields (`ui-spec.md` defers them).
- **No names.** A player is an Ed25519 public key (`PlayerKey`) made once per install and kept in an identity file of 32 secret bytes (`engine/identity`); there are "no names, passwords or servers that know players" (`players-and-ships.md`).
- **No permissions.** `CommandSpec` has none by decision (Phase 25, `messages-and-commands-spec.md`); `/gamemode` lets any player change the whole world's mode. There is no operator concept anywhere. The server's commands are `help`, `level`, `gamemode`, `light`, `fly`, `thrusters`, `tp`, `ship`; none is in `plugins/*`.
- **Commands return nothing.** A handler gets `(context, client, arguments)` and writes text lines with `reply`. `Context.client` is `Option<ClientId>`, so a handler can already run without a client, but it has no idea who the actor is.
- **`Rest` is a list of words.** `Arguments::rest` gives `&[&str]`, split on whitespace; `/tp` takes a `where` Word and a `numbers` Rest, and `/ship`, `/level`, `/gamemode`, `/light` also take a `Rest` and split it in the handler. `CommandLine::parse` splits on whitespace and strips an optional leading `/`.
- **Nothing about a player is saved.** `SaveScope` is `Global` or `PerGrid`. A per-player scope is new. Block data (a chest's contents) is deferred (`entities-spec.md` 2.9), and command blocks need it.
- **Positions** are a brick plus an f64 offset (128-bit voxel coordinates), so a Python float is lossy far out.
- **Monty.** Deterministic step budget and memory limit **[read, built 2026-11-16]**; `MontyRepl` with `feed_run`, `feed_start`, `call_function`; `feed_run` returns the last expression's value (Monty's own test asserts `1 + 1` gives 2; **[not run]** by me). Host objects (lazy attributes, method calls) exist, but the instance store does not travel with a dump: a restored session holds dead proxies. (Corrected 2026-12-01: that is the Python package's own bookkeeping. In the interpreter a stored host object still reaches the host after a dump and load, by its id: `scripting-data-review.md` section 1.) `call_function` errors on a host call (use `feed_start`). Every built-in module is loaded unconditionally by `load_module` (`bytecode/vm/mod.rs:2184`), so there is no host switch. `re.sub` on large input cannot be interrupted (4 MB takes 40 to 70 s, `FORK.md`).

## 4. The line language

### 4.1 Which language a line is in

- A line whose first character is `/` is a server command, `.` a client command, `>` Monty code. **[decided]** (top-level lines need no braces.)
- Any other line is **chat** (section 5). **[decided]**
- Inside a line, a hole is `{` immediately followed by a sigil. A `{` followed by anything else is plain text, so ordinary braces in chat need no escape. **[proposed]**
- `{*` and `{**` after a brace are reserved for unpacking (`{*>...}`, `{**>...}`), later; today they are an error. The reason: `**` maps by argument *name*, so argument names must be valid Python identifiers (`on|off` in the usage of `.shadows` is not one; the spec names must be clean when subcommands arrive). **[decided]**

### 4.2 The scanner

Each sigil picks its own scanner for where the hole ends. **[decided]**

- **`/` and `.` text:** the hole ends at the first unescaped `}` that does not belong to a nested hole. Only sigil-started holes nest; a bare `{hi` inside the text is plain, so a following `}` ends the hole. To say `{hi}` there, write `\{hi\}`. **[proposed]**
- **`>` code:** the hole ends at the `}` that closes it as Python's lexical rules see it: brackets nest, and strings, f-strings (with their own fields and format specs), triple quotes and escapes hide their braces, so dictionary and set literals work (`{>{"a": 1}["a"]}`). **[decided: the owner approved "sigil picks the sub-language and its scanner"]** **Measured (spike S2, 2026-11-24):** a hand-written scanner of about 100 lines and a scanner driven by ruff's token stream (ruff's lexer is the tokenizer Monty itself uses) agree on all 4,000 generated expressions full of braces, quotes and backslashes, with random tails after the hole; Monty compiled all 3,000 generated expressions it was given; four deliberate breakages of the hand-written scanner (a backslash skipping one byte, no `{{` literal, no triple quotes, an f-string field not entered) were each caught; a brace counter was wrong on 1,560 of 2,000. On 60,000 random strings of brace-and-quote soup the two agree on 57,989 and differ only on `#` and on newlines. **Proposed:** use the hand-written scanner (the game need not link a parser to find an end), and keep the differential test against ruff's tokens in the game's own tests, so that a change in Monty's lexer is a failing test, not a silent drift. **`#` is an ordinary character in a hole** (ruff would read it as a comment that hides the closing brace; a line holds no newline), and **blanks right after `{>` are stripped** before Monty sees the code, because Monty reads a leading blank as indentation (`SyntaxError: Unexpected indentation`, checked).
- **`{.}` holes are allowed inside `>` code; `{/` and `{>` are not, yet** **[decided 2026-11-24 for `{.}`; the rest proposed]**. Inside `>` code, outside string literals, a `{.` followed by a letter starts a client-command hole, and anything else after `{.` is Python: `{.5}` and `{...}` are valid sets (found by spike S2), so a set whose first item starts with a dot is written as it is, or `\{.5\}`, or `set([.5])`. Because the client runs a `{.}` hole before the line is sent, **its result enters the code as a literal, never as code**: a string becomes a Python string literal (quotes and backslashes escaped), a number a number. To use it as a number write `float({.x})`. `{/` and `{>` followed by anything inside code (never valid Python: no valid snippet in 19,729 random ones had them) stay reserved and are an error; scripts call server commands by typed calls (S6). **[proposed]**
- **Escapes inside `>` code** are decoded only outside string literals, where a backslash is never valid Python; inside a string literal a backslash is Python's own, so `"a\\b"` means what Python says. **[proposed]**
- **Depth** is limited (eight levels, **[proposed]**, a number to measure, not a principle) and a deeper line is an error.
- A hole may not stand in the name of a command or subcommand. Holes are for arguments only. **[proposed]**

### 4.3 Escapes

Only three, and only these. **[decided 2026-11-23]**

| Written | Means |
|---|---|
| `\\` | one backslash |
| `\{` | a literal `{` |
| `\}` | a literal `}` |

- Any other backslash stays as it is: `\n` is a backslash and an `n`, there are no newlines, no `\xNN`, no quotes and no backslash-space. No quoting is added.
- **Decoded once, after scanning, per layer.** The scanner works on the raw text so that `\}` never closes a hole. Each language then decodes its own layer (for `>`, Monty's own string escapes are Monty's business and run inside Monty).
- **Results are never rescanned and never decoded again.** A value that comes out of a hole and holds `{` or `\` is plain text where it lands. This is what stops one player's text from becoming code in a command block.
- **A result from a client hole (`{.}`) spliced into a `/` line is escaped** (`\`, `{`, `}` each get a backslash), because the client's text was produced where the server cannot see it. **[decided]**

### 4.4 Evaluating a line

Innermost first, left to right; **any failure aborts the whole line** and the error names the hole (its number and where it starts in the line). Side effects of holes already evaluated are not undone, and the error says so. **[decided; the last sentence is mine]**

1. The scanner builds a tree. The outermost language and the command it names are known before anything runs, so the kind of each argument a hole lands in is known.
2. Each hole is evaluated and gives a value (4.5).
3. The outer command is built from its text and its values and checked against its `CommandSpec`, then permission-checked (section 7), then run.

**Cost of a line.** One step budget and one memory limit cover the whole line, so nesting cannot multiply the cost. Each hole result is limited to 1,024 bytes of text and the whole expanded line to 1,024 bytes. **[proposed]** **Measured (spike S4, 2026-11-24, release build, Windows, in process):** a line of `1 + 1` costs 4 steps and 3 us; `f(1)` 8 steps, 3 us; a host call 1.4 us (4.2 us for a whole line that is one call, name look-up included); 100 calls in one line 143 us. A step is 4 to 16 ns on ordinary bytecode, so 100,000 steps are about 0.5 to 1.5 ms: `fib(20)` is 252,000 steps and 1.9 ms, `fib(25)` 2.8 million steps and 45 ms. A runaway `while True` stopped at 10,240, 100,096 and 1,000,192 steps for limits of 10,000, 100,000 and 1,000,000, at the same loop count in each of three runs (the same cut-off). **Proposed defaults, a setting each:** 200,000 steps for a line typed in chat (about 1 to 3 ms), more for a registered script (to be set in phase 5 from a measurement of real scripts). Steps bound bytecode, not one huge native operation (the 2026-11-16 audit found single calls that run for seconds), so the memory limit and the removal of `re` stay.

### 4.5 Values, and what a hole is worth where

This is the "typed slots" decision. **[decided]**

- **A hole that is a whole argument of a typed slot** fills it with a typed value: `Number` takes an int or float (never a bool, NaN or infinity), `Integer` an int, `Identifier` a string that parses as a namespaced id, `Word` a string with no whitespace or control character. A value of the wrong kind is an error naming the slot; nothing is converted by guessing.
- **A hole inside a `Rest` argument, or in chat, is spliced as text:** `str()` of the value. A spliced value that holds spaces becomes more words, which is what pasted text does, and it is the *only* place text is spliced. Because `Rest` is a list of words, this is also the one place a stranger's text could change a command's meaning; section 6.2 closes it for nicknames.
- **What a hole gives** (Pythonic, **[decided]**): `{>...}` gives the value of its last expression; `{/cmd}` gives what the command returns, **`None` unless the command says otherwise**; `{.cmd}` the same for client commands (a string today).
- **A bare top-level line prints like the Python REPL:** `print()` output first, then `repr` of a value that is not `None`. So `>1+1` prints `2`, `>"a"` prints `'a'`, `>x = 3` prints nothing. A `/` line prints the command's replies as it does today and does not print its return value.

### 4.6 What a command returns

A handler may return a small `CommandValue` (None, bool, integer, number, text, list of values, and a plugin-defined record later) besides what it `reply`s. The default is `None`, so no command has to change. **[proposed]** `/tp` and the like keep working unchanged.

### 4.7 Examples

| Line | Meaning |
|---|---|
| `>1+1` | prints `2` |
| `/tp 50 65 {>server.players.get_by_nickname("Alex").z + 5}` | the hole is inside `/tp`'s `Rest` today, so its value is pasted as text; the owner's model line, with the name look-up the owner chose (section 8.3) |
| `>{"a": 1}["a"]` | a top-level `>` line takes the rest as code; no hole, so braces are just Monty's |
| `hello {>1+1} there` | chat; the hole runs as the sender and the chat says `hello 2 there` (see S3 for whether chat may hold holes at all) |
| `/cmd \{>1+1\}` | the text `{>1+1}` goes to the command as plain text |

### As built (phase 2, 2026-11-24)

The line language is the new crate `engine/line_language`, which knows no command and no interpreter: `scan` finds the holes and decodes the escapes, `evaluate` runs them and hands each command to a `Runner` as a `Call` (a name and the words after it), and `resolve_client_holes` is what the window does to a line before it sends it (since phase 3 it is `WindowLine`, which can wait: see after 8.1). The server's `Runner` is in `plugin_host` (`command_received` is `scan` then `evaluate`), the window's in `game_shell` (`.` lines are evaluated, `/` and `>` lines went through `ClientHost::line_for_the_server`, which `Session::send_command_line` called; now both go through `ClientHost::go_on`). What differs from the text above, or was not said there:

- **Numbers.** Depth 8 and 1,024 bytes are as proposed; a line may hold at most **64 holes** (new, a number to measure: each hole runs a command, so a line must not hold a crowd of them). A hole's result is at most 1,024 bytes and the line it makes at most 1,024 (the wire's limit, checked in the window with the sigil counted, so the window never sends a line the server would call a protocol violation).
- **Typed slots** are as in 4.5, in `CommandSpec::parse_items`: a number takes a whole number or a finite one with a fraction and never a truth value, a whole number only a whole number (not `2.0`), a word and an identifier only text, and **the text `5` does not fill a number**. A word is made of text and a hole (`a{/x}`) only in the argument that takes the rest. A result with blanks in it is more words in a `Rest` and one value anywhere else (a `Word` refuses it).
- **A command returns by `Context::give(value)`**, not by its return value, so no handler had to change; `Context::fail(message)` says it failed, and the line stops. **No existing command calls `fail` yet**: `/tp`, `/level` and the others reply their own errors as they always did, so a line goes on after them (S12).
- **Errors** read `hole 2 (at character 9): usage: /go X`, the character counted with the sigil as the first, and say when holes before it had already run (`1 hole before it already ran and is not undone`). The line that fails in its own command, after its holes ran, says the same without naming a hole.
- **Replies of a command inside a hole are shown** to the player in the order they happen, before the outer command's (S13).
- **A `{.}` hole is run by the window before the line is sent** and replaced by its answer: in command text as text with `\`, `{` and `}` escaped (a result is never read as a hole, tested with arbitrary text), with control characters dropped; in code as a Python literal (`'Alex'`, `7`, `0.5`; a quote or a backslash in a string is escaped). A `{.}` hole with a `{/` or `{>` hole in it was refused until phase 3: the window could not wait for the server in the middle of a line (S11). Now `{/` is waited for, and `{>` answers that code cannot be run yet. The rest of the line goes as it was typed, byte for byte.
- **A line that starts with `/` and has a hole that is never closed** is refused by the window (nothing is sent); the server refuses the same line from a client that sent it anyway.
- **`>`**: the scanner knows code (the end of a `{>}` hole, the strings, the escapes outside strings, `{.` and a letter as a window hole, `{/` and `{>` refused) and the window turns `{.}` holes inside code into literals, but **nothing runs code**: a `{>}` hole on the server answers `code cannot be run yet: scripts are not built`, and a line that starts with `>` is answered the same by the window. (Phase 5 runs it: see "As built (phase 5, second piece)" after 9.1.)
- **Chat holds no holes yet**: a chat line is plain text, braces and all (S3 is answered by phase 5, which brings the permission to run them).
- **Floats are written as Python writes them** (`2.0`, `1e+16`, `1.5e-05`; checked against the output of Python 3 on 30 numbers) from Rust's own shortest digits, which use no `libm`. Text in a list or a code literal is quoted as Python quotes it, except that a character Python cannot print but is not a control character is left as it is.

## 5. Chat

The owner asked for **a real chat first** (Q1). **[decided]**

- Plain text from one player to the others, with the sender's nickname. The command line stays.
- **Proposed:** a key (Enter or T) opens the box; a line with no sigil is chat; `/`, `.`, `>` are commands as today. A new server-to-client message `chat` (sender key, nickname, text, tick) is in the stream, so a replay shows it. Client-side rate limit and a server-side one. The text is plain: no holes run unless S3 says so; control characters are stripped; the length stays 1,024 bytes.
- Chat is itself a permission, `engine:chat.say`, class `change` (anyone speaks by default). Muting is a **guardrail deny** (7.4), not a special case.
- The box today has no multi-line and no text fields. (Until 2026-12-07: code has an editor box now.) The font is ASCII 8x8, so nicknames and chat are ASCII until the font changes. **[read]**

### As built (phase 1, 2026-11-24)

Chat and nicknames are built as 5 and 6.1 say, with these details: the protocol is version 14 (`Hello` carries the name asked for, `Welcome` the nickname made, `Chat` goes each way); the server makes the nickname when the proof is accepted, from the nicknames of the players joined at that moment (so two players who join in one tick get `Alex` and `Alex_2` in client-id order); chat is limited to a burst of 5 lines and then one line every 10 ticks (`ServerConfig::chat_burst`, `chat_ticks_between_lines`), and a player over it is told once a tick; `T` opens the chat line, `/` and `.` open it for a command, and a sent line is classified by its first character alone, so a line that used to be run as a server command because the slash was optional is now chat; `>` answers that scripts are not built. The key is `T`, not Enter, because Enter is what a player presses to confirm. Not built: holes (phase 2), the permission `engine:chat.say` and muting (phase 4), and the nickname in `/players`-style listings (there are none). Results: `docs/history/build-log.md` "Phase S1".

## 6. Who is acting

### 6.1 Identity and nicknames

- The key is who a player is. A nickname is an unverified label, sent at join, unique per server, and never used for authority. **[decided]**
- **Nicknames allow only A-Z, a-z, 0-9 and the underscore, at most 32 characters.** **[decided 2026-11-23, P8]** At least one. The server enforces it; a client name with other characters is not refused but made safe: other characters become `_`, an empty name becomes `player`. **[proposed]**
- **Uniqueness:** compared without regard to case (so `alex` cannot pass for `Alex`); a second player asking for a taken name gets a suffix `_2`, `_3`, kept within 32 characters. **[proposed, S5]** A nickname belongs to whoever holds it while connected; a grant is never made against a nickname.
- The server prints the first eight characters of the key's hexadecimal form beside the nickname in logs, so that two players who were both `Alex` on different days can be told apart (P8). **[proposed]**
- The join message carries the nickname, which changes the protocol and bumps its version; the recorded sessions are repinned for it with the cause checked, not assumed, as the identity change in 27e was.

### 6.2 Why the character set is also a safety rule

A stranger chooses their nickname. If a command block with operator power builds a command from `{>nearest.nickname}` and the value lands in a `Rest` argument as text, a space or another word in the nickname becomes extra arguments, which is a *confused deputy* (Shiro documents the same shape: a separator in a user-supplied id changes the meaning of a grant). With the character set above there is nothing in a nickname to split or to start a hole. **[inference, `permissions-survey.md` open problem 2]**

### 6.3 Actors

Every action has an actor, written in the log in full **[proposed, D6]**:

| Actor | Looks like in the log | Its power |
|---|---|---|
| A player | `Alex (a1b2c3d4)` | their groups, looked up at each use |
| The console | `console` | root |
| An owned command block | `block at x,y,z owned by a1b2c3d4` | the owner's groups, looked up **at each run** (a banned owner's blocks lose power at once) |
| An ownerless command block | `server block` | the `op` group, no identity **[decided]** |
| An unmarked function | the caller | the caller's power, the owner's data **[decided]** |
| A marked function | `function f of a1b2c3d4 on behalf of Alex` | the owner's power within the ceiling (9.4) |

**Permission-administration commands refuse every actor that is not a person or the console**, unless an op has allowed it on purpose. **[decided 2026-11-23, P5]** (A real mod, FTB Ranks, had this hole in 26.1.2.4.)

## 7. Permissions

Decisions P1 to P7 and P9 are **[decided 2026-11-23]**; the parts the owner did not rule on are **[proposed]**.

### 7.1 What a permission is

- Every command and subcommand has an id `pack:command.subcommand` (the subcommands being in `CommandSpec`, 8.1) and a **class** from a short fixed list: **read, change, permission, automation**. **[decided, P2]**
- A grant names an exact id, a subtree (`pack:ship.*`, meaning everything below `ship`, never a text pattern), a pack (`pack:*`) or a class. An empty part is an error. **[proposed]**
- **No tags in the first version.** **[decided, P2]** The design must not shut them out: a tag would be a fifth kind of target, and the open problem (7.3) is written down for then.
- A rename must not lose grants: grants are against ids, and a grant that points at no id is listed by `/perm` as dangling, not deleted. **[proposed]**
- Who may run `>` (Monty code) is a permission, `engine:script.run`, class `automation`, so that creating automation is itself a privilege. Default: ops only on a server, everyone in singleplayer. **[proposed, S2]**

### 7.2 Groups and actors

- An actor holds a **set of groups**; permissions are the **union**. `op` and `everyone` are built in, and `everyone` is editable like any other group. **[decided, R3]**
- A group's **rank** is a number that only says who may manage whom. There are no weights and no order of groups. **[proposed, D4]**
- A new key starts in `everyone`, which has the weakest set. Safety rests on that, because a fresh key costs a griefer nothing.
- **Op-only by default:** `gamemode`, `light`, `tp`. Everything else in the game's own pack starts open. **[decided]** It is the same mechanism as a pack's proposed default (7.5).
- **Singleplayer:** the local player is op, and root since there is no one else. **[proposed, S8]**

### 7.3 Which rule wins

The owner approved two layers (P1). **[decided]**

- **Layer 1, everyday rules** (groups, teams, personal grants): the **narrower rule wins**. "Alice is the exception" is one added rule.
- **Layer 2, guardrails**, written only by root: **a deny here always wins** and nothing local undoes it. Bans, quarantine, "nobody may". The weak spot of the one study (a group-wide ban a personal allow defeated) is why safety denies live here.
- **Narrower** needs a definition, because a rule is narrow in two ways, *who* and *what*. **[decided 2026-11-30: the study's authors' rule]** What: an exact id beats a subtree (a deeper one beats a shallower one) beats a pack beats a class. Who: a personal rule beats a group's, a group's beats `everyone`. A rule beats another only when it is at least as narrow in both and narrower in one. Of the rules that nothing beats, **a deny wins**: so a conflict in both ways (a team's deny of one command against a person's allow of everything) refuses. This replaces the draft's S1 ("what first, then who"), which did not say that it differed from the study's; why and what was looked at: `permissions-playtest.md`, "Without testers".
- **A deny of a command covers its subcommands; an allow does not.** **[decided 2026-11-30]** A deny of `/gamemode` stops `/gamemode creative` too; it counts there as a deny of everything below `gamemode`. An allow of `/gamemode` allows `/gamemode` alone.
- **A deny of a class** is the weakest deny there is among everyday rules (any allow of a pack beats it): one that must hold is written as a ban. **[decided 2026-11-30]**
- **Never join two layers with OR.** A decision is the guardrail answer first, then the everyday answer. (Paper's "level passes OR node passes" can never take power from an op.) **[decided in effect, `permissions-survey.md` open problem 4]**
- Print the rule in two sentences in `help`, and make every explanation quote the sentence that applied.
- The `op` group is an allow on the whole tree at the lowest everyday rank, so that an explicit deny on one command can still apply to ops; guardrail denies bind ops too. Root and the console are not bound by the everyday layer, and a root key cannot be denied (7.7). **[proposed]**

### 7.4 What a decision looks like

The check returns a **record**, never a bare yes or no. **[decided, P7]**

```
Decision { allowed, layer, rule, source (group or grant), actor chain (incl. "on behalf of"), overridden rules }
```

Three typed queries are built on it in the first release, each naming **every** deciding rule: **`why`** (player, action), **`what`** (player: all they may do), **`who`** (action: all who may). The refused player sees what is missing in words; an op sees the whole record. A small buffer of recent refusals per player answers "why was Alice refused a minute ago" without tracing having been switched on. **[proposed, D7]**

### 7.5 Packs

- A pack declares a **proposed default** for each of its commands: nobody, op or everyone. The proposal is a **live bottom layer** evaluated at each check, not a copy written into a group, so an update or uninstall takes effect. The admin's rules sit above it. A server switch ignores pack proposals. **[decided, P3]**
- Packs start **closed**: a pack that proposes nothing is denied. At install the admin sees "15 new commands: 9 read, 4 change, 2 permission; proposed default: nobody", and `/perm new` lists what arrived and has no grant. **[decided, P3]**

### 7.6 Delegation

- One engine rule: **you may grant only what you hold, in the scope you hold it.** **[decided, P4]**
- Plus **management grants** per group ("may add and remove members of group `red`"). Root and the console are unrestricted and always logged.

### 7.7 Time, history, lockout

- **A grant may carry an expiry**, typed as a duration (`for 1h`), converted at the server's fixed tick rate and **stored as a game tick**, checked at each lookup. It must never be wall-clock time (hard rule). **[decided, P6]** (The conversion rate and its rounding are a number the code owns, not this spec.)
- **An append-only change log** (who, what, when as a tick, from which actor) from the first release; **undo later**. **[decided, P6]**
- **A ban** is a guardrail deny on the key. `revoke all` cannot strip a root key. The root list is a server file; the console is always root; an empty list always means **nobody**, never everybody. **[proposed, D9]**

### 7.8 The first start of a dedicated server (P9)

The owner agreed "yes for now" and asked what the setup code and the key file are. **[decided in principle; the detail is mine]**

- **The player's key file** is the identity file of 32 secret bytes (`identity` in the game's data folder, or `--identity FILE`). The public key is worked out from it and is who the player is. It is the thing a player must keep.
- **The server's root list** is a *different* file on the server: the public keys that are root. A dedicated server needs one, and a new server has none.
- **The setup code:** if the server finds no root key on start, it prints a one-time code (at least 64 bits from the operating system's randomness) **only on its console**. The first player to run `/perm become_root CODE` in the game becomes root, the server writes their public key into the root list, and the code is destroyed. A new code is made at each start for as long as no root key exists. Wrong attempts are counted and slowed, and the code is never in a log a player can read.
- The old route stays: an admin may write a public key into the root list by hand (`--root KEY` or the file), and a client command shows a player's own public key to copy.
- Why: a stranger can walk up to a new server, and nobody should have to copy a 64-character public key into a file by hand. The same trick is TShock's. **[`permissions-survey.md` D9]**

### 7.9 The commands an admin types

One grammar for every change **[proposed, D10]**, each printing a summary of what changed, and `help` listing only what the asker may run:

| Command | Does |
|---|---|
| `/perm grant WHO WHAT [for TIME]` | allow (a player, a group; an id, subtree, pack or class) |
| `/perm deny WHO WHAT [for TIME]` | deny; `/perm deny` in the guardrail layer is root-only (`/perm ban`) |
| `/perm revoke WHO WHAT` | remove a rule |
| `/perm group ...` | create, delete, add, remove, rank |
| `/perm why PLAYER ACTION`, `/perm what PLAYER`, `/perm who ACTION` | the three queries (7.4) |
| `/perm new` | commands that arrived and have no grant yet |
| `/perm log [N]` | the change log |
| `/perm export`, `/perm import` | the whole rule set as one string, for backup (later) |
| `/perm become_root CODE` | on a server with no root key yet, the first player to give the console's one-time code becomes root (7.8) |

### As built (phase 4a, actors and ops, 2026-11-29)

The check is in `engine/plugin_host` (`permission.rs`, and `/perm` in `perm_command.rs`). What differs from the text above, or was not said there:

- **Actors** are a player (their key; the nickname is only for reading) and the console. Command blocks and functions get theirs with their phases.
- **The check** runs after a call has been read against its tree and before it runs, for every command of the server, those in holes and those the window waits for included. It gives a record (`Decision { allowed, rule }`; the other fields of 7.4 come with the rules they describe). A refusal is a failure (S12) with words: `you may not use /tp: it is for ops`.
- **Whom a command is for** is said on its tree (`CommandSpec::default_access`: everyone, ops or nobody), inherited by subcommands. This is the pack's proposal of 7.5, with nothing above it yet to override it. In Cave `/gamemode`, `/light` and `/tp` are for ops, **their reading forms too** (`/gamemode` alone, `/tp` alone), as "op-only: gamemode, light, tp" says.
- **The groups** are `op` and `everyone`, and the only rule of them is that. `/perm group add|remove|members op PLAYER` (a connected player's nickname, without regard to case, or anyone's key). **Only root and the console may use `/perm group`**; delegation (7.6) is 4b's. A bare `/perm` says what you are, to anyone.
- **`/help` and the list of commands** show each player only what they may use. `/help NAME` for a command that is not for them says whom it is for. `/perm` is listed only for one who can do something with it besides asking what they are.
- **The ops are in a server file, not in the world** (the owner, 2026-11-30; the first build saved them in the world, so a world someone else made brought its op list with it, and its maker was an op wherever it was run). The list is like the root list: one key a line, named with `--ops FILE` on a dedicated server, else the world file's name with `.ops`; a hosted game and singleplayer use the file beside the world; with no world file and no `--ops`, the ops last as long as the server. It is read at start (a bad line stops the start) and written at each change, not with the world. If it cannot be written, the change stands until the server stops and the command fails and says so. The two lists cannot be the same file. A world saved by the first build keeps its `engine:permissions` section, unread, like any data nobody knows.
- **Who is root is not in the world either** (`Roots`, said by the program that runs the server, as `Ops` are). Singleplayer, hosted over the network or not (`--host`): the key of the player at this computer, and nobody else. A server only this process reaches (tests, screenshots): everyone. A dedicated server: a text file of keys, one a line (`--roots FILE`, else the world file's name with `.roots`), to which `--root KEY` adds; a line that is not a key stops the server from starting. `HostSettings` says nobody unless told.
- **The setup code** (7.8) is printed on the dedicated server's console while the list is empty: 64 bits as four groups of four hexadecimal digits, dashes and case ignored. After a wrong code nobody's attempt counts for 100 ticks (5 s), and the console is told who tried and how often, never the code.
- **The console** is the standard input of a dedicated server. A line is a command with or without its slash; `/help` and `/perm` work there, and a command of a game answers that it needs a player.
- **`.key`** shows a player their public key.
- No protocol change.
- **Not built, with 4b:** grants and the two layers, delegation, expiry, the change log, `why/what/who`, `/perm new`.
- **Open to the owner:** `/ship distance` changes a setting of the server and is for everyone (it was not in the list of op-only commands); whether reading forms should be open. (4b's groups and grants belong in server files too, for the reason the ops moved.)

### As built (phase 4b, groups and rules, 2026-11-30)

The rule book is `engine/plugin_host/src/rules.rs`, the check `permission.rs`, the commands `perm_command.rs` (with `perm_words.rs` and `perm_queries.rs`), the files `engine/game_shell/src/permission_files.rs`. The rule that decides is 7.3 as the owner changed it. What differs from the text above, or was not said there:

**The check.** The console and root may use everything. Otherwise: a ban refuses; else the everyday rules about the player decide; else an op may use what is proposed for ops; else the command's proposal holds. `/help`, a bare `/perm` and `/perm become_root` are anyone's, banned or not, since they are how one finds out why.

**Ops** are no longer "an allow on the whole tree" (7.3 [proposed]): they have what 4a gave them, which is what is proposed for ops or everyone. The commands that change rules are proposed for nobody, so an op has them only if granted, and `/perm why|what|who|rules|log` are proposed for ops. Rules can name the group `op` like any other.

**Commands** (in addition to 7.9's):
- `/perm group create|delete|list|members|add|remove`, `/perm group manage|unmanage GROUP WHO` (the management grant of 7.6; there is **no rank**, which the owner accepted dropping).
- `/perm grant|deny WHO WHAT [for TIME]`, `/perm revoke WHO WHAT` (`*` for all of theirs), `/perm ban WHO [WHAT] [for TIME]`, `/perm unban WHO [WHAT]`. A ban with no target covers every command there is and will be, a fifth target only bans (and `revoke *`) use.
- `/perm why PLAYER [ACTION]` (no action: what they were refused lately), `/perm what PLAYER`, `/perm who ACTION`, `/perm rules [WHO]` (marks a rule that no command answers to, 7.1's "dangling"), `/perm log [N]`.
- **WHO** is `everyone`, a group, a connected player's nickname or a key; a word that names a group is the group, and a player of that name is said `player:NAME`. **WHAT** may leave out the pack (`ship.push`, `ship.*`) and may start with `/`. **TIME** is one number and `s`, `m`, `h` or `d`.
- A new rule must name something there is. `revoke` need not, so a rule about a plugin that is away can be taken back.
- **A timed rule or ban never takes the place of one that lasts longer** (it would end that one for good when its own time ran out): the command says to take the other back first.

**Delegation.** One who is not root and has been granted `grant`, `deny` or `revoke` may change a rule only if they may use every command it covers, **now and until the rule would end** ("in the scope you hold it" counts time, so a right held for an hour cannot be made lasting). Only root and the console write bans, make or delete groups, and say who manages one; those cannot be granted. `/perm group add|remove` is for root and the group's managers, and no rule gives it (a deny or ban does stop a manager). **A manager can give and take everything the group's rules give and take**, bans on the group included: that is what managing it means. Nobody manages `op` or `everyone`.

**Time** is the world's clock (`ServerWorld::world_tick`), which is saved with the world and stands still while no server runs: "for 1h" is an hour of the server running. The server's tick count restarts at each start and could not be used. Two cases follow from the rules being the server's and the clock the world's: rules taken to a world with an older clock last longer, and a server that stops without saving sets the clock, and so the time left, back to the last save.

**Explaining.** A refusal says what refused (`it is for ops`, `a rule denies it to group red`, `you are banned from it`); `why` names every rule that decided, was against it, or was beaten, and quotes the sentence of 7.3 that applied; `/help perm` says all three sentences to one who deals in rules. The refusals kept are the last 256 of all players, in memory.

**Files.** `<world>.rules` (or `serve --rules FILE`): groups, members, managers, rules, bans, one a line, written whole at each change; a line that cannot be read stops the start; comments added by hand are lost. `<the rules file>.log`: one line a change, only appended; the last 200 are at hand for `/perm log`. As the ops are, none of it is part of the world. `serve` refuses options that would make two of these, the world, the roots or the ops one file. The marks and loans of shared functions are beside the rules too, in `<the rules file>.powers` (9.4, "As built (phase 7, steps 5 and 6)").

**Not built:** `/perm new` and "packs start closed" (7.5) wait until there are packs an administrator installs; so does the switch that ignores pack proposals. No `export`/`import` (later), no undo (later), no tags. Permissions still cover commands only: placing and breaking blocks are not asked about.

## 8. Commands become richer

### 8.1 Subcommands in `CommandSpec`

**[decided]** Subcommands go into the spec (today `/level go NAME` and `/light multiscale` are a `Word` plus a `Rest` split by hand).

- A node of the command tree has **either** arguments **or** child subcommands, not both, and is named by a clean lowercase identifier (so `**` unpacking by name works, 4.1). **[proposed]**
- Each node carries its **class** and its pack's proposed default (7.5). The usage line, `help`, the permission id and the permission check all come from the same tree, so a command and its permission cannot drift apart. A self-check that every node has an id and a class, in the style of the message check, is part of the phase.
- The old whole-line commands keep working: nothing breaks that parses the same text.

### As built (phase 3's tree, 2026-11-25 and 2026-11-29)

The tree is in `engine/plugin_host/src/command.rs`; what differs from the text above, or was not said there:

- **A node may run alone.** `CommandSpec::runs_alone()` says that a command with subcommands is also a command without them (`/level` says where you are, `/level list` and `/level go NAME` are its children). Without it a bare call is answered with the usage. A node still has arguments **or** subcommands, never both (a panic when the plugin is written), a subcommand is named by `[a-z][a-z0-9_]*`, and two of one command cannot share a name.
- **Classes** are `CommandClass` (`Read`, `Change`, `Permission`, `Automation`), said with `.class(..)` on a node, and a subcommand without one takes its parent's. **A command the server runs must end up with one** or the host does not start (`RegistrationError::CommandWithoutClass`, naming the whole id): this is the self-check, and it runs when the plugin registers, so every game test that starts a host runs it. The window's commands (typed with `.`) have none: they are the player's own and no permission is asked of them.
- **Ids** are `CommandId` (`pack:command.subcommand`): the pack is the namespace of the plugin that registered the command, the host's own `/help` is `engine:help`. `PluginHost::command_nodes()` lists every node with its id, class and whether it runs, which is what phase 4 reads. Nothing pins Cave's own list of ids yet.
- **An argument may be a choice of words** (`Argument::choice("state", &["on", "off"])`, shown `on|off`), read with `Arguments::word`. A hole fills it with that text and nothing else.
- **An error says the usage of the node the call got to**: `/ship push 1 2` is answered `usage: /ship push X Y Z`, a word that is no subcommand with the usage of the node it followed. `Arguments::usage()` hands the same text to a handler that must refuse what the spec cannot (a negative time, a scheme there is not), so **no handler keeps a copy of a usage line** (the one exception: `/tp`'s `usage: /tp X Y Z; Y must be a number`, which is about one of its forms). This changed one answer of `/level`: `/level go` alone now says `usage: /level go NAME`.
- **Forms said by hand** (`CommandSpec::shown_as`) are for a command whose words the spec cannot tell apart: `/tp` (a place or three numbers), `/light multiscale [32|16|8|4]` or `LEVELS WIDTH...`, `/ship distance [SIMULATE [UNLOAD]]`. The arguments of these stay "the rest of the words", which also lets a number that a hole gave be typed there (a word or a choice would refuse it).
- **A list of commands** shows a tree in one piece (`/level [list|go]`, `/ship create|push|...`). **`/help`** is a line for every command with that short form, and `/help NAME [SUBCOMMAND...]` a line for the node and one for each below it, each with its own summary.
- **The commands** (the owner unpinned their usage lines on 2026-11-29 and asked for a design of my choosing, not final): `/gamemode` (reads), `/gamemode creative|survival` (change); `/light` (reads), `/light classic`, `/light multiscale`; `/ship create [all]|push X Y Z|hold on|off|pilot|sit|buckle|unbuckle|undock|vanish on|off|distance`; `/joint lock|unlock|mobilize [SECONDS]|immobilize [SECONDS]|decouple` (new on main, converted with the rest); `/level` as before. `/tp`, `/fly`, `/thrusters` have no subcommands. What a good call answers did not change.
- **Open to the owner:** the classes are first guesses (`/ship distance` and `/tp` with no words only read, but sit in nodes that change, so a player who may not change cannot ask them either; `/ship distance` changes a server setting and may deserve `Permission`).
- **Failures (S12), built 2026-11-29.** The rule used: **a command fails when it did not do what was asked and what was asked is not already so.** So "the light is already classic", "you are buckled already", "ships 1 and 2 are already immobilized" and `/ship unbuckle` when not buckled succeed; nothing found to act on (`nothing is locked within 16 voxels of you`), a refusal (`someone else is piloting`), a bad value and a usage line fail. A handler answers with `Context::answer(client, Result<String, String>)`: `Ok` is replied, `Err` fails. A bare line prints the same text as before; **the one visible difference** is that a line whose own command fails after a hole ran now says that the hole ran.
- **The window's commands fail too** (their handlers return `Result<String, String>`): without it `{.time nonsense}` pasted its usage line into the outer line.
- **Waiting (S11), built 2026-11-29.** `line_language::WindowLine` is a line the window can stop and go on with: it remembers what each hole gave, stops at a server hole that a window hole holds, and once answered walks the line again from the start, running nothing twice. A server hole that no window hole holds is not asked for: it goes with the line, as before, and so runs after everything the window ran. A line of the window with a server hole in it (`.ambient {/x}`) waits the same way. The two messages are the engine's own game messages (`engine:hole_request`, `engine:hole_answer`), so **the protocol did not change** and a recording holds the answers in order. The server runs the asked line as a typed one (replies and all) and sends the value or the failure; the window says the failure, naming its own hole, and a replay shows the server's words for it. The session takes an answer after everything else of its tick, so that the inner command's replies are shown before the line's.
- **What waiting does not yet buy:** no command of the game gives a value, so a `{/command}` hole is still worth `None`. And a window command that takes a number takes it as a *word* (`.ambient`), which a number from a hole does not fill (nothing is converted by guessing). Both belong to the data review.
- **Not built yet in phase 3:** the result classes (S14), which need the interpreter of phase 5 to be seen from code.

### 8.2 The actor in a handler

A handler receives the actor next to the client (`Context` today has `client: Option<ClientId>`). Existing handlers that act on "the caller" keep working for a player actor; a block or function actor whose "me" is a stored key needs that player online for commands that act on them (**[decided]**: an offline owner means "me" does not resolve and the command errors). **[proposed in detail]**

### 8.3 What Monty can see

**Nothing is exposed until the owner has reviewed the list**: "we need to do a careful review of what data items will be exposed in monty and what names they will have there" **[decided]**. So this spec fixes only the mechanism and two names:

- The mechanism: **host objects** whose attributes are read live from the server's state, and whose methods are host calls **[read]**.
- `server.players.get_by_nickname("Alex")` gives a player object with a visible `.nickname` and `.key`. A nickname is never a key, so the by-nickname spelling keeps `Alex` from looking like something one can index by. **[decided 2026-11-23]**
- **Everything else** (positions, ships, blocks, the world, settings, and what is writeable) is in a separate document, the *data review*, written before phase 6 (section 12). Until then a script sees `server.players` and the caller's own data. **[open]** The data review is `scripting-data-review.md` (2026-12-01), a proposal awaiting the owner; it asks for D1 to D10, S6 among them. **Answered 2026-12-01 (owner):** all ten recommendations accepted, with two changes: the permission to see other players is `engine:script.observe_other_players`, and positions have no arithmetic at all (a small object with `.x`, `.y`, `.z`). So S6 is answered too: typed calls such as `commands.tp(10, 64, 3)`, with the same check as a typed line. The random numbers of D10 replace the world seed that 9.1 names with a secret the server keeps.

## 9. Scripts

### 9.1 Where they run

- `>` and every `{>...}` run **only on the server**. **[decided]**
- **No parallelism and no snapshots:** scripts run on the server's thread at a fixed point in the tick, reading live state. The owner will "build without parallelism and without snapshots and see how it performs". **[decided]** Process or thread per player is **not** built; if scripts run in step-counted slices while the server waits, a worker would buy fault isolation only, no speed (**[my position, unmeasured]**).
- **Determinism.** The Monty fork has a deterministic step budget and memory limit, so a script is cut off at the same instruction on every machine **[read]**. A script's effect on the world is a command, and commands are in the stream, so a recording does not need to run scripts again. **[proposed]** The simulation's hard rules hold: no wall-clock time in a script (a script's time is the game tick), no std transcendental float functions (the fork's patched maths, owner 2026-11-15). **Audited (spike S3, 2026-11-24):** 28 built-in modules import (`sys typing asyncio pathlib os os.path math json re datetime unicodedata itertools dataclasses collections functools copy csv decimal fnmatch hashlib random statistics time tomllib base64 binascii bisect annotationlib`) and 43 other common names do not (`uuid secrets threading subprocess socket io struct enum string` and more). 146 probes were run in two separate processes under each policy. **Under `OsPolicy::default()`, 12 differ between processes: every clock call (`time.time`, `time.monotonic`, `time.perf_counter`, `time.localtime`, `datetime.now`) and every `random` draw. Under the pinned policy none differ.** So the host must set the policy, and set it again before every feed from the game tick: `datetime` is `Fixed` at the instant of the tick, `sleep` is `Zero`, `random_start` is `Seed` (derived from the world seed and the owner's key), process time stays `Zero` (its default). Nothing else in the audit was nondeterministic: `hash()` of strings and numbers, the iteration order of sets and dicts, `id()`, float formatting, sorting and `math` (the fork's `libm`) gave the same results in every process. `os.getenv`, `os.urandom` and `open()` are refused by the standard execution (the host answers no OS call), and `os`, `pathlib`, `asyncio`, `csv` and `tomllib` import but cannot reach the machine; whether they stay in a player's reach is a question for the data review. Two things to know: a `random` generator's state is part of a dump, so a session rebuilt from source starts its stream again; and `frozenset` hashes to 0 (harmless, noticed in the results). **[observed in two processes on Windows, and the pinned output was byte-identical to the same program's on Linux (WSL2, x86_64, 146 lines); one architecture only]**
- **Monty's `re` is disabled** in the fork by a deny list (the owner approved it on 2026-11-23): `re.sub` on large text is uninterruptible. The patch is made when building starts, not before.

### As built (phase 5, first piece: the host, 2026-12-01)

`engine/script_host` runs a line of Python for a game and knows no game: the game implements `ScriptWorld` (`global`, `attribute`, `call`, each answered for the script's actor), makes a `ScriptSession` per owner and runs lines through a `ScriptEngine`. Nothing in the server or the box uses it yet (the next piece).

- **The interpreter is the fork at `30463edc`** (a git dependency), which now has two policies in `OsPolicy` that the crate always sets: `denied_modules` (the eight of D8, so `import re` is `ModuleNotFoundError: No module named 're'`, as if it did not exist) and `host_objects_read_only` (assigning to a game object is an `AttributeError`; D6). Both are off by default in the fork and are not on its wire format (`FORK.md`, "Fifth change"). The 19 modules that stay were checked with the eight denied (they might have imported one).
- **Its own thread, 16 MiB of stack.** The world stays on the calling thread: the interpreter's thread sends a question and waits, the caller answers from the world. **Corrected by measurement:** what stops a deeply nested value is the *recursion limit*, not the stack; with the limit at 100,000 a 20,000-deep value overflowed even 16 MiB, at 900 deep 2 MiB was enough in this repository's test profile, and the other session's figure (9.3 MiB at limit 1,000) is for a debug build. So the crate caps the limit at `MAXIMUM_RECURSION_DEPTH` (1,000, Python's own) and the 16 MiB is the margin behind that. The regression test checks the cap (without it the process overflows); **it cannot show that 16 MiB is needed rather than 2 MiB in this profile** (a mutation to 2 MiB passes), and I did not run a debug-profile build.
- **A run has a budget**: 1,000,000 interpreter steps (counted the same on every machine; a runaway loop stops at the same step in every engine is a test), 8 MiB of the interpreter's model of memory for the session, 2,000 questions to the game, 16 KiB printed (and, since 2026-12-03, 4 MiB copied between the script and the game: see below). Not yet measured: what 1,000,000 steps cost in time, and what a question to the game costs inside a server tick.
- **Pinned**: clock fixed, sleeps zero, `random` starting from a seed the game gives (a test: the same seed gives the same stream, another seed another). A script's `open` and the operating system answer `NotImplementedError`.
- **A crossing is bounded** (added 2026-12-02): at most 10,000 values and 1 MiB of text are copied out of the interpreter for a value, or for the arguments of one call together. A list that holds one list over and over costs the script a handful of steps and would be built in full by a copy, which the host did without bound until then. Data over the bound is shown by asking the session for its `repr`, under the run's own budget, and is a `TypeError` as an argument.
- **Values that cross**: none, booleans, integers, floats, text, lists, tuples, and handles (`ScriptObject` with a class, an id from the game's identity and `fixed` attributes). Anything else going back to the game (a dictionary, a function, a nesting over 16 levels) is a `TypeError` in the script. A handle given to a call as an argument is not accepted yet.
- **Not yet**: the text of a returned value is the interpreter's own `repr` (so a `__repr__` a script defines is ignored when a line is shown; the S14 result classes must evaluate `repr` inside the session), no `help`, no step charge for a game question beyond the allowance, no saving.

### As built (phase 5, second piece: code through the server, 2026-12-01)

A line after `>` and a `{>}` hole run on the server, in `plugin_host`, as the player (or the console), in a session of their own that lasts until the player leaves (nothing is saved: phase 6).

- **`engine:script.run`** (class automation, for ops until an administrator says otherwise, S2) is the first permission that is no command. It is in the list `/perm` knows (`/perm grant everyone engine:script.run`, `/perm who engine:script.run`), shown in sentences as `code` (`you may not use code: it is for ops`), checked once for a line and once for each hole, and a rule, a ban or a delegation works on it as on a command. `engine:script.observe_other_players` is **not** built: nothing a script can read is behind it yet.
- **What a script sees now:** `server` (`server.players.get_all()`, `.get_by_nickname(name)` ignoring case, `.get_by_key(text)`, and `server.ticks`, the world's clock), `me` (the player; the console has none and says so) and a player's `key` and `nickname`. A handle carries the key, so two players are equal exactly when they are the same player; players come in the order they joined; a player who left is `LookupError: that player is not here`. Position, ships, level and the rest wait for what plugins declare.
- **Replies:** what the code printed, a line each, then `repr` of what it gave unless that is `None`; a failure is one reply, Python's last line (`NameError: ...`), or in words for the budget (`the code ran out of steps (1000000 are allowed in one run) and was stopped`). A `{>}` hole is worth what the code gave as the language of lines holds a value (a number stays a number; what is no plain data is its `repr` as text) and what it printed is shown first (S13).
- **Random numbers** start from a secret the server makes at random when it first needs one (`PluginHost::with_script_secret` sets it for a test), the owner's key and the world's clock. The secret is not saved, so a restart changes what a script draws.
- **The window** sends a `>` line the way it sends a `/` line, its `{.}` holes already turned into Python literals. A `{>}` hole inside a command of the window (`.ambient {>1}`) still answers that it cannot be run, since the window would have to ask the server in the middle of the line, as S11 does for `{/}`.
- **Not yet:** commands from code (D7), `help`, a charge for each read, plugin declarations, the observe permission, a measured cost of a read or a step inside a tick, saving.

### As built (phase 5, third piece: commands from code, 2026-12-02)

`commands.tp(10, 64, 3)`, `commands.ship.push(1, 0, 0)`, `commands.level()` and `commands.level.go("voxunami_cave:overworld")` run the server's commands (data review D7) and give the result objects of S14.

- **The same path as a typed line:** the call is turned into the words of a line, each value like a hole that is nothing but its value (a number argument takes a number and refuses text, nothing converted by guessing), then parsed, permission-checked, remembered for `/perm why` and run as the typed command is. Arguments go by position or by the name in the usage line; what takes the rest of the words takes them as positions or, by its name, a list or a text. Only numbers, truths, texts and lists of these are arguments (a player handle is refused: give its nickname).
- **The tree is real Python**, made from the command tree when the server starts (`engine/plugin_host/src/commands.py` and a line per command), because the interpreter has no `__getattr__`: a new session runs it before its first line (measured 0.5 to 1.2 ms and 21 KB of model memory with 51 commands; a line that calls one command 24 to 37 microseconds with a stand-in game).
- **Results:** `CommandSuccess` (`.ok`, `.value`, `.message`, `.command`, `unwrap()`, `unwrap_or(default)`; `str()` is the value, or the message when there is none) and `CommandFailure` (`.ok`, `.reason`, `.message`, `.command`, `unwrap_or(default)`; no `.value`). Each command's results have classes of their own (`ShipPushSuccess`), made at the first call. Reasons: `engine:not_permitted`, `engine:bad_arguments`, `engine:needs_player`, `engine:no_such_command`, `engine:command_failed` (whatever the command itself failed with; commands cannot name their own reasons yet). `match r:` with `case CommandSuccess(value=v):` works.
- **A failure used as a success raises:** `unwrap()`, `str()` and so f-strings and `print`, and, unlike the S14 draft, **a truth test** (`if r:`, `not r`, `r or x`). The draft accepted `if r:` being true for a failure because the interpreter had no `__bool__` then; the fork has it now. `r.ok` is the test, and `repr` (what a prompt shows) works. **[decided 2026-12-02]** (the owner: "Keep it raising".)
- **`message`** is what the command said to the caller, which they also see as it happens. A failure's message is not told by itself: a line whose last value is the failure shows it.
- **A `{>}` hole** whose code gives a success is worth the value (a number stays a number), or the message when there is none; a failure stops the line and names the hole.
- **The prompt shows an object's own `repr`**, a script's classes included, and `_` is the last value, as at CPython's prompt: a sixth change in the fork (`MontyRepl::with_last_value_binding`), because an instance cannot be handed back to the interpreter to be asked about.
- **What a script prints comes before what a command it then calls replies** (the host streams it: `ScriptWorld::printed`).
- **A run may call at most 100 commands**: the step budget does not see what a command costs the server. My choice, unmeasured against real commands.
- **Not yet:** `help(thing)`, values given by commands (none of the existing ones gives one), reasons a command declares, a measured cost of heavy commands called in a loop.

### As built (phase 5, fourth piece: what scripts read, 2026-12-02)

**Positions say what they are measured in.** Asked what `position` means aboard a ship, the owner answered: "Position_in_level, position_in_planet (may be None), planet (may be None), position in ship (may be None), ship (may be None). More to come later, such as stars and galaxies." **[decided]** So there is no attribute called `position`; what holds planets will bring its own pair when it exists.

- **Declarations:** a plugin declares what scripts read with `Registrar::script_attribute(ScriptAttribute::new(subject, name, summary), reader)`, for a player, a ship, a planet or a level; it is read by those it concerns unless declared `seen_by_anyone`. Two declarations of one name, or a name Python cannot use, stop the server from starting. `PluginHost::script_attributes` lists them (for `help()`, not built).
- **A player** (`player_presence`): `level`, `position_in_level` (where they are in the level, aboard anything or not), `voxel_in_level`, `ship` and `position_in_ship` (the ship's own coordinates), `planet` and `position_in_planet`, `yaw`, `pitch`, `inventory` as `(item, count)`. The engine's: `key`, `nickname`.
- **A ship** (engine): `number`, `loaded`, `level`, `position_in_level` (the middle of its mass), `voxel_in_level`, `planet`, `position_in_planet`, `velocity`, `spin`, `mass`, `held`, `vanishes`, `players`, `coupled`. **A planet:** `number`, `name` (the generator's id), `level`, `position_in_level`, `voxel_in_level`, `velocity`, `spin`. **A level:** `name`, `planets`, `ships`, `players`.
- **Finding them:** `server.players`, `.ships` (`get_all`, `get_by_number`), `.planets` (`get_all`, `get_by_number`, `get_by_name`), `.levels` (`get_all`, `get_by_name`); a name is the whole identifier or the part after the colon, and two planets of one generator share a name (`ValueError` says how many).
- **Which planet:** the one stood on, or else the one whose sphere holds the place, **on a rail or not** (the owner, 2026-12-02: "Yes", to counting a planet on no rail with the same reach). The sphere and the choice are the engine's carrying rule (one and a half times the reach of its ground, at most 120,000 voxels, the smallest first, with its margin for leaving what was carried); `ServerWorld::planet_near` only tells, and what is carried is still only what is near a planet on a rail. `position_in_planet` is in the planet's own coordinates, which turn with it.
- **A planet is a grid with generated terrain, a ship one without:** standing on a planet is not being aboard a ship (`me.ship` is `None`).
- **Positions, velocities and spins** are objects with `.x .y .z` and no arithmetic (the data review's D4 as the owner answered it).
- **Who reads what** (D3): anyone who may run code reads the list of players with `key` and `nickname`, ship numbers, everything of planets, level names and their planets, all of themselves and of the ship they are aboard. The rest needs `engine:script.observe_other_players` (a permission that is no command, class read, for ops): without it a read is a `PermissionError` that names it, remembered for `/perm why`, and `level.players` and `level.ships` hold only the reader and their ship.
- **Reading changes nothing:** a ship in a file keeps only `number`, `level` and position readable and is not brought back; no read generates terrain.
- **Not yet** (then): what Cave alone knows and `help()` (both built after, see below), a step charge for a read, a measured cost of reading in a loop with many ships.

### As built (phase 5, fifth piece: what Cave knows, 2026-12-02)

- **A player** (declared by Cave's plugins): `flying`, `thrusters`, `buckled`, `piloting` (the ship their keys fly, or `None`; at the hover controls or in a command seat), and how fast they go: `velocity_in_level`, `velocity_in_ship` and `velocity_in_planet` (the last two `None` where there is no ship or planet). **A ship:** `pilot` (a player or `None`). **The server:** `game_mode`, `"creative"` or `"survival"`, read by anyone who may run code. All but the mode are the player's or the ship's own business, as in the fourth piece.
- **A speed says what it is against**, as a place does (my extension of the owner's naming of positions, not asked): the ship's and planet's `velocity` of the fourth piece is now `velocity_in_level`, and a ship also has `velocity_in_planet`. Against a ship or planet it is measured from the speed that grid gives the place one is at, turning included, and said in the grid's own axes. `spin` stays one, in the level's axes.
- **The server is a kind of thing** a plugin can declare an attribute of (`Subject::Server`); its collections stay the host's.
- **Open:** `/gamemode` alone, which says the mode, is still for ops, while `server.game_mode` is for anyone who may run code (the data review said the two should be answered the same way).

### As built (phase 5, `help()`, 2026-12-02)

`help()` prints what a script starts with; `help(thing)` prints what a thing the server gives has (data review section 3):

- **A player, ship, planet or level:** a line for every attribute declared of its kind, in order of name, with the words of its declaration (so what a plugin declares is in `help` without more work). One the reader may not read **of that thing** is marked `(needs engine:script.observe_other_players)`: nothing is marked on `me` or the ship one is aboard, or for who may observe. A thing that is gone still lists what its kind has.
- **`server`** and its collections (`help(server.ships)` lists `get_all()` and `get_by_number(number)`), a position, velocity or spin (what unit; no arithmetic), a command's success or failure (its fields).
- **`help(commands)`** and **`help(commands.ship)`** are `/help` and `/help ship`, said by the server as typed (so a command one may not use is refused in the same words).
- **Anything else** (a number, a list, an object of the script's own class) says what `help` knows, and names the type. It does not read docstrings.
- It is a function of the session's prelude. To ask the server what a handle has, a script now **gives the handle back**, which the host did not allow before: `script_host` takes an instance of a class the host made as the handle it was, and still refuses an object of the script's own, whatever its class is called (the interpreter says which classes are the host's). Commands still refuse handles as arguments.

### As built (phase 5, asking from inside the interpreter's own work, 2026-12-03)

A bug found while the sharing review was being written: `sorted(server.players.get_all(), key=lambda p: p.nickname)` failed with `'Player' object has no attribute 'nickname'`. Inside a sort key, the function given to `map`, `filter` or `max`, and a class's special methods, the interpreter is part way through its own work and cannot pause: a read of the game there was reported as missing, a call was `NotImplementedError`, and **`hasattr()` there answered `False`**.

- **The fork** (eighth change) lets a host answer there on the spot (`MontyRepl::set_inline_host`).
- **The script host** answers both ways through one piece of code, so those questions are counted against the run's allowance, refused to a prelude and to a record being put back, permission-checked and remembered for `/perm why` like any other; a command called there runs there, after what was printed before it. A name first used there (`me`) is the game's, so no part of what the session saves.
- **So a script's own `__getitem__`, `__repr__`, `__eq__` and the like may now read the game and run commands.** That includes a `__repr__` run to show a line's value.
- Still not possible: `@property`, and a class's own `__setattr__` and `__getattr__`, which the interpreter **silently ignores** (upstream's, not changed).

### 9.2 What the box can type

One line, 1,024 bytes, and no Python indentation: indentation is only possible as spaces after a continuation prompt (Monty can tell when a line needs more, `detect_repl_continuation_mode`). (**Built 2026-12-07 as an editor box instead: "As built (phase 7, step 7)".**) Multi-line `def` entry is therefore **[open, S4]**: until text fields exist, a one-liner (`>def f(x): return x + 1`) works; a longer definition needs either a continuation prompt (the box stays open across lines until a blank one) or a script editor in a later interface. **I recommend the continuation prompt and no editor yet.**

### 9.3 Persistence

**[decided]** Per-player scripts are saved **on the server**, with no export to a file yet.

- **What is saved is source and plain values**, not the interpreter's state: the text of each `def` and `class`, and a store of plain values (None, bool, int, float, str, lists, dicts of those; a size limit). A restart replays the source and restores the store. The interpreter's `dump` is **not needed at first**: host objects die on dump and restore **[read]**, step counts move with the compiler when the fork changes, and the **measurement says the gain is small** (spike S4): replaying the source of a realistic session (27 functions and classes, a dictionary of 200, 1,000 numbers, 100 names; 34 snippets, 3.5 KB) takes 0.55 ms; loading its dump takes 0.13 ms, and the dump is 35 KB (9.9 times the source); the restored session gave the same answers as the live one. A session costs 39 KB empty and 133 KB with that content, so 1,000 sessions are 133 MB: sessions load on demand and are dropped when idle (counted in ticks, not time).
- A script's owner's session loads **on demand** (a command block runs while its owner is offline).
- A new save scope, `PerPlayer`, beside `Global` and `PerGrid`, keyed by the public key, in a part of the world file the world file format records; data of a missing plugin is preserved byte for byte like all other data. **[proposed]** The exact layout belongs to `world-file-format.md` when built.

### As built (phase 6, saving, 2026-12-02)

What a player or the console defines with `>` is there after a sign-off and after the server stops. (Shared variables, the rest of phase 6, came the next day: see below.)

- **What is saved** for each name the session binds: plain data (`None`, bool, int of any width, float, str, bytes, and lists, tuples, dicts, sets and frozensets of these) as it is; the statement for a function, class or import (the `def` or `class` at the top level of a line, decorators included, or an `import`); otherwise only the name and why. The interpreter says which (the fork's `global_contents`). The prelude's names are no part of it unless the player bound one anew (those beginning with `_` never), nor are the handles the game answered with (`me`, `server`).
- **What is lost,** by saving source and values: objects, lambdas, closures, a function or class made inside an `if` or by `exec`, a second name for a function or class, handles to things in the game and command results; changes made to a class after it was defined; that two names held one list (each gets its own).
- **Coming back** happens at the owner's first run, on demand, after the prelude: the values are handed in, then the imports and definitions run, tried again while a pass brings back more (a class may need its base), then the values are handed in again so that a definition that changed one leaves it as saved. It **may ask nothing of the game**, and all the statements share the steps of one run. The first run says what did not come back: one line naming what was never saved (`` not saved from last time: `friend` (Player), `quick` (function) ``), and a line for each definition that failed. **A definition that failed stays saved** and is tried again at the next load, until its name is bound anew.
- **Limits:** 256 KiB of values (16 bytes a value and the bytes of the texts) and 256 KiB of statements for each owner, and 1,000 names. What does not fit is said when it first does not: `` too large to be saved: `big` lasts only until you sign off ``.
- **In the world file** the section `engine:scripts` (`docs/reference/world-file-format.md`), written by `plugin_host`. A section or a record this build cannot read goes back byte for byte, and its owner is told that nothing they define will be saved. It is no part of what a client is sent.
- **No `PerPlayer` scope in the plugin API** (the line proposed above): only the engine saves anything by player so far, so the section is the engine's own; a scope can be made when a plugin needs one.
- **The interpreter's dump is not used:** loading one trusts every byte of it, and a world file can come from anybody. A record is read with every length and depth checked, and goes back in the way a script would put it there.
- **What a world file now carries:** every saved variable and definition of every player who ran code, readable by whoever has the file. And **a world from someone else may hold definitions under your key**; they ask nothing while coming back, but a function you then call runs with your power.
- **Not built:** dropping the sessions of owners who are idle but connected; a command to look at or clear what is saved (Monty has no `del`, so a name can be bound to `None` but not removed).
- **Cost,** release build, Windows, over a line that costs 13 to 15 us by itself (the record is read from the session after every run): 30 functions +48 us, 300 functions +0.49 ms, 89 names from `import *` +0.11 ms, a list of 12,000 numbers +1.8 ms, the worst found (20,000 names of one list, which fills the session) +15 ms. Fine for typed lines; **command blocks that run every tick would need the record made only when the world is saved.**

### As built (phase 6, shared variables, 2026-12-03)

`server.shared_variables` and `/shared_variable`, as `scripting-sharing-review.md` has them (V1 to V10, approved). The store is `engine/plugin_host/src/shared_variables.rs`, the names a script has `shared.py` and `script_sharing.rs`, the command `shared_command.rs`. What the review did not say, or says differently:

- **`server.shared_variables` and a variable are objects of the script's own prelude** (the server answers with the one the prelude made), so `change` can call the script's function. Every `get` and `set` asks the server, which checks who is asking at that moment.
- **A variable a script holds is that one:** deleted and made anew under its name, the old holding says `that shared variable NAME is not there any more` (each variable has a serial number that is never given twice).
- **Comparing** one with a number, a text, a list or the like raises, as its truth and its `str` do; with `None` or anything else it is unequal. Two holdings of one variable are equal.
- **Grants** are `/perm`'s in two more ways: a timed grant does not take the place of one that lasts longer, and one who holds only for a while hands on and takes back only what ends no later. Taking back needs `share`; taking what is not held changes nothing and is no failure. `rules` and `why` are for the owner, whoever holds anything on the variable, root and the console. **A variable keeps at most 200 grants and notes** (the oldest that is over makes way).
- **A value** nests at most 32 deep; one crossing copies at most 10,000 values and 1 MiB, as any crossing does, and reads and writes count against a run's 2,000 questions.
- **A saved session keeps** a name that holds a variable, or `server.shared_variables` itself (the prelude writes the statement that makes it again, asking nothing). A list that holds one is not kept. For this the script host asks the prelude after each run about each such name, with the steps of one run for all of them.
- **In the world file** the section `engine:shared_variables`. One this build cannot read is left as it is, and then nothing is shared and `/shared_variable` says why.
- **Not built:** `call` and `call_as_owner` (phase 7).

### As built (phase 6, a bound on what a run copies, 2026-12-03)

Copying a value between a script and the server is work the step budget does not see: a line that read a 64 KiB shared variable 1,000 times held the server for 0.4 s, and measuring showed that the arguments of **any** call were free the same way, also those refused as too large. The owner was asked about a cap on shared data and took it; it is on all data, because shared data cannot be capped otherwise.

- **A run may copy 4 MiB** between itself and the server (`ScriptLimits::copied_bytes_per_run`): the arguments it gives and the answers it gets, 16 bytes a value besides the bytes of texts, as a shared variable's size is counted. So 65 reads or writes of the largest variable; a run that shares small values runs out of questions first. **The number is my choice.**
- **Past it the run is stopped** and cannot catch that: `the code copied more than 4194304 bytes between itself and the server in one run and was stopped`. What the run bound before stays.
- **Arguments count before anything is done with them,** so a write that does not fit is not made; an answer of `None` counts nothing, so a call that gives nothing back never stops the run after taking effect. A call that does give something back (a command with a result) may have taken effect when its answer stops the run.
- **Arguments are counted by what the interpreter wrote out:** a collection held in several places once. The interpreter writes them out before the host can count them, so the argument that goes over has been copied: at most what the session holds, once a run.
- **Not counted:** the run's last value, what is printed (bounded by itself) and what is read to save the session (bounded by the record).

### As built (phase 6, long chains in sets and dictionaries, 2026-12-03)

The interpreter filed the keys of a set or dictionary by their hashes as they stood. Keys of some ordinary shapes (block centres, `x + 0.5`, among them) therefore all landed in one place, filling a set with them took time in the square of its size, and the step budget did not see it: one line held the server for seconds. The owner asked for this to be fixed.

- **Fixed in the fork of the interpreter** (its `FORK.md`, ninth change): keys are spread over the table by all the bits of their hashes, the same way on every machine. Nothing a script can see changes.
- **Where keys share a place all the same** (objects whose `__hash__` answers one number), a lookup costs a step for each entry it passes beyond 16 and for each comparison beyond its first, so the step budget ends such a run. A script whose keys are spread takes the steps it took before.
- **The price:** a dictionary of many integers counting up is some 25 percent slower to build and read; looking up integers that are not in a large set is several times faster.
- **Not bounded exactly:** keys picked on purpose can still cost more than their steps, up to about 0.2 s a run as measured.

### As built (phase 7, step 1: `me` is gone, 2026-12-06)

The owner asked for fewer uses of `me` (it was unclear whose it was inside a function that is called by another) and then for it to go entirely, to come back only if it is needed. `scripting-functions-review.md` has the answers.

- **`get_calling_player()`** is the player whose line this is: in a typed line the one typing, in a function the one who called (phase 7). `me` is a `NameError`. It asks the server each time, so a session lent to another caller cannot hold the wrong one.
- **`CONSOLE_PLAYER`** and **`OWNERLESS_BLOCK_PLAYER`** are players that are no one: the console, which is what `get_calling_player()` gives there, and the stand-in of 6.3 for a block with no owner (nothing gives it yet: command blocks are phase 8). Each has `.key` of `None` and a `.nickname` (`console`, `server_block`) that tells the two apart. Every other attribute a plugin declared of players is a `LookupError: the console is not in the world`; what nobody declared is an `AttributeError`, as for any player.
- **The server never gives a real player those two nicknames** (a joiner who asks for one is numbered: `console_2`), so a name read from a player is never theirs by accident. **[my choice]**
- **`player.may('tp')`** says whether that player may use the command now, as the rules stand: root and the console may all, an ownerless block what an op may (with the rules about the group `op`). It takes one command or subcommand as `/perm` writes it, also `engine:script.run`; a word that names several (`ship.*`) or none, or a command that does nothing alone, is a `ValueError`. **Asking it of another player needs `engine:script.observe_other_players`** (it says what they may do); of oneself it is free. **[my choice]**
- A session that is brought back from its record may ask nothing of the game, so a saved definition whose default is `get_calling_player()` stays unbrought, as one that used `me` did.
- Not changed: the interpreter's host-object tests in `script_host` still use a stand-in game that answers a global `me`: that crate knows no names of the game.

### As built (phase 7, step 2: references, 2026-12-06)

The owner: "Shared variables and saved sessions should be able to hold references to players, ships, planets, and levels, and later, entities other than players."

- **A handle of a player, ship, planet or level is kept** by a saved session and held by a shared variable, as **a reference**: the class and the identity the game made it of (a player's key, a ship's number, a level's name) and nothing that can change. Read back it is a handle again, and what it shows is what the game says at that moment, as for a handle from anywhere: to whoever reads it, with their permissions, so a reference one player stored gives another no more than they could read of that thing. One that is gone is the error it always was (`that player is not here`; the key it carries still reads). The console and an ownerless block are kept too.
- **What else a handle carries stays out:** a place, a speed and a turn (three numbers, no thing), the server and its collections, a command result, a function. Each says so by the name of its type, where a saved session lists what was not saved, and a shared variable refuses it (`a value of type 'Position' cannot be given to the game`).
- **A game says which classes** are kept (`ScriptSession::keeping_references_to`): the engine's four, whose numbers (`REFERENCE_CLASSES` in `scripts.rs`) are in saved worlds and are not to change. A game that says none keeps none, as before.
- **A name the game answered** (`server`, `CONSOLE_PLAYER`) is still no part of a record: it is asked again. A name a player gave a handle is (`friend = server.players.get_by_nickname('Blake')`).
- **A handle is not hashable in a script** (as the interpreter has it): a dictionary is kept by `.key` and not by the player.
- **In the record:** one new kind of value (tag 13) in the bytes of a record and of a shared variable (`engine:scripts`, `engine:shared_variables`): its class (name and number), the number of the thing, and what it carries, each read with its length and depth checked. A build older than this one cannot read a record that holds one, which it says and keeps byte for byte, as for any record of a kind it does not know.
- **The interpreter's fork** (tenth change) gives an object the host handed in as data (`GlobalContent::Data`), where it was `Other`.
- **Not built:** entities other than players (they need an identity that outlasts the server, and a class); a reference to something that was never a thing (a place in a ship).

### As built (phase 7, step 3: a handle is an argument of a command, 2026-12-06)

- **To a command a handle is what the commands call that thing:** a player is their key (which `/perm` and `/shared_variable` take wherever they take a nickname), a ship or a planet its number, a level its name (`commands.level.go(server.levels.get_all()[0])`). A list of them is a list. The key is the identity; a nickname is a label that can change between the lookup and the command.
- **A handle that does not belong together is refused:** the id of a player's handle is made of their key, so a handle whose key and id disagree (one from a damaged or invented record) is no one's. A ship, planet or level that is gone is the `LookupError` of any read; a player who is away is still who they were.
- **The console and an ownerless block are refused** (`a command cannot name the console or a block with no owner as a player`), and so are a place, a speed and the server. A dictionary and a function were refused already.

### 9.4 Functions and who they run as

- An **unmarked** function runs with the **caller's power** and the owner's data. A **marked** function runs with **the owner's power, and only the owner can mark it**. **[decided]**
- Four additions, which the owner accepted ("I agree", P5): **[decided]**
  1. The owner **declares a ceiling** at marking time (a set of permissions); the owner's current power is cut to it.
  2. Every call is logged **on behalf of** the caller.
  3. **Anyone but the owner editing the function clears the mark.**
  4. If it takes a **target from its caller** (a player, a place, a variable name), it checks what the **caller** may do to that target.
- **Rule underneath:** write access to a block or a marked function must never be weaker than the power it runs with.
- What a shared function is, how it is called and whose data it has: `scripting-functions-review.md` (approved by the owner 2026-12-07).
- Marked functions are the pattern of vanilla's `/trigger` (a level-0 verb a level-2 block reacts to); that precedent is **[recalled]**.

### As built (gaps 5 and 8, 2026-12-07)

The owner took 5 (uneven links) and 8 (naming) of the gaps below, and said to improve 5 as I saw fit.

- **`get_all()` and `get_by_name()`** replace `all()` and `by_name()` on `server.players`, `.ships`, `.planets`, `.levels` and `.shared_variables`. **`get_by_nickname()`, `get_by_key()` and `get_by_number()`** replace `by_nickname()`, `by_key()` and `by_number()` the same way (the owner, 2026-12-07, in a second answer). The old spellings are `RuntimeError: there is no function` (a test says so).
- **A shared variable's `.owner` is a player** (the `CONSOLE_PLAYER` for the console), and `.owner_key` is gone. `variable.owner == get_calling_player()` says it is yours. For a variable a saved session holds, the server makes the owner again from the key the record kept, **which is the one thing a record may ask the game as it comes back** (`ScriptSession::answering_while_restoring`; what such questions count in is the restore, not the line that follows). An owner who is away is a player whose key is known and of whom anything else is `LookupError: that player is not here`.
- **Links both ways.** A ship names its planet and a planet now lists its ships (`planet.ships`); a player names their planet and a planet lists its players (`planet.players`). What a list shows is what a level's lists show: all of them to one who may observe other players, else the reader's own. Before this the graph had `ship.planet` and `player.planet` with nothing to follow back. The graph is now: player ↔ ship (`ship`/`players`), player ↔ ship (`piloting`/`pilot`), player ↔ planet, ship ↔ planet, and each of the three ↔ its level.
- **Still uneven:** `ship.coupled` lists ships and nothing lists the couplings themselves; a level lists no entities, since there are none to read yet.

### As built (phase 7, step 4: shared functions without marks, 2026-12-07)

The owner approved F1 to F14 of `scripting-functions-review.md`. This is what of them is built: a function anyone may be granted the right to call, with the caller's own power. **Marks, loans, `call_as_owner`, the log, `variable.may` and the continuation prompt are not built.**

- **One store for both.** The shared variables' store is now `SharedStore<P>` (`shared_store.rs`), a thing with a name, an owner, a payload and grants, and a kind says what the words are, the verbs, the limits and the section of the world file. Variables are `SharedStore<KeptValue>`, functions `SharedStore<FunctionSource>`. Behaviour of the variables is as it was (their tests are unchanged apart from the types); a verb a kind has not (`read` of a function) is refused in words.
- **A function is the text of a definition**, as its owner's session saved it on a line of its own (`def home(): ...`; not a lambda, a class, a second name, or a decorated one). `server.shared_functions.create('home')` takes the definition of `home` the session had when the line began, runs it once in a new session (`home cannot stand on its own: NameError ...` if that fails) and makes it the owner's. `get_all()`, `get_by_name(name)`, `create(name)` are the collection's; a function has `.name`, `.owner`, `get_source()`, `update_shared_copy()` (one who holds `write` takes their own definition of the name, which must stand on its own as well), `delete_shared_copy()` (owner, root, console), and is called like a function (`f(1, 2)`, `map(f, ...)`; positional arguments only).
- **A call runs in a new session** (the prelude, the game's offers, and nothing of anyone's: not the caller's variables, not the owner's) on an interpreter of its own, as the one who called: `get_calling_player()` is the caller and a command is the caller's to use. The arguments and the result are plain data and players, ships, planets and levels (references), copied; what it prints, the caller's line prints. A failure inside is a `RuntimeError: shared function NAME failed: ...` and each function of a chain that called another says so. Nothing a call does stays for the next.
- **Bounds.** At most 100 calls in a line and 4 deep; a function cannot make or change shared functions. **The caller pays in a weaker way than F11 says:** the steps of every function a line calls, together, may be no more than one run's allowance (the caller's own steps are not taken off it, so a line may spend twice a run's steps at most); commands called are the line's one count (100); the memory of each call is its own session's. The questions, copying and printing of a call are bounded by its own session's limits, not charged to the caller. **Read in the code, tested only as far as the depth and call count.**
- **Where they are kept.** The world file's section `engine:shared_functions` (`docs/reference/world-file-format.md`); 100 functions and 256 KiB of source for an owner, none over 16 KiB. A held object of the session (a function, `server.shared_functions`) is kept in the session's record and made again; its `.owner` is made again from the key by the one function a game may name that a record may ask as it comes back.
- **`/shared_function`:** `call NAME [WORDS...]` (the words are given as text, always; it prints what the function prints and what it gives, and gives a value a line can use, so `commands.shared_function.call('double', '4')` works), `grant WHO call|call_as_owner|write|share NAME [for TIME]`, `revoke WHO VERB|* NAME`, `list`, `rules NAME`, `why WHO NAME`: the words of `/shared_variable`. The command is for everyone, each subcommand is a node of `/perm` as any other (`/perm ban player_2 shared_function.call` takes calling by a typed line away; the grant is a matter of the function). Creating is `engine:script.create_shared_functions`, for everyone who may run code until an administrator says otherwise. Calling from code needs the grant and nothing else.
- **Not as the review said, and why.** F2 proposed `.marked`, which waits for marks. F3 proposed the permission `engine:script.call_shared_functions`; I made calling by a typed line the permission of the command `/shared_function call` instead, which `/perm` already knows how to ban and explain. **The owner, 2026-12-07:** that is fine, and the other permission is left out as redundant.
- **Not built then:** the continuation prompt (a definition with `if` or a loop is hard to type in one line); the actor with a ceiling and marks (F4, F5, F7, F9), loans (F6), `variable.may(get_calling_player(), "write")` (F10), the log (F13) and the server file of marks and loans (F12). Marks, the log and the file came the same day (step 5, below).

### As built (phase 7, step 5: marks and the actor with a ceiling, 2026-12-07)

The owner: marks and the actor with a ceiling next. F4, F5, F7, F8, F9, F12 and F13 of the review, for marks. Loans (F6) and `variable.may` (F10) came after, in step 6; the continuation prompt (F14) is not built.

- **A fault in step 4, found and fixed here.** A call by `commands.shared_function.call(...)` started the line's counts anew, so a function could call itself that way without end, and each level held a session and an interpreter thread. A test showed twelve levels where the limit is four (it stopped itself; without that it would have gone on). The counts are now the line's (`Spent` on the runner of the line), whatever way the code was reached; so a line's holes share the 100 commands too, which each had of its own before.
- **Who a check is about.** While a function runs it is on the caller (`Caller::acting`), so every check that existed asks it: commands, `observe_other_players`, creating shared variables. Commands still act on the caller, and `get_calling_player()` and `.may()` are the caller's own.
- **A marked function** runs with its owner's power cut to the mark, **instead of** the caller's: what the mark does not list is refused to it even if the caller or everyone may use it (`you may not use /number: the mark of home does not cover it`), for the owner and root too. The owner's power is looked up at each use (`the owner of home may not use it`). **A ban on the caller still holds** (a ban is the layer nothing local undoes, 7.3): my reading, not asked.
- **No function, marked or not,** runs a command of the permission class (`a shared function may not change who may do what`; `/perm` as a whole is of that class but for its questions), calls a function of another owner, or makes, changes or **deletes** a shared function (delete was possible in step 4). A function that a marked one calls has its own mark or none, never the caller's mark, and is called with the grants of the line's player.
- **A marked function turns no text into code:** `eval`, `exec` and annotation strings raise `RuntimeError`. This needed a switch in the Monty fork (`MontyRepl::set_runtime_compilation`, fork 4756ff2b), since rebinding the names in a script can be undone with `del`.
- **The commands.** `/shared_function mark NAME WHAT...` (the owner alone; commands one by one or `x.*`, as `/perm` writes them; no pack, class or `*`; not what only changes who may do what), `unmark NAME` (owner, root, console), `calls NAME` (the same; the last 256 calls of all marked functions, in memory). `rules NAME` says what a mark covers. **`call_as_owner` is the owner's alone to grant.** Calling a marked function takes `call_as_owner`, any other `call`; holding the wrong one says so.
- **An edit** by anyone but the owner (root and the console among them) clears the mark; the owner's own carries it to the new source. Deleting clears it.
- **Where a mark is.** `<the rules file>.powers` (it was `.marks` for a few hours), written at each change, one function a line (name, owner, what the mark covers, the loans, the source); a line that cannot be read stops the start. A mark is of that owner and that source: at the start, one the world's functions do not match is dropped and said on the console. A world file brought from elsewhere carries no marks. (Grants, `call_as_owner` among them, are the world's: a world with the same function brought to a server that has marked it brings its own grants of it.) Without a rules file, as in a server that keeps nothing, marks last until it stops. Each change is in the log `/perm log` shows, and each call of a marked function is a line on the server's console: `function home of a1b2c3d4 on behalf of Alex (e5f6a7b8)`.
- **Not as the review said.** F2's `.marked` is **not built**: the interpreter has no properties, so an attribute would be what was true when the object was made, and a mark changes. `/shared_function rules NAME` says it meanwhile. A method `is_marked()` would do it; **that is a new name, for the owner**.
- **A bound that is looser than step 4 says.** The steps of functions called inside one another are not taken from the one calling while it waits, so a line may spend in functions a few times one run's allowance (about the depth, at most 4, plus one), not once. Read from the code, not measured.

### As built (phase 7, step 6: loans and `variable.may`, 2026-12-07)

The owner: go on with them. F6, F7 (for loans) and F10.

- **A loan.** `/shared_function lend NAME read|write VARIABLE`: whoever may call the function may then, **inside it**, read or write that variable, with their own grants besides. Marked or not. `take_back NAME read|write|* VARIABLE` (owner, root, console). `rules NAME` says what is lent; `/shared_variable rules VARIABLE` says which functions it is lent to, so that a variable's owner can see where it went.
- **Who may lend:** the function's owner alone, and only what they could grant: their own variable, or one they hold `share` and the verb of. **My choice where F6 said only "cut to what the owner holds":** with `read` alone, lending it to a function anyone calls would be sharing it without `share`. The same is looked at again at each use, so taking `share` back stops the loan; the loan stays written and `rules` says it gives nothing.
- **What a loan is not.** Not deleting; not `share`; not seen by `get_all()`; not handed on to a function the lent one calls (which has its own loans or none); not of a variable made anew under the name (a loan is of one variable, by its serial).
- **An edit** by anyone but the owner takes the loans away with the mark; the owner's own keeps them. Deleting the function or the variable takes them away. At the start, a loan of a variable the world does not have is dropped and said.
- **A function with a loan turns no text into code,** as a marked one does. F9 said this of marked ones: without it, an unmarked `def work_out(text): return eval(text)` that was lent a variable would hand the loan to whatever its caller types.
- **`variable.may(player, verb)`** (`read`, `write`, `share`): whether that player's **own** grants let them, with nothing that any function was lent. Of oneself, always; of another, for whoever may look at who holds what on the variable (as `/shared_variable why` is), else `PermissionError`. The console may all; a block with no owner holds what everyone or the ops are granted; the player need not be here.
- **Refusals** inside a function are said of the caller (`you may not read score: it is ...`), never of the owner who lent.

### As built (phase 7, step 7: the script box and `is_marked()`, 2026-12-07)

The owner approved the three choices of step 6 and the name `is_marked()`, and asked that the multi-line prompt be **one text editing box, like a little Notepad or Notepad++ panel that replaces the chat line**, so the cursor can move up and down between lines; that it is what you get **whenever you start with `>`**; and that it be **reusable** (writing books like Minecraft's book and quill, a personal notes file, documents or code files kept per player), with **syntax highlighting** later. This replaces the continuation prompt of S4 and F14.

- **`function.is_marked()`** says whether a shared function is marked, to whoever may look at who holds what on it (as `/shared_function rules` does), else `PermissionError`. A loan is no mark.
- **The editor is `ui::TextEditor`** (text, cursor, selection, undo, soft wrap, scrolling), drawn by `ui::draw_editor`: it knows nothing of chat, keys or the clipboard (`ui-spec.md`). The script box is its first user (`game_shell/src/command_entry.rs`).
- **Opening.** `>` pressed in the game, or a line that comes to start with `>` (after `T`). The `>` is not part of the text: code starts at column 1, so indentation lines up. Backspace in an empty box goes back to the chat line.
- **Enter (my choice).** On a single line that is whole, Enter runs it, as before the box. It starts a new line instead where the line wants one (`def f():`, an open bracket or quote, a decorator, a comment, nothing). With two lines or more Enter is always a new line (a new line of code keeps the indentation, one stop further after `:`). **Alt+Enter** is always a new line (the owner's choice, 2026-12-07; it was Shift+Enter at first), **Ctrl+Enter** always runs.
- **Keys:** arrows, Home, End, PageUp, PageDown, with Ctrl by words and to the ends of the text, with Shift selecting; Backspace and Delete (Ctrl: a word); Tab and Shift+Tab (4 spaces; the selected lines); Ctrl+A, C, X, V (the system's clipboard), Z, Y; the mouse places the cursor and selects, the wheel scrolls. The mouse is let go while the box is open and taken again after.
- **Nothing written is lost (my choice).** The box opens empty. What was run, or put away with Esc (or by a question from the server), is had again with **Ctrl+Up** and Ctrl+Down (the last 50, until the game closes). The box stays open when the window loses the focus, so something can be copied from elsewhere.
- **A script may be 8,192 bytes** (`MAXIMUM_SCRIPT_LENGTH`; it was a command's 1,024, which is about twenty lines). **My choice, protocol version 15.** `/` and `.` lines are as they were.
- **Errors of a script of several lines say the line** (`line 3: NameError: ...`), as the box numbers them. For a function of an earlier run it is the line that called it.
- **A comment of code is left to the interpreter** by the scanner of holes: an apostrophe in a comment opened a string, which in one line of code did no harm and in many would have. Empty lines at the start of code are kept, so that the numbers are right.
- **Not built:** books, notes and files; paste into the chat line; double-click to select a word; a sideways-scrolling mode (long lines wrap). **Not run:** the box in a real window (computer use could not be set up from the owner's other device); Linux. (Syntax highlighting is built: see below.)

### As built (syntax highlighting, 2026-12-07)

The owner asked for it after the box. `script_host::highlight` says which parts of code are keywords, `True`/`False`/`None`, Python's own names, the name a `def` or `class` gives, decorators, strings, numbers and comments; the window colours them, and each `{.}` hole in a colour of its own.

- **The tokens are the interpreter's own** (`ruff_python_parser`, at the version Monty uses), **the tokenizer alone**: it does not recurse, so no typed code can overflow the window's stack, and it reads code that is half typed.
- **`match`, `case` and `type`** are coloured as keywords only where they are used as such. That is judged from the words around them, so a contrived line can be coloured wrongly.
- **Only Python's names**, not the game's (`server`, `commands`): a colour for those would need the list of what a server offers.
- A name is coloured as Python's own only if the interpreter has it (a test asks it for each).

### As built (commands that name a player, 2026-12-08)

For the screens (`screens-spec.md` 5.2), where the owner chose that a button's command must name the player it is about.

- **`player=NAME`** on a typed line, anywhere among the words (`/tp 0 200 0 player=Alex`), and the keyword `player=` from code (`commands.tp(0, 200, 0, player=get_calling_player())`). NAME is a connected player's nickname or key. `/tp`, `/fly`, `/thrusters` and `/level go` take it; the console may use them so.
- **Doing it to another is its own permission,** `tp.others` and so on, for ops until an administrator says otherwise. A grant or a mark of `tp` does not give it; a deny or a ban of `tp` takes it too. Naming oneself is the command itself. A mark holds it only by name (`tp.others`), never by `.*`, so a mark given before this reaches nobody it did not. A rule for `level.*`, a pack or a class does include it, as "everything" says.
- **Only a word typed to begin `player=` names anyone.** A value out of a hole never does, so text from elsewhere cannot turn a command on somebody.
- The command is handed the named player in place of the one who typed: it replies to them, the typer hears the same after their name (`Alex: you are flying`) or why it failed, and the named player is told whose doing it was.
- A command says it can with `CommandSpec::can_name_a_player()`; its handler needs nothing else. `/ship` and `/joint` act on what the typer is aboard or looks at and do not take it.

### 9.4a Gaps and regularity (found 2026-12-06; nothing here is decided)

When the owner asked what a player might want to do that they cannot, and how the design could be more regular, this is what I found from the code and the commands that exist (**read, not an exhaustive audit**). In my order of importance:

1. **Code cannot react or wait.** There are no events (a player joins, someone chats, a ship docks) and no timers, so code runs only when someone types it, until command blocks (phase 8). Both need an actor to run as, which a marked function gives. **My view: design events, timers and command blocks together as one idea of a *trigger*, in a review of its own, before phase 8.**
2. **A reading and its writing do not pair up.** A script reads `player.flying` and changes it with `/fly`, and a command gives back no value, so it cannot say what it did. A rule that would make it regular: whatever is readable and can change has a command that sets it, and a command that changes something gives the new value.
3. **Groups are text, not data.** `/perm what` is words; "is this player in team red?" has no answer in code. A `groups` attribute of a player would give it.
4. **The world cannot be edited or read block by block from code**, as far as the commands go, and what a player carries can be read but I found nothing that takes it away.
5. **Uneven links:** a level lists its players, ships and planets, a ship its players, a planet nothing. A shared variable's and a function's `.owner_key` should be `.owner` (a player, with `CONSOLE_PLAYER` for the console). **Done 2026-12-07** for what exists (see "As built (gaps 5 and 8)").
6. **Time:** `server.ticks` only; commands take `1h`, code has no `ticks_per_second` to convert.
7. **No distance helper**, and by the owner's decision no arithmetic on positions, so "who is near me" is arithmetic by hand on raw numbers, which a place measured in a ship and one in the level silently mix. `distance_between(a, b)` that refuses places measured in different things is one answer; it brushes the owner's rule.
8. **Naming:** `get_source`, `get_calling_player` have a `get_`; `all()`, `by_name()`, `get()` do not. One rule, if wanted, would change what is built. **Done 2026-12-07 for `all` and `by_name`** (`get_all`, `get_by_name`); `get_by_nickname`, `get_by_key`, `get_by_number` and `get()` are as they were.

### 9.5 Shared variables

The owner **wants real shared access to the same variables** (Q11). **[decided]** The design below was proposed with medium confidence (S7); how a script and a typed line say it, who may do what and where it is kept are in `scripting-sharing-review.md`, **[decided 2026-12-03: all of V1 to V10]**. Where the two differ, the review holds.

- **Variables live in the server's store, never in a Monty heap**; many scripts, ships and blocks read and write the same ones.
- A variable has an **owner** and **grants**: (subject, verb, object, optional expiry). The verbs are kept apart: `read`, `write`, `share`, `call` (a function with the caller's power) and `call as owner` (the marked kind). A revoked grant leaves a tombstone ("taken away by K on tick N"), so "why not?" has an answer. A group grant covers its members live, so a team is a group.
- There is **no precedent in a game** for per-variable grants **[weak: shared searches]**; Roblox asset grants, Discord's per-command overrides and Google Drive roles are the nearest, and none of them is a game's scripting store.

## 10. Command blocks

Built **last**, since block data is deferred. **[decided]** The rules, from the owner's third and fourth rounds:

- A block **remembers who placed it**. It may or may not have an **owner**. Only the placer can **claim** it, with a button in its interface; others see the owner but no button.
- **Owned:** only the owner edits it, and it **runs with the owner's privileges**, looked up at each run. **Ownerless:** any opped player edits it, and it runs as **`server block`, with op power and no identity**. Ownership is cleared **only by breaking the block**.
- **`{.}` is not allowed in a block** (a client command has no client there).
- A block's `get_calling_player()` is its owner (a stored key), or `OWNERLESS_BLOCK_PLAYER` for one with no owner; commands that act on the calling player need that player online. (It said `me` before 2026-12-06: the name is gone, see "As built (phase 7, step 1)".)
- Safeguards from the survey: the named stand-in actor, one command listing every ownerless block (T7 scored 1 for command blocks elsewhere), and a plain sign in the interface that says "runs with operator power". A banned owner's blocks lose their power at once because the guardrail ban is part of the same live lookup that gives a block its owner's groups (**to be tested when built**).
- Creating a block that runs `>` is the `automation` class, so it needs `engine:script.run`.

## 11. Compatibility with the project's rules

| Rule | How this meets it |
|---|---|
| Simulation bit-identical on Windows and Linux | Scripts' reach is commands in the stream; step budget and memory limit are deterministic; time is the game tick; expiry is a tick; no new transcendental functions. A module audit is spike S3. |
| Saved files hold only namespaced ids | Permission ids are `pack:name`; per-player data is keyed by key and its content is preserved when a plugin is missing. |
| The client's view comes only from the server's stream | Chat, nicknames and results travel as messages; a replay shows them. |
| Terrain generator versions | Untouched. |
| Dependency direction (games to plugins to engine) | The line scanner, the permission check and the Monty host live in the engine; a pack declares its commands and defaults; the engine does not know a pack. |

## 12. Phases

Tests first in each phase, the safest piece next, verify, continue (the project's phase rule). Each ends with `cargo test --workspace`, clippy and fmt passing and one commit. The order is the owner's: chat, nested parser, subcommands, ops, scripts, persistence, command blocks. **[decided]**

| Phase | Builds | Tests that lock it in |
|---|---|---|
| **S0 spikes** | **Run 2026-11-24** (`docs/history/spikes/scripting/monty_line_spikes/`): S1 worker latency per host call **not run**, since no worker is chosen (scripts run in process); S2 brace scanner against Monty's tokenizer, done; S3 audit of the fork's built-in modules for non-determinism, done; S4 step cost of lines, host calls, session size, dump and replay, done | the results in `docs/history/spikes/scripting/monty_line_spikes_results_2026-11-24.txt` |
| **1 chat** | nicknames (charset, uniqueness, protocol bump), the `chat` message, rate limit, box opens on a non-sigil line | wire round-trip; charset property test; two players with the same wish get distinct names; replay shows chat |
| **2 line language** *(built 2026-11-24, see "As built" after 4.7)* | scanner and evaluator for `/` and `.` holes (no Monty yet), escapes, typed slots, return values, errors that name the hole | scanner property tests; golden table of section 4.7; "results are never rescanned" test; client `{.}` escaping test |
| **3 subcommands** *(built 2026-11-29 with S11 and S12, see "As built" after 8.1; the result classes of S14 wait for phase 5)* | the tree in `CommandSpec`, ids, classes, usage and `help` from the tree, the self-check | every existing command parses the same text as before; usage lines unchanged except the new ones (the owner unpinned them on 2026-11-29) |
| **4a actors and ops** *(built 2026-11-29, see "As built" after 7.9)* | `Actor`, the `op` group, op-only defaults, `/perm become_root`, the root list, console as root | `/gamemode`, `light`, `tp` refused for a non-op with words; the first-start flow; empty list means nobody |
| **4b groups and grants** *(built 2026-11-30, see "As built (phase 4b)" after 7.9; `/perm new` and packs' closed start are not)* | groups, grants, the two layers, delegation, expiry in ticks, change log, `why/what/who`, `/perm new`, packs' proposed defaults | decision-record golden tests; the two-dimension conflict fixtures; a ban in the guardrail layer beats a personal allow; expiry is by tick (a clock-free test); a rename keeps grants |
| **P playtest** | the protocol in `docs/history/permissions-survey/notes-5-models-and-method.md` (five testers, three rounds, success criteria first) on tasks T3, T8, T11, T13 first; planned in `permissions-playtest.md` | **no later than the first prototype of 4b's two layers** (P10) |
| **data review** | a document: what Monty sees, and its Python names, for the owner's yes | owner's review; no code |
| **5 scripts** | the Monty host, `>` and `{>}`, budget and limits, `server.players.get_by_nickname`, `re` denied | budget cut-off at the same step every run; `{>1+1}` prints `2`; a runaway loop is stopped; a script cannot reach what the actor may not |
| **6 persistence** *(built 2026-12-02 and 03, see the two "As built (phase 6, ...)" after 9.3)* | `PerPlayer` scope, source plus store, restart and sign-off survival, shared variables and grants | restart round trip; data of a missing plugin kept byte for byte; a shared variable two scripts both see |
| **7 marked functions** *(built 2026-12-06: `me` replaced by `get_calling_player()`, references, handles as arguments of commands; built 2026-12-07: shared functions without marks, `/shared_function`; marks, loans, `call_as_owner`, the log, `variable.may`, `is_marked()` and a script box in place of the continuation prompt built later the same day; F1 to F14 approved 2026-12-07)* | marks, ceilings, "on behalf of", clearing on edit, the caller-target check; shared functions to carry them (the continuation prompt first) | the confused-deputy tests (a function with a caller's target) |
| **8 command blocks** | after block data exists: ownership, claim, ownerless stand-in, ownerless listing | banned owner's block loses power at once; `{.}` refused in a block |

## 13. Questions this draft raised

**The owner answered yes to S1 to S9 on 2026-11-24** (and renamed the setup command, 7.8). S10 came from the spike and was answered the same day (4.2). None blocks phase 1 or 2.

- **S1. Which narrower?** What first, then who (7.3). *Recommend yes; confidence medium; playtest it.* **Replaced 2026-11-30:** no testers could be found, and the owner took the study's rule instead (7.3).
- **S2. Who may type `>` on a server?** Ops only by default, a permission any admin may grant. *Recommend yes.*
- **S3. Do chat lines hold holes?** `hello {>1+1}` run as the sender, so a player can write their position into a message. *Recommend yes, same permission as `>`; without it a hole in chat is plain text.*
- **S4. Multi-line code?** A continuation prompt, no editor yet (9.2). *Recommend yes.*
- **S5. Nickname clashes?** Case-insensitive, a `_2` suffix (6.1). *Recommend yes.*
- **S6. How does Monty code call a command?** Only through `{/...}` holes today. A way from code (`server.run("/tp 1 2 3")`, or `server.commands.tp(...)` with typed arguments) belongs in the data review. *Recommend typed calls, the same checks as a typed line.*
- **S7. Shared variable grants** as in 9.5. *Recommend yes; medium confidence.*
- **S8. Singleplayer:** the local player is op **and** root. *Recommend yes.*
- **S9. Setup code details** as in 7.8 (a new code each start while no root exists, rate-limited attempts). *Recommend yes.*
- **S10. Holes inside `>` code?** *Answered 2026-11-24:* `{.}` holes are allowed inside `>` code (4.2); `{/` and `{>` stay reserved for now (proposal, not yet put to the owner).
- **S11. A `{.}` hole with a server hole inside it** (`{.say {/name}}`)? Built as an error in phase 2, because the window would have to wait for the server's answer in the middle of a line. **Answered 2026-11-24 (owner): it must be allowed; the waiting is fine.** To build (with phase 3): a server command's value has to reach the window (today only its reply text does), so a result crosses the wire as a message, the window sends the inner line, waits, runs the `{.}` hole with the value and only then sends the outer line. The server cannot see these steps as one transaction (the world may change between them), and a replay must show them in order. **Built 2026-11-29**, see "As built" after 8.1.
- **S12. Commands that reply an error but do not `fail`.** `/tp 1 2 x` replies its usage and a line goes on after it. **Answered 2026-11-24 (owner):** *a failure in a hole stops the line* (the hole is named, as phase 2 already does), and *a bare `/` line prints the command's replies and, for a failure, its message; a success prints nothing more* (the REPL rule, `repr` of the value, belongs to `>` lines). Whether a failure that is not in a hole stops anything (a `/` line has nothing after it; a script gets the value) is the result-object design, S14. Phase 3 still converts every command's own error replies into failures. **Built 2026-11-29**, see "As built" after 8.1.
- **S14. What a command returns to code: result objects.** (**Built 2026-12-02**, with `if r:` raising for a failure: see "As built (phase 5, third piece)" after 9.1.) The owner's proposal (2026-11-24): a command gives a Python object, a `CommandResult` that is a `CommandSuccess` or a `CommandFailure`, with a subclass per command (`TeleportSuccess`, `TeleportFailure`) carrying that command's own fields (whether the player was moved out of a wall); in a hole or in chat the result becomes text through `__str__`. **Measured 2026-11-24** (probe in `docs/history/spikes/scripting/monty_inheritance_probe/`, the fork at 21366f2a, release build, Windows): **Monty has class inheritance** (upstream #1264, 2026-11-16; the 2026-11-14 battery that said it had none was run two days before, and my own spikes pinned a revision that has it and never tried it). Single and multiple bases, C3 order, `isinstance`/`issubclass`, `type(name, bases, {})`, `match` with class patterns that follow the hierarchy, `__str__`/`__repr__` dispatch from `str`, `repr`, f-strings, `%`, `format`, `print`, and an instance kept in a global survives dump and restore all work. **What it does not have:** `__bool__` (an instance is always truthy, so `if not failure:` is wrong and `r.ok` is the test), `super()` (call the base by name), `@property`/`@classmethod`/`@staticmethod`, `__dict__`/`vars` (keep a list of field names), subclassing `Exception` (so a failure cannot be raised as itself; raise `RuntimeError(r.message)`), and a `@dataclass` that inherits fields from a `@dataclass`. **The host's own `repr` of a value ignores a user `__repr__`** (it prints the structure), so the line that prints `repr` must evaluate `repr(value)` inside the session. **Costs** (100 commands, a success and a failure class each): classes written out in a prelude 1.9 ms, 85 KB of model memory, a 116 KB dump, 0.6 ms to restore; classes made with `type()` the first time a command is used 0.7 ms and 41 KB in all, 73 KB of model memory, and one result costs 1.3 us (explicit `__init__`) to 3.5 us (a base `__init__(**fields)`). **Answered 2026-11-24 (owner): a result that raises when a failure is used as a success, like Rust's `Result`.** The design, run in the fork (`monty_inheritance_probe/src/bin/third.rs`, results in `results_third_2026-11-24.txt`):
  - `CommandResult` is the base (`.ok`, `.message`). `CommandSuccess` adds `.value`, `unwrap()` (the value) and `unwrap_or(default)` (the value); its `str()` is the value, or the message when there is none. `CommandFailure` adds `.reason` (a namespaced id such as `engine:no_such_player`) and has **no `.value`**; its `unwrap()` raises `RuntimeError` naming the reason and the message, its `unwrap_or(default)` gives the default, and its `str()` **raises** (so an f-string, `print`, `%` and `format` of a failure raise). `repr()` of both works, so a bare line can still show a failure. Arithmetic, `int()` and the like raise `TypeError` of themselves.
  - Per-command classes (`TeleportSuccess(CommandSuccess)`, `TeleportFailure(CommandFailure)`) are made with `type()` the first time the command is used, from what it declares in `CommandSpec`; they carry the command's own fields (the base `__init__` takes them as keyword arguments).
  - `match r:` with `CommandSuccess(value=v)` and `CommandFailure(reason=why)` is the intended way to look at a result; `r.ok` is the other test.
  - **The host does the unwrapping** in a `{/...}` hole and in a typed slot: a success gives its value, a failure stops the line and names the hole (S12). A bare `/` line prints the replies and, for a failure, `.message` (read directly, never through `str()`). A chat line that holds a failed hole stops with the error.
  - **The one gap:** `if r:` is true for a failure, because Monty has no `__bool__` dispatch, and the fork patch (about 20 lines at `Instance::py_bool`, read not built) could make it false but not raise. Accepted: the documents say `if r.ok:` or `match`. The patch stays optional. (**Superseded 2026-12-02:** the fork dispatches `__bool__` now, a failure's truth test raises, and the owner decided to keep that.)
  - Found while drafting: a base class that records its field names must do so for the failure's own `reason` too, or `repr` leaves it out (fixed in the build, with a test).
- **S15. The four hand-split commands and the tree.** **Answered 2026-11-29 (owner):** their usage lines are not pinned; reimagine how they look and work, as seems best for now; no final design is settled. Built as in "As built" after 8.1.
- **S13. What a command inside a hole says.** Its replies are shown to the player as they happen, like a `print` inside a nested call in Python. The other choice is to keep them out (the hole is worth only its value). *Recommend showing them:* a player who types `{/fly}` in the middle of a line wants to know that it ran. Raised by phase 2.

## 14. What nobody has measured

Everything here is a design on paper. **Not run, and to be measured before the first build:** the brace scanner against Monty's tokenizer (S2); the cost of a hole (Monty's earlier measurement was 4.5 microseconds a host call in process, 2026-11-14, and a worker would add its latency); the dump and restore time of a realistic session; the limits in 4.4; the module audit (S3). The permission rule is one study of novices on file permissions, which did not test two layers or games (`permissions-survey.md` D1), so the playtest is the part of this plan that is evidence, not opinion.

## 15. Where each decision came from

| Decision | When | Where |
|---|---|---|
| Holes, sigils, typed slots, innermost first, any failure aborts the line | 2026-11-23 round 2 | owner's answers to Q4, Q5 |
| Escapes only `\\ \{ \}`, no quoting, no `{{` | 2026-11-23 rounds 4 and 5 | the owner's replies |
| `re` removed from the fork; op-only `gamemode`, `light`, `tp` | 2026-11-23 | the owner's replies |
| Pythonic results; no parallelism, no snapshots; by-nickname look-up; subcommands in the spec | 2026-11-23 round 3 | |
| Marked functions, command-block ownership, ownership cleared only by breaking | 2026-11-23 rounds 3 and 4 | |
| P1 to P10 | 2026-11-23 | answers to the survey's ten questions; P2 without tags, P8 with `[A-Za-z0-9_]` up to 32 |
| Real chat first; per-player scripts on the server, no export; shared variables wanted; no `server.players` until a data review | 2026-11-23 round 1 and 2 | Q1, Q10, Q11 |
