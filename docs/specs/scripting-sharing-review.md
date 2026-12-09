# Sharing review: shared variables, and what they are called

**Status: answered by the owner on 2026-12-03 (see "Answers") and built the same day** (what differs: `scripting-spec.md`, "As built (phase 6, shared variables)"). `scripting-spec.md` 9.5 and S7 decided that there are shared variables with an owner and grants; this fixes how a script and a typed line say it, because nothing is put in a script's reach until its names have been reviewed.

## Answers (the owner, 2026-12-03)

**"I approve of all V1-V10."** So V3 is `get()`, `set(value)` and `change(function)`; the dictionary spelling that became possible after the questions were first put is not part of it.

## What it would look like

You, typing:

```
>score = server.shared_variables.create("red_score", 0)
>score.set(score.get() + 1)
>score.get()
1
/shared_variable grant red read red_score
/shared_variable grant red write red_score for 1h
```

A member of the group `red`:

```
>score = server.shared_variables.get_by_name("red_score")
>score.change(lambda points: points + 10)
11
```

## What to decide

| | Question | Recommendation | Confidence |
|---|---|---|---|
| **V1** | Where does a script find them? | `server.shared_variables`, with `get_all()`, `get_by_name(name)` and `create(name, value)` (renamed from `all()` and `by_name()` on 2026-12-07). Shorter choices: `server.variables`, or a name of its own, `shared`. | medium |
| **V2** | Whose are the names? | **One set of names for the whole server;** who creates a name owns it. Letters, digits and `_`, a letter first, at most 32, lower case. | medium |
| **V3** | How is a value read and written? | `get()`, `set(value)`, `change(function)`. A dictionary spelling became possible later the same day (see V3 below). | medium |
| **V4** | What can one hold? | What a session can save: `None`, bool, int, float, str, bytes, and lists, tuples, dicts, sets and frozensets of these. No players or ships (keep `me.key`, `ship.number`), no functions. **Changed 2026-12-06 by the owner: references to players, ships, planets and levels too** (`scripting-spec.md`, "As built (phase 7, step 2)"). | high |
| **V5** | The verbs | `read`, `write`, `share`. `call` and `call_as_owner` come with marked functions (phase 7). | medium |
| **V6** | Is writing a value a command? | **No: `create`, `set`, `change` and `delete` are methods. Who may do what is commands.** This is an exception to your data review's D1. | medium |
| **V7** | Who may create, and what can ops do? | Anyone who may run code creates, under a permission of its own so that it can be taken away. Root and the console may do anything with any variable; **ops get nothing extra**. | medium to low |
| **V8** | What does one see who may not? | Errors that say what is missing, and who took it away. | medium |
| **V9** | How much? | For each owner 100 variables and 256 KiB, no variable over 64 KiB. | low: guesses |
| **V10** | Where are they kept? | In the world file, grants with the variables. Groups stay in the server's files. | medium |

## V1 and V2: finding one

- `server.shared_variables.create("red_score", 0)` makes it, owned by you, and gives it. A name that is taken: `ValueError: there is already a shared variable red_score`.
- `.get_by_name("red_score")` gives it, or `LookupError: there is no shared variable red_score` (an error rather than `None`, as D5 had it for players).
- `.get_all()` lists the ones you own or hold a verb on.
- One has `.name` and `.owner_key` (the owner's key as text, `None` for the console's). It shows as `SharedVariable('red_score')`, without its value.
- **The cost of one set of names:** somebody can take a name before you. A script that must not be fooled compares `.owner_key`. The other choice, a set of names for each owner, avoids that, but then every line that reaches another's variable must say whose, by a 64-character key or by a nickname, which is not an identity and cannot name someone who is away.
- A session that keeps one in a variable (`score = ...`) should have it saved with the session, by name. As saving is built now it would be listed as not saved after each sign-on; I would add this.

## V3: reading and writing

- `get()` gives **a copy**. `names.get().append("x")` changes nothing; `names.change(lambda old: old + ["x"])` does.
- `change(function)` is `set(function(get()))` and gives the new value. It needs both `read` and `write`.
- **No locks are needed:** a script's line runs whole on the server's thread, and nothing else runs in the middle of it (read in the code, not tested). A line that fails half way leaves what it had written, as it leaves the commands it ran.
- **Why not `score.value += 1`:** the interpreter has no `@property` (checked: refused), and **silently ignores a class's own `__setattr__` and `__getattr__`** (checked), and objects the server hands out refuse assignment by your D6.
- **`shared["red_score"] += 1` is possible since the fix below** (as first written, this said it was not: a class's `__getitem__` and `__setitem__` could not ask the server). It would be a name of its own, `shared`, made by the script's prelude and working like a dictionary: `shared["red_score"]`, `shared["red_score"] += 1`, `"red_score" in shared`. It cannot hang under `server`, whose objects do not take `[...]`.
- **I still recommend `server.shared_variables` with methods:** a variable also has an owner, grants and `delete()`, which a dictionary has no place for (and the interpreter has no `del`); and `shared["names"].append("x")` looks even more like it changes something than `names.get().append("x")` does. The dictionary reads far better for counters, and could be added beside the methods. **Your call.**
- A shared variable could now also act as its value (`if score:`, `str(score)`, `score == 5`). I recommend it does not: `get()` says that something is read, and a comparison of two variables stays a comparison of which variables they are.

## V5 and V6: who may do what

```
/shared_variable grant WHO VERB NAME [for TIME]
/shared_variable revoke WHO VERB NAME          (VERB may be *)
/shared_variable list                          (what you own or may use)
/shared_variable rules NAME                    (who holds what on it, and what was taken away)
/shared_variable why WHO NAME
```

- WHO and TIME are `/perm`'s: `everyone`, a group, a connected player's nickname or a key; `30s`, `10m`, `1h`, `2d`, by the world's clock. A group's grant covers whoever is in it at the moment.
- From code the same: `commands.shared_variable.grant("red", "read", "red_score")`.
- The owner holds every verb and cannot lose it. `write` does not include `read` (you decided the verbs are apart). Whoever holds `share` may grant and revoke the verbs they hold themselves, as `/perm` delegates.
- There are only grants: no deny, no layers. A revoked grant leaves a note of who took it and when.
- `.delete()` is for the owner, root and the console.
- **V6, the exception to D1.** D1 made every change a command so that there is one list of permissions and a recording holds every change. A shared variable is the scripts' own data, not the game's: a command's arguments are words and cannot carry a dictionary or a list of lists; a replay does not run scripts and no client is shown the values, so a recording needs nothing. Who may do what stays in commands.

## V7: creating, and ops

- A permission that is no command, `engine:script.create_shared_variables`, proposed for everyone (who may run code, which is for ops until an administrator says otherwise).
- Root and the console may read, write, share and delete any variable. An op may not, unless granted: what a player keeps is theirs. (Anyone holding the world file can read it all anyway.)

## V8: refusals

- `PermissionError: you may not read red_score: it is a1b2c3d4's`, or, after a revoke, `...: Alex took that away (tick 12000)`.
- That a name exists is not hidden: `create` would give it away.

## V9: room

- Measured as saved sessions are (16 bytes a value, and the bytes of texts), apart from a session's own 256 KiB. What a writer puts in counts against the **owner**: whoever may write can fill the owner's room, and the writer is the one told (`ValueError`).

## V10: where

- A section of the world file, `engine:shared_variables`. A variable's grants go with it.
- **The catch, since you moved the ops out of the world file for a like reason:** a world brought from elsewhere brings its grants, and a grant to a group means whatever group of that name this server has. What a grant gives here is only data that came in the same file, so I think it is harmless. That changes with `call_as_owner` (phase 7), which should be looked at again then.

## Found while testing this: a bug in what was built (fixed 2026-12-03)

**Reading anything of a player, ship or planet failed inside the function given to `sorted`, `list.sort`, `max`, `map` or `filter`**, and said the attribute did not exist:

```
>sorted(server.players.get_all(), key=lambda p: p.nickname)
AttributeError: 'Player' object has no attribute 'nickname'
```

The cause was the interpreter's: in those places, and in a class's special methods, it cannot pause to ask the server. The fork now lets the server answer there on the spot (spec, "As built (phase 5, asking from inside the interpreter's own work)").

## Not checked

The probes used the script host with a stand-in game and were not kept. Nothing about shared variables was run in the game or on Linux, and the `shared[...]` spelling was tried only as a class of a script's own. The limits of V9 are guesses.
