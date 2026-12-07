# Functions review: shared functions, marked functions, and what they are called

**Status: F1 to F14 approved by the owner on 2026-12-07. All of it is built (2026-12-07), with two changes from the words below: `.marked` is the method `is_marked()`, and in place of F14's continuation prompt there is a script box, an editor (`scripting-spec.md`, "As built (phase 7, step 7)").** `scripting-spec.md` 9.4 and P5 decided that a shared function runs with its caller's power unless its owner marks it, and the four additions to a mark. This fixes what a shared function *is* and how a script and a typed line say it, because nothing is put in a script's reach until its names have been reviewed. It is phase 7. The owner's answers of 2026-12-06 changed the plan (below), and **the three things they asked for first are built** (`me`, references, handles as arguments); the fourteen questions are put again.

## Answers (the owner, 2026-12-06 and 2026-12-07)

**2026-12-07: F1 to F14 are approved as recommended, with `.owner` for variables and functions, and `variable.may(get_calling_player(), "write")` for the check on a variable (F10).** The owner took gaps 5 and 8 of `scripting-spec.md` 9.4a (links, names): `all()` and `by_name()` are `get_all()` and `get_by_name()`, and `.owner` is built for variables. **Later the same day:** `by_nickname()`, `by_key()` and `by_number()` are `get_by_nickname()`, `get_by_key()` and `get_by_number()`; calling by a typed line stays the command's own permission, with no `engine:script.call_shared_functions`; and marks and the actor with a ceiling are next. Then: "continue with phase 7".

On 2026-12-06 the owner approved "mostly" and decided these.

- **Renames:** `update_shared_copy()`, `delete_shared_copy()`, `get_source()` (done in the text below).
- **`me` is removed entirely, for now** (it can come back if it is needed). `get_calling_player()` replaces it everywhere: in a typed line it is the one typing, in a shared function the caller. **Built**, as the first step of three.
- **The console and an ownerless block are players of the right privileges, not `None`:** `get_calling_player()` gives the constants `CONSOLE_PLAYER` (root) and `OWNERLESS_BLOCK_PLAYER` (the stand-in of 6.3), which are also what one compares with to test who is calling. **Built.** What I chose where it was open: each has `.key` of `None` and a `.nickname` (`console`, `server_block`) that no real player is given; every other attribute of a player is a `LookupError: the console is not in the world`; and `.may()` asked of another player needs `engine:script.observe_other_players` (of oneself it is free). **My choices, for the owner to take or change.**
- **`calling_player_may(...)` is not made:** a check is `get_calling_player().may("tp")`. **Built** (`may` takes one command or subcommand, as `/perm` writes them).
- **Shared variables and saved sessions hold references** to players, ships, planets and levels, and later to entities other than players. **Built:** a reference read back is a live handle again, checked against its reader then; a thing that is gone is the `LookupError` it already is. The console and an ownerless block are kept as references too. Not references, because they are no thing in the game: a place, a speed, the server, the lists `server.players` and the like.
- **Handles are accepted where a command takes a player, a ship, a planet or a level** (the order the owner approved was `me` first, then references, then this). **Built:** to a command a player is their key, a ship or a planet its number, a level its name. The console and an ownerless block are refused: no command can name them.

## What marking is

Normally a function runs with the power of **whoever calls it**: if you may not `/tp`, a function that does `commands.tp(...)` fails for you at that line. **Marking is its owner saying: when this function runs, use my power instead, but only for the commands I list** (the *ceiling*). So a player who may not `/tp` can call a marked `home` that does, and nothing else of the owner's power comes with it. Only the owner marks; the power is the owner's *at the moment of the call* and is cut to the list; anyone else's edit clears the mark; each call is logged "on behalf of" the caller. It is the pattern of a program that runs with its owner's rights (`setuid`, `sudo` for one command).

## What it would look like

You (an op), typing:

```
>def home(): commands.tp(10, 64, 3); return "home, " + get_calling_player().nickname
>server.shared_functions.create("home")
/shared_function mark home tp
/shared_function grant everyone call_as_owner home
```

A player who may not run code or `/tp`:

```
/shared_function call home
```

A function that guards a shared variable, so that others can add a point and cannot set the score:

```
>server.shared_variables.create("red_score", 0)
>def add_point(): return server.shared_variables.get_by_name("red_score").change(lambda points: points + 1)
>server.shared_functions.create("add_point")
/shared_function lend add_point read red_score
/shared_function lend add_point write red_score
/shared_function grant red call add_point
```

A function that takes a player (a reference, since 2026-12-06), and checks what the caller may do:

```
>def welcome(player): assert get_calling_player().may("tp"), "you may not"; return "welcome, " + player.nickname
>server.shared_functions.create("welcome")
>server.shared_functions.get_by_name("welcome")(server.players.get_by_nickname("Blake"))
```

## Found by trying the interpreter

A throwaway test of the script host against a stand-in game (release build, Windows; not kept):

- **A second session can run while the first waits for an answer,** on a second interpreter thread, also from inside a sort key.
- **A session keeps who `me` was when it first asked.** (This was found when `me` still was a name.) A function that had read `me.key` for its owner still gave the owner's key when run for another; one that first read it while run for another went on giving the other's key to its owner. So a function run in its owner's live session would not know who is calling, without a change to the interpreter. `get_calling_player()` asks the server each time, so it does not have that fault, but a name the game answers (`server`, `CONSOLE_PLAYER`) is still kept by the session that asked.
- **The caller's step budget sees nothing of the other session:** ten calls that each added up 100,000 numbers cost the caller 88 steps.
- **A function cannot be handed to the server,** and has no `__name__`. What the server can have of it is its source, which a session's record holds for a `def` typed as a line of its own (a lambda or a second name for a function is not kept).
- **One line holds only simple statements:** `def f(n): if n: return 1` is a `SyntaxError`, and so is a loop in a body. `a if c else b`, comprehensions and `assert` work.
- **A default that names a variable of yours** (`def f(x, base=base)`) fails where the variable is missing, when the definition runs. A name used only in the body fails when the call runs.
- An object of a class with `__call__` can be called, also by `map`. `exec` and `eval` work.
- **Cost,** with the server's own prelude and 51 stand-in commands: a new session, a definition and one call **1.1 ms**; a call in a session already there 0.12 ms, or 0.19 ms with a new interpreter thread.

## What to decide

What the answers above changed is marked **(changed)**.

| | Question | Recommendation | Confidence |
|---|---|---|---|
| **F1** | What is a shared function? | **A copy of your definition that the server keeps, run in a new session at each call.** Not a window into your own session. | medium |
| **F2** | What are the names in code? **(changed)** | `server.shared_functions` with `get_all()`, `get_by_name(name)`, `create("home")`; one is called like a function, and has `.name`, `.owner` (a player: `CONSOLE_PLAYER` for the console), `.marked`, `get_source()`, `update_shared_copy()`, `delete_shared_copy()`. | medium |
| **F3** | How does someone call who may not run code? | **`/shared_function call NAME [WORDS...]`**, under a permission proposed for everyone. | high that there must be a way; medium on its spelling |
| **F4** | The verbs | `call`, `call_as_owner`, `write`, `share`. **The verb needed follows the mark.** Only the owner gives `call_as_owner`. | medium |
| **F5** | Marking | Only the owner: `/shared_function mark NAME WHAT...`, naming commands one by one or by subtree; no whole pack or class. | medium |
| **F6** | What is "the owner's data"? | **The shared variables the owner lends the function,** one by one: `/shared_function lend NAME read VARIABLE`. | medium |
| **F7** | What does another's edit clear? | The mark **and the loans.** | high |
| **F8** | Who is the one calling, inside? **(decided)** | `get_calling_player()`, always. Commands act on the caller; in a marked function the owner's power allows them. | decided |
| **F9** | What may no function do? | Change who may do what; call another owner's function; in a marked one, `exec` or `eval`. | high, medium, medium |
| **F10** | The check on a target the caller names **(changed)** | The function's author asks: `get_calling_player().may("tp")` for a command (**decided**), and for a variable `variable.may(get_calling_player(), "write")`. | medium to low |
| **F11** | Who pays? | The caller's line: its steps, questions, copying, commands and printing. At most 4 calls deep and 100 calls a line. | high |
| **F12** | Where are they kept, and how much? | Source and grants in the world file; **marks and loans in a server file.** For each owner 100 functions and 256 KiB, none over 16 KiB. | high on the server file; low on the numbers, which are guesses |
| **F13** | What is logged? | A line on the server's console for each call of a marked function, and `/shared_function calls NAME` for its owner. | medium |
| **F14** | Longer definitions | **Build the continuation prompt (S4, approved, not built) first.** | medium to high |

**What the decided rule means, to be sure of it:** an unmarked function runs with **your** power. If you are an op and call a function a stranger shared, their code can do what you can, short of F9. `get_source()` lets you read it first, and its owner can change it afterwards. I would keep the rule as decided and not add a question at each call.

## F1: what a shared function is

- `create("home")` takes the definition of `home` that your session saves, as typed. You must have defined it on an earlier line. It is run once on its own and refused if that fails: `home cannot stand on its own: NameError: name 'base' is not defined`.
- Redefining `home` in your session changes nothing shared until `update_shared_copy()` (by one who may `write`, from their own definition of that name).
- A call keeps nothing for the next one. What lasts goes in shared variables. Your private variables and helpers are not there: **this narrows "the owner's data"** (F6).
- **The other choice,** running it in your live session, gives it your variables and helpers as they are. It costs a change to the interpreter (a session keeps what the game answered it first, so a name the function reads would be the owner's); every caller's call fills your session's memory; redefining changes what others run at once; and a function with your mark could see all you have.
- Calls cost a new session each, about a millisecond. Command blocks that call every tick would need sessions kept ready (phase 8).

## F2: names in code

- `create("home")` takes the name as text, since a function cannot be handed over. One set of names for the whole server, spelled as shared variables' are (V2).
- `server.shared_functions.get_by_name("greet")("Blake")` calls one. **(changed)** Arguments and what it gives back are plain data (V4) **and references to players, ships, planets and levels** (a player is passed as the player), copied; a function is not.
- `.owner` replaces `.owner_key` (**changed**): a player, which is `CONSOLE_PLAYER` for the console, so that `function.owner == get_calling_player()` says it is yours. **Done 2026-12-07 for shared variables, which was built with `.owner_key`** (the owner accepted it).
- A failure inside is a `RuntimeError` in the caller that names the function and says what failed. Running out of anything stops the whole line.
- `.get_all()` lists those you own or hold a verb on. Holding any verb lets you read `get_source()`.
- A permission that is no command, `engine:script.create_shared_functions`, proposed for everyone who may run code.

## F3: calling from the command line

- `>` code is for ops until an administrator says otherwise, so without this a mark helps nobody who needs one.
- Words arrive as text, always: `def double(n): return int(n) * 2`. Nothing is guessed to be a number.
- It prints what the function prints and gives. A permission that is no command, `engine:script.call_shared_functions`; a grant on the function is needed besides.

## F4 and F5: grants and marks

```
/shared_function grant WHO VERB NAME [for TIME]
/shared_function revoke WHO VERB NAME
/shared_function list | rules NAME | why WHO NAME
/shared_function mark NAME WHAT...        (owner only)
/shared_function unmark NAME
/shared_function lend NAME VERB VARIABLE  (owner only)
/shared_function take_back NAME VERB VARIABLE
```

- Calling a marked function needs `call_as_owner`; an unmarked one, `call`. Holding the other is refused with words, so **a change of mark never silently changes whose power you use.**
- WHAT is written as `/perm` writes it: `tp`, `ship.push`, `ship.*`, `engine:script.observe_other_players`. The power at a call is what the owner holds **then**, cut to this list. A banned owner's functions lose it at once.
- The owner, root and the console may unmark or delete. Only the owner marks and lends.

## F6 and F7: data

- Inside any shared function a shared variable is reached with **your own grants, and what its owner lent it.** A variable whose name the caller passes in is therefore not opened by the owner's grants unless it was lent.
- A loan is cut to what the owner holds at the call.
- If anyone but the owner changes the source, the mark and every loan go. Without that, `write` on a function would be `read` on all it is lent. The owner's own `update_shared_copy()` keeps them.

## F8 to F10: the confused deputy

- `get_calling_player()` is the one whose line this is. In a marked function `commands.tp(...)` therefore moves the caller, allowed by the owner's power.
- No function, marked or not, may run a command of the permission class or change the grants, marks or loans of anything (P5, extended to functions).
- A function may call only functions of its own owner. A marked function that called a stranger's would hand the stranger's code the mark. (As built, a function it calls does not get the mark at all, so the two guard each other.)
- A marked function that ran its caller's text as code would hand the caller the mark, so `exec` and `eval` are refused in one (that there is no other road to them is **not checked yet**).
- **The server cannot know which of a function's values came from its caller.** So the fourth addition of 9.4 is the author's to write: `get_calling_player().may("tp")` says whether the caller could run it themselves. **(changed)** For a variable the caller names, `variable.may(get_calling_player(), "write")` says whether that player's own grants allow it (grants are the variable's, and its `rules` say them); the other spelling would be `get_calling_player().may_write(variable)`. A one-line use: `assert get_calling_player().may("tp"), "you may not"`.
- **(new)** A player the caller names is now a player, not a nickname: `def welcome(player)` is given `server.players.get_by_nickname("Blake")`, and what it may read of them is what the caller may read (a reference is read by whoever reads it, not by whoever stored it).

## F11 to F13: budget, keeping, log

- The fork lets a host charge steps to a session that waits for an answer; from inside a sort key it needs a change to the fork (both **read in the code, not built**). Each running function has a session of its own, bounded by its own memory limit.
- **Marks and loans in a server file,** beside the rules, each tied to the source it was given for: a world file brought from elsewhere then carries functions and no power. This is why you moved the ops out of the world file. If the source differs when the server starts, the mark is gone.
- The log line reads `function home of a1b2c3d4 on behalf of Alex`.

## F14: longer definitions

A function that checks anything is cramped in one line of simple statements. The continuation prompt (the box stays open over several lines until a blank one) was approved as S4 and is not built. It needs a way to type and send several lines in the window, and I have not looked at what that costs there.

**The owner, 2026-12-07:** one editing box, like a little Notepad, whenever a line starts with `>`, reusable for books, notes and files. Built so: `scripting-spec.md`, "As built (phase 7, step 7)".

## Order of building

0. **Done (2026-12-06):** `me` out, `get_calling_player()`, the two constants and `.may()`; references in shared variables and saved sessions; handles as arguments of commands.
1. **Done (2026-12-07), otherwise than written:** the owner asked for an editor box in place of the continuation prompt (F14).
2. **Done (2026-12-07):** who is acting: a function as an actor with a ceiling, apart from whom a command is about; what no function may do. See "As built (phase 7, step 5)" in `scripting-spec.md`.
3. **Done (2026-12-07):** the script host runs a kept definition with arguments in a new session (`RunSettings::inputs`, a run handed values by name), paid from the caller's line in the way below.
4. **Done (2026-12-07):** the store (one store for variables and functions now), `server.shared_functions`, `/shared_function` with `call`, `grant`, `revoke`, `list`, `rules` and `why`: unmarked functions. See "As built (phase 7, step 4)" in `scripting-spec.md`.
5. **Done (2026-12-07):** marks and the log, then loans and `variable.may` ("As built (phase 7, step 6)").

## Not checked

Nothing was run in the game with a window, or on Linux. That a paused session can be charged, that arguments can be handed to a new session (the script host does so for saved values) and that `exec` can be taken away are beliefs from reading the code or from nothing, as marked. No numbers here come from a real server's load.
