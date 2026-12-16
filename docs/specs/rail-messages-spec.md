# Rail messages and clock jumps (spec, 2026-12-15; **built the same day: section 11 says what, and where it differs from the text above it**)

Step 4 of `many-bodies-options.md`: a client is told a body's rail **once**, and works the place out from the world's clock, instead of being sent the place every tick. This
document says the two messages, what the server and the client must do with them, in what order to build them, and what it does not do. Labels: **[verified]** I ran it or read it
in the code today; **[belief]** I reason it from what I read; **[mine]** a choice of mine, for the owner to change.

## 1. Where it stands (what is known)

- **[verified]** The arithmetic is the client's already. `client` and `world_view` depend on `world_storage`, where `Rail`, `RailMemo` and `WorldData::put_ships_on_their_rails` are,
  and `engine/world_storage/tests/rail_on_a_client.rs` (929c4fc) shows a world rebuilt from nothing but the rails as `encode_rail` / `decode_rail` carry them puts a planet, its moon, a
  planet at 4.5e12 m, a body at 3e20 m and its moon where the server's world puts them, bit for bit, at nine times from tick 0 to 10^18; it fails for a client one tick late and for a
  rail one bit off. No client code calls `Rail` yet.
- **[verified]** A rail is 78 to 155 bytes as `encode_rail` writes it (five rails of the probe: 155, 78, 149, 120, 124). Placing a body costs 15 to 36 microseconds in release on the
  shared machine (22 to 36 with nothing remembered, 15 to 23 with `RailMemo`).
- **[verified]** The client has the clock: `Welcome::ticks_per_second` and `Welcome::world_clock`, and it adds one at each `TickCompleted` (`client_world.rs`, the arm of `TickCompleted`).
  The server's clock moves one a tick (`Server::step`: `advance_clock(1)`; `set_clock` only when a world is prepared). **Nothing makes it jump today**; a time warp does not exist.
- **[verified]** What a client is told of a planet today: `GridsSpawned` (once, with the generator and the extent), then `GridsChanged` carrying its `GridPose` in every tick in which
  the pose differs from the one the client has (`grid_replication.rs`). "A planet is known from anywhere in its level." The poses of the ten bodies of Cosmos change every tick.
- **[verified]** In a tick the server puts a planet at the clock of that tick **after** the bodies' step (`Server::step`: `advance_clock`, `apply_rails_before_the_step`, the step,
  `apply_rails`, then `send_updates`), so the pose that goes out in tick N is the rail's at the clock of tick N.

## 2. What it is for, and what it is not (read this before the rest)

**It removes**: the pose of every rail-driven planet in every tick's messages to every client, and the need for the server to place a body *for a client's sake*. **It does not remove**
the server placing its bodies (gravity, carrying, coasting and the lifecycle read their poses; that is the **engaged set**, step 3 proper, which this step makes possible and does not do),
nor the server's per-tick scan of the ships of a level that builds the replication's views (a linear pass, `ship_views`, which stays until the per-level index).
**Today the gain is small**: ten bodies, a few dozen bytes each **[belief]** (a pose's size is not measured: phase 6 measures it). It is built now because the engaged set, time warp
and the catalogue (`star-catalogue-spec.md`) cannot be built without it, and because the exactness question that made it risky is answered.

## 3. The principle

**The client ends every tick holding the same `GridPose` for a rail-driven body as it would have been sent.** It puts it into the same place (`ClientGrid::pose`), so nothing downstream
(drawing, the camera, the carrying of a player, the map, replay) changes or learns of rails. The server stays the authority: the rail is a message, a recording holds it, and a replay
works it out the same.

## 4. The messages (protocol 22 -> 23) [mine]

### `GridRails(Vec<GridRail>)`

```
GridRail { id: GridId, rail: Option<Rail>, pose: GridPose }
```

Sent in a tick after the `GridsSpawned` of the same ships (if they were told of in it) and before `TickCompleted`. For each ship named:

- `rail: Some(rail)` (as `encode_rail` writes it, behind a length; `Centre::Grid` inside it names the body it goes round): **from this tick on the client places the ship itself**, at the
  end of every tick, from the rail and the world clock (section 6). The server sends **no `GridsChanged` for it** while it is told like this. `pose` is the pose the server has for
  it at the end of this tick; the client **checks** its own against it (below), and for a ship whose rail has **no orbit** (a body that only turns) the position of `pose` is the one the
  client keeps (a spin does not move the body).
- `rail: None`: the ship is **posed by the server again**: the client stops placing it, takes `pose` now, and `GridsChanged` follow as before.

The check is the one `VoxelEdits::resulting_digest` is for the bricks: a client that has drifted (a wrong clock, a changed rule, a bug) learns it **the tick it happens**, loudly
(`ClientError::RailDisagrees(id)`), not by a planet that is a little off. It costs one pose, once, with each rail. **[belief]** this is worth its bytes; **[mine]** keep it.

Size: a rail (78 to 155 bytes) and a pose, once, against a pose in every tick: it is paid back in two or three ticks of a body that moves.

### `WorldClockSet { clock: u64 }`

"The time of the world at the end of this tick is `clock`" (whole ticks since the world was made, as `Welcome::world_clock`). Sent **as the first message of a tick** (after `PackageReplaced`
if there is one) **whenever the server's clock at the end of the tick is not the one it told plus one**: a time warp that jumps it, or one that runs it at a rate (it is sent every tick then,
nine bytes). The client keeps it and, at `TickCompleted`, **sets** its clock to it in place of adding one. A world that never warps never sends it.

The server's note of what it has told is global (the clock is the world's), not per client. A client that joins is told the clock in `Welcome`; **[verified]** that is
`world_tick() - 1` (`server.rs`, the welcome), which is the clock of the last tick completed **only while the clock moves one a tick**: with a warp it must be the clock *as told*
(the same note), which is a change of that line, and a test with a joiner during a warp.

## 5. The server

**Which ships are told by rail** (`told_by_rail(ship)`, **v1 [mine]**): in memory (not in a file), `rail` is `Some`, `terrain` is `Some` (a planet or a star of the generator
family: the bodies that are *known from anywhere in their level*), `centre_of_mass` is zero, it is no member of a coupling group (`group_of(id).len() == 1`; a group has one rail on its
anchor and its members are placed another way), and, if the rail goes round a ship (`Centre::Grid(parent)`), **that ship is told by rail to this client too** (recursively; the client
places parents first). Anything else stays posed by the server as today. **Why planets only**: a ship's rail changes when it is pushed (4c-5-4b remakes a pushed ship's rail every tick)
or hands over between spheres, and a rail that changes every tick is worse on the wire than a pose; a planet's rail changes when someone sets it (`set_grid_rail`) and that is rare. A
ship that coasts alone could be told by rail later, with the same messages, the day this measures as worth it.

**When it is sent**, per client, by the same comparison `grid_messages` already makes for poses: `KnownGrid` gains `rail: Option<Rail>` (what the client has), and a ship that `told_by_rail`
whose rail (or, with no orbit, whose position) differs from it is sent in `GridRails`; a ship that was told by rail and is not any more is sent with `rail: None`. A ship that is told by
rail never makes a `GridChange`. **[belief]** comparing rails costs eight number comparisons a ship a tick a client: not measured, and it is a linear pass as `ship_views` is (section 2).

**The clock**: `Server` keeps `clock_told: u64` (the clock at the end of the last tick, as clients were told) and sends `WorldClockSet` when `clock != clock_told + 1`.

## 6. The client

- `ClientGrid` gains `rail: Option<Rail>`; `ClientGrids` holds a `RailMemo` and the list of its railed ships.
- On `GridRails`: decode (a rail that does not decode, or names a ship the client does not know, or whose parent it does not know or is not railed, is a `ClientError`: the server's guarantee is
  checked, not trusted); set `rail`; place the ship now (below) and compare it with `pose`; if they differ, `RailDisagrees`. `None` clears it and sets the pose.
- On `TickCompleted`: the clock becomes the pending `WorldClockSet` value if there was one, else `+1`; then **every railed ship is placed, in order of id** (a parent has the lower id: the world
  makes bodies parents first, `game_shell::parents_first`), at `RailTime::of_tick(clock, ticks_per_second)`, by the same function the server calls (section 7), and its `pose` is replaced.
  A `ClientEvent::GridsChanged` goes out at `TickCompleted` if any ship was placed, so what draws from the pose re-poses it as it does now.
- A `GridsChanged` that names a railed ship is a protocol error (`ClientError::PosedARailedShip`): the server must not send one. **[mine]** loud, like the check.
- A ship that is despawned loses its rail; a ship whose parent is despawned while it stays is an error (the server never does it: section 5).
- **Cost, [belief]**: every railed ship of the level, every tick: 15 to 36 microseconds a body, so Cosmos's ten are 0.15 to 0.36 ms a tick, and a thousand bodies would be 15 to 36 ms, which
  is too much. So **v1 is eager** and a later step makes it **lazy** (a pose worked out when it is read and cached by the clock, or bodies placed only near the camera, with the exact place
  worked out for what is near and an `f64` offset for what is far: step 6 of `many-bodies-options.md`, which the owner has set aside). The messages do not change for it.

## 7. One function for both: placing a body from a rail

Today the placing is inside `WorldData::put_ships_on_their_rails_selected` (the lookups, the parent's pose, the centre of mass, the groups). The client needs the part that is arithmetic. **A
refactor, tests first**: extract `place_on_a_rail(rail, centre: ParentOrPoint, centre_of_mass, time, memory) -> RailPlacement { position, orientation, linear_velocity, angular_velocity }`
into `world_storage::rail`, which the server's loop calls for a ship that is alone, and the client calls with the pose of the parent it holds. The probe, `rail_memo.rs`,
`rail_push.rs` and the server's `a_ship_on_a_rail_is_put_where_the_rail_says...` and `a_ship_that_goes_round_another...` tests are what must pass **unmodified**.
(The client passes no velocity for the centre; it keeps none, and a place does not depend on it.)

## 8. Order of building, each with its tests first (phases; each ends with the checks and a commit)

1. **Lock the behaviour.** Nothing new: list the server tests above and run them. (The probe exists.)
2. **Extract `place_on_a_rail`** (section 7). Existing tests pass unmodified; mutants: drop the centre of mass, the parent's pose, the time.
3. **The protocol**: `GridRails`, `WorldClockSet`, version 23; round trips; a golden test of the bytes; hostile bytes (a rail that does not decode, a length past the buffer, a count past
   the message); replay files carry the version.
4. **The client**: the arms, placing at `TickCompleted`, the check, the errors above. Unit tests with hand-made messages: a planet; a moon (parent first); a spin-only body; `rail: None`;
   a despawn; a `GridsChanged` for a railed ship; a clock set; **mutants**: place one tick late, place in the order of id reversed, skip the check.
5. **The server**: `told_by_rail`, `KnownGrid::rail`, `GridRails`, no `GridChange` for a railed ship, `clock_told` and `WorldClockSet`, the welcome's clock. A server setting
   (`rails_to_clients`, on by default) keeps the old way as an **oracle**.
6. **The cross-check** (end to end, `end_to_end_tests`): the same world run with the setting on and off for 1,000 ticks, with a joiner at tick 300, a rail set at tick 500 and a clock set at
   tick 700: **the client's poses are equal at every tick** (this is the proof that the principle of section 3 holds); a recording of the run replays to the same poses
   (`replay_equals_live`); the bytes sent a tick for Cosmos before and after (**measured**, which also gives the pose's size); the client's cost of placing, measured.
7. **Docs and the build log**, and the protocol history.

## 9. Not done by this, and what I do not know

- **Time warp itself** (a command, what carried things do when the clock jumps by a year: the server moves what a planet carries by its displacement, so a jump of a year would throw a
  player across the system; that is a design of its own). Only the message that would be needed exists here.
- **The engaged set** (step 3 proper) and the **per-level index**: this step is what they wait for; neither is in it.
- **[unknown]** Whether anything on the client reads a pose *during* a tick between messages and expects the old one (the drawing reads after the tick; the carrying of the player is the
  server's). Phase 6's equality at every tick is what tests it; reading `session.rs` and `windowed.rs` for readers of `ClientGrid::pose` is the first thing of phase 4.
- **[unknown]** The cost of comparing rails per ship per client per tick on the server (section 5): measured in phase 6.
- **[unknown]** A planet that has a rail and is **not** put where it says (a rail just set: `set_grid_rail` takes the level's stamp away so the next wake puts it). The server's pose at
  the end of that tick is what `GridRail::pose` carries, so the check holds; the test is a rail set in a tick with a client watching (phase 6).
- **[unknown]** `GridRails` for a ship that is *far* (told of as `Far`, with no bricks): planets are never far (they have terrain), so v1 does not meet it.

## 10. Questions for the owner

1. **Planets (ships with terrain) only in v1, or also ships that are alone on a rail?** [mine: planets only, for the reason in section 5.]
2. **Keep the check pose in `GridRail`?** About 70 bytes **[belief]**, once a rail; it turns a silent drift into an error at the tick it happens. [mine: keep.]
3. **Eager placing on the client first, lazy later?** [mine: yes; Cosmos has ten bodies.]
4. **A time warp command**: wanted, and when? This spec builds the message and no command.

## 11. Built (2026-12-15), measured, and where it differs from the text above

Commits on `graphics-world-painting`: the probe (929c4fc), this spec (7186065), `place_on_a_rail` (86f4b19), the protocol and the client (d1a59a8, 7a2f2f0 for the golden pins), and the server with the end-to-end proof, the docs and the fix of a flaky worker test (7389816). Protocol 23.

**Measured (verified, release, on the shared machine).**
- **The proof of section 3** (`engine/end_to_end_tests/tests/rails_to_clients.rs`): a real server and real clients run the same scripted world twice, sending every place and telling the rails. The script has a planet and a moon on rails, a player that joins at tick 300, a rail set at 500, a clock that jumps by 123,456 at 700 and the moon taken off its rail at 900. **The views of both players are equal after every tick of 1,000**, and a replay of the recording rebuilds every view. Four mutants (the client a clock late, the client ignoring the clock the server sets, a changed rail not told, the server never sending the clock) are killed by it.
- **Bytes**: one client, 1,000 ticks, two bodies: **154,090 bytes sending every place, 15,533 telling the rails** (138,557 fewer; about 10 times). With ten bodies of Cosmos the saving is about five times that, by the same arithmetic **[belief; not measured with Cosmos]**.
- **The client's cost**: not measured on the client; the probe's 15 to 36 microseconds a body (section 1) is what it pays at the end of each tick, eagerly.

**Where it differs from the text above.**
1. **`GridRail::rail` is bytes** (`encode_rail`), not a `Rail`: `protocol` cannot depend on `world_storage`, which depends on it. The client decodes (`BadRail` if it cannot). At most `MAXIMUM_RAIL_LENGTH` (4,096) bytes; a longer rail is not told (the ship is posed as before).
2. **A level whose rails were not put this tick is not told by rail** (`ServerWorld::rails_of_a_level_are_placed`, from the stamps). Section 5's list lacked it: a client watching a level with nothing in it would have worked out a place the server never put, and failed its own check. Such a ship is posed as before (and its place is as stale as it always was there).
3. **The welcome's clock is `clock_told`**, as section 4 says, but section 4's claim that `world_tick() - 1` is wrong during a warp is **too strong**: when the clock jumps, `WorldClockSet` is sent in the same tick and reconciles a client either way. A mutant that puts the old formula back survives. `clock_told` is kept because it is the one number clients are told and is easier to reason about.
4. **`ServerConfig::rails_to_clients`** (default on) is the oracle's switch; off, the server sends places as before. **`server::test_support::jump_the_clock`** is the only way to move the clock beyond a tick today (a time warp will use the same `advance_clock`).
5. **The client checks the order twice** (when a rail is told, and at the end of each tick): either alone gives the same refusal in the tests, so a mutant of one survives; both together are killed.
6. **The golden recordings** (the standard session, the three games') moved only by the protocol version in the welcome; for each, with the version set back to 22 the old pins passed.

**Not verified**: Linux/WSL, the graphics tests, any window; the client's drawing and carrying code was not read for readers of a pose between messages (the end-to-end views are equal at every tick, which is the evidence that nothing sees a difference).

**Left for what comes next**: time warp (the message exists; the command and what a planet carries when the clock jumps do not), the engaged set, the per-level index, lazy placing on the client for thousands of bodies.
