# Data review: what a script sees, and what it is called

**Status: answered by the owner on 2026-12-01 (see "Answers" below). Nothing is built yet.** `scripting-spec.md` 8.3 puts nothing in a script's reach until this list has been reviewed ("a careful review of what data items will be exposed in monty and what names they will have there", the owner). Already decided there: `server.players.get_by_nickname("Alex")` gives a player with `.nickname` and `.key`, and a nickname is never a key.

**How to answer:** the questions are D1 to D10 below. "Yes to all" or "yes except D4 and D8" is enough.

## Answers (the owner, 2026-12-01)

All the recommendations are accepted except two changes, which the rest of this document follows:

- **D3: the permission is called `engine:script.observe_other_players`**, not `engine:script.observe`. "Descriptive names are better than shortened names."
- **D4: positions get no arithmetic at all.** No vector type, no change to the fork for it, no unpacking. A position (and a velocity, and a spin) is a small game object with `.x`, `.y` and `.z`, sent whole when the object is made, so two of them are equal when all three numbers are. `+` and `*` on one are a `TypeError` (to be checked when built; the tuple that was the other choice joins two of them with `+`, which is the trap this avoids). The three numbers do arithmetic on their own: `p.x + 5`.

**Positions (the owner, 2026-12-02, while this was being built):** a thing has `position_in_level`; what is on or in something else also has `position_in_planet` with `planet`, and `position_in_ship` with `ship`, each `None` where there is none; stars and galaxies will bring their own. So where section 3 says `position` and `voxel`, read `position_in_level` and `voxel_in_level`. What was built is in the spec ("As built (phase 5, fourth piece)" and "fifth piece"); speeds are named the same way (`velocity_in_level`, `velocity_in_ship`, `velocity_in_planet`).

## What to decide

| | Question | Recommendation | Confidence |
|---|---|---|---|
| **D1** | May a script change anything other than by running a command? | **No.** Data is read-only; every change is a command, so there is one list of permissions and a recording holds every change. | high |
| **D2** | The names and the first list (section 3) | Take them; add later as scripts ask for more. | medium |
| **D3** | Who may read what (section 4) | Public things and your own: anyone who may run code. Anything else about others: one new permission, `engine:script.observe_other_players`, proposed for ops. | medium |
| **D4** | What is a position? | **Answered: no arithmetic at all.** A small object with `.x`, `.y`, `.z` (see "Answers"). | owner |
| **D5** | `get_by_nickname` finds nobody: an error, or `None`? | **An error** that says so. `None` would fail one step later with a message about `NoneType`. | high |
| **D6** | Two more changes to the fork: refuse assignment to game objects, and let them print readably | **Both.** Today `me.flying = True` succeeds, changes nothing, and the script then reads back `True`. | high for the first, medium for the second |
| **D7** | How does code run a command? (the spec's S6) | `commands.tp(10, 64, 3)`: the same check and the same result as a typed line. | medium |
| **D8** | Which built-in modules stay (section 6) | 19 of 28; remove 9. | medium; low for `time` and `datetime` |
| **D9** | Can a script read blocks? | **Not in the first version** (section 7). | medium |
| **D10** | Where do a script's random numbers come from? | A secret the server keeps, with the owner's key and the tick. The spec has the world seed, which every client is sent, so anyone could work out the draws. | high |

## 1. What the interpreter does, which shapes the names

Run on the fork at 693cfe46 with a stand-in game (`../history/spikes/scripting/monty_host_object_probe/`, output in `../history/spikes/scripting/monty_host_object_results_2026-12-01.txt`):

- **Reading is live.** An attribute that was not sent with the object is asked of the game each time. 1,000 such reads took 1.1 ms, 1,000 of one sent up front 0.13 ms, with a stand-in that does no work.
- **Assigning changes only the script's copy.** `alex.z = 100` succeeds, the game is not asked, and `alex.z` is then 100. A made-up name (`alex.helth = 20`) is accepted too.
- **`==` compares only what was sent up front.** Objects sent with nothing are all equal: two different players compared `True`. **So every object must carry its identity up front, and nothing that can change.**
- **Game objects cannot be dict keys or set members.** A script uses `.key` or `.number`.
- **`for p in server.players` and `len(server.players)` do not work** (`TypeError`). A list comes from a method.
- **There is no `dir()`, no `help()` and no `yield`.** A call of an unknown name reaches the game, so the game can provide `help`.
- **A stored object still works after the session is saved and loaded**, and still compares equal, if the game makes its id from its identity. (The spec's section 3 says a restored session holds dead objects. That was about the Python package's own bookkeeping, not the interpreter.)
- **A class defined in a script gets full arithmetic** (`__add__`, `__sub__`, `__iter__`, and so on), **but the game cannot make instances of it** to hand to a script. That is why the vector first recommended for D4 would have needed a change to the fork; the owner chose no arithmetic instead, so none is made.

## 2. Rules for the list

1. **A script reads; it changes through commands** (D1).
2. **An object is a handle.** It carries its identity; everything else is read at the moment it is asked for. What it stood for being gone, reading raises an error that says so (`that player is not here`).
3. **Reading changes nothing.** No read makes terrain, loads a ship from its file, or starts a computation that alters state.
4. **Each plugin declares what it shows,** as it declares its commands: the name, the type, who may see it and one line about it. The engine knows nothing of Cave's names; two plugins claiming one name stop the server from starting.
5. **Names are Python names in whole words.** A collection has `get_all()` and `by_…()` (`get_by_name()`; renamed from `all()` and `by_name()` on 2026-12-07). A yes-or-no is a plain adjective (`flying`, `held`).
6. **Units:** voxels, voxels per second, ticks, radians, kilograms. A position is in floating point, which gets coarse very far out; `voxel` gives exact whole numbers.

## 3. The first list

### What a script starts with

| Name | Is |
|---|---|
| `server` | the way to everything below |
| `me` | the player the script runs as; for the console or an ownerless command block, reading it is an error |
| `commands` | the server's commands as functions (section 5) |
| `help(thing)` | the names an object has, with their line of description |

### `server`

| Name | Gives | In the game today |
|---|---|---|
| `server.players.get_all()`, `.get_by_nickname(name)`, `.get_by_key(key)` | players who are connected | readable |
| `server.ships.get_all()`, `.get_by_number(n)` | ships, `n` as the commands say it | readable |
| `server.planets.get_all()`, `.get_by_name(name)` | planets | readable |
| `server.levels.get_all()`, `.get_by_name(name)` | levels, such as `voxunami_cave:overworld` | readable |
| `server.ticks`, `server.ticks_per_second` | the world's clock | readable |
| `server.game_mode` | `"creative"` or `"survival"` (Cave) | **needs a way to read it** |

### A player (`me` is one)

| Name | Type | From | Others may be read | In the game today |
|---|---|---|---|---|
| `key` | text, 64 hex digits | engine | by anyone | readable |
| `nickname` | text | engine | by anyone | readable |
| `position`, `voxel` | position (`.x .y .z`); three whole numbers | `player_presence` | observe_other_players | readable |
| `level` | level | `player_presence` | observe_other_players | readable |
| `ship` | the ship aboard, or `None` | `player_presence` | observe_other_players | readable |
| `yaw`, `pitch` | radians | `player_presence` | observe_other_players | readable |
| `velocity` | velocity | Cave | observe_other_players | **needs a way to read it** |
| `flying`, `thrusters`, `buckled` | yes or no | Cave | observe_other_players | readable (thrusters only by switching: **needs one**) |
| `piloting` | ship or `None` | Cave | observe_other_players | **needs a way to read it** |
| `inventory` | list of `(item, count)` | `player_presence` | observe_other_players | readable |

### A ship

| Name | Type | Others' may be read | In the game today |
|---|---|---|---|
| `number` | whole number | by anyone | readable |
| `level`, `position`, `voxel` | | observe_other_players | readable |
| `velocity`, `spin` | each three numbers `.x .y .z` (voxels/s; radians/s) | observe_other_players | readable |
| `mass` | kilograms | observe_other_players | readable |
| `held`, `vanishes` | yes or no | observe_other_players | readable |
| `players` | who is aboard | observe_other_players | readable |
| `pilot` | player or `None` | observe_other_players | **needs a way to read it** |
| `coupled` | the ships joined to it | observe_other_players | readable |
| `loaded` | no for a ship put away in a file, which has only `number`, `level` and `position` | observe_other_players | readable |

Ships have no names today. Your own ship (the one you are aboard) needs no permission.

### A planet, a level

| Name | Type | Read by |
|---|---|---|
| `planet.name` (its generator's id), `.level`, `.position`, `.velocity` | | anyone: every client is already sent every planet of its level |
| `level.name`, `.planets` | | anyone |
| `level.players`, `.ships` | lists | observe_other_players (with it, all; without it, only yourself and your ship) |

### Left out on purpose

Blocks (D9). What another player is pressing or looking at. Chat. Groups, rules and the list of ops (`/perm` asks about those, with its own permissions). The world seed. Client settings (they are the window's; `.` commands reach them). Dropped items, places and rivers, orbits, gravity, joint and docking details, time of day: each can be added when a script wants it.

## 4. Who may read what (D3)

- **Anyone who may run code** reads: the list of connected players with `key` and `nickname`, levels, planets, ship numbers, the clock, the game mode, everything about **themselves**, and the ship they are aboard. (`/gamemode` alone, which says the mode, is for ops today; whether that stays is an open point of phase 4a, and should be answered the same way as this.)
- **`engine:script.observe_other_players`** (class `read`, proposed for ops) reads the rest. One permission, granted or denied like any other: `/perm grant builders engine:script.observe`. Without it, the read raises an error that says what may not be seen.
- A script runs with **its actor's** power (the spec's 6.3), so a command block reads what its owner may.
- This is stricter than what clients are sent today (section 9).

It is a permission that is no command, which phase 4b does not have yet.

## 5. Commands from code (D7)

- `commands.tp(10, 64, 3)`, `commands.ship.push(1, 0, 0)`, `commands.level()`, `commands.level.go("voxunami_cave:overworld")`, `commands.gamemode.creative()`.
- Arguments by position or by the name in the usage line. Today's names (`x`, `state`, `seconds`, `where`, `who`, …) are all legal in Python. A command that takes "the rest of the words" (`/tp`, `/light multiscale`, `/ship distance`) takes them as positions.
- The same permission check as a typed line, its replies shown to the player, and the result object of the spec's S14.
- Only the server's commands: a `.` command is the window's, and a script runs on the server.
- No command returns a value today. Proposed: add one only where something is made or found (`ship.create` giving the new ship). Data comes from the objects above.

## 6. Modules (D8)

28 built-in modules import today. All randomness and clocks can be pinned (spike S3).

- **Keep (19):** `math`, `random`, `itertools`, `functools`, `collections`, `dataclasses`, `json`, `statistics`, `copy`, `bisect`, `fnmatch`, `decimal`, `hashlib`, `base64`, `binascii`, `unicodedata`, `typing`, `annotationlib`, `sys`.
- **Remove (9):** `re` (already decided: one call cannot be interrupted); `os`, `os.path`, `pathlib`, `asyncio`, `csv`, `tomllib` (nothing for them to reach, and less to audit); `time`, `datetime` (a game has no date; `server.ticks` is its time).

## 7. Why not blocks yet (D9)

Reading a block in terrain nobody has visited runs the terrain generator (10 ms or more for a brick) and records which generator made that region, so a read would change the world and cost far more than the step budget sees. It can be done: read only what has been made, or make it and charge for it. Either wants its own design.

## 8. What phase 5 would have to build for this

- The declarations (rule 4) and the objects behind them.
- Ways to read: a player's velocity, thrusters and piloting, a ship's pilot, the game mode.
- In the fork: refuse assignment to game objects (D6) and readable printing (D6). Positions need nothing in the fork (D4).
- `engine:script.observe_other_players` as a permission without a command.
- **A step charge for each read and each item of a list.** The step budget does not count what the game does for a script. The interpreter lets the game reach the step count when a method is called (read in its code, not tried); I did not find the same for an attribute read.

## 9. Found while looking, outside this review

- **A modified client can watch anywhere.** The server accepts the region a client asks to watch if the level exists and it is small enough (`engine/server/src/server.rs`, `SetInterest`); it does not ask whether it is near the player. Players in it are sent with their position, look direction and inventory. Read in the code, not tried. I found no decision that says this is intended; the map and free viewpoints need to watch far places, but perhaps not the players there.
- `/ship distance` is for everyone and changes a setting of the whole server (already open since phase 3).

## 10. Not checked

The table's "readable" and "needs a way" come from a survey of the code, of which I re-read only parts. Nothing was run inside the game. The probes used a stand-in with three players and positions; the real cost of a read is not measured. Linux was not tried.
