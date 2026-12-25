# Players and ships: what was decided

Entities on the wire, who a player is, players as entities, ships a player can make and fly, and players aboard them. Specs: `entities-spec.md`, `moving-grids-spec.md`. Moved from `design-decisions.md`, which keeps what holds for every game; the stories behind these entries are in `history/decision-diary.md`. Status key as in `design-decisions.md`.

## Decided (structures such as airships)
- Structures such as airships (owner, 2026-10-18 to 22; the goals are in `future-goals.md`, goal 2; built as Phase 32; the full text is in the diary):
  - Gravity aboard is the world's gravity, in the grid's local axes (a player on a ship rolled on its side falls toward the world's down). Ships rotate
    fully. There is no hard limit on the size of a ship: limits are budgets (work per tick, as for every rule), not caps.
  - **Docking merges**: two ships that dock become one rigid body and one grid, and anything passes the join (crew, items, fire, light, the rules of any blocks
    that touch). Blocks flush with the ports are welded and the ships cannot undock until the player breaks them. The yellow face of a dev docking port
    docks with another's: snap within 10 degrees and 0.3 metres, any roll in quarter turns; the pull is on the centre of mass with the torque of the lever
    and **does not scale with mass**. The dev port is creative only. Face properties (`engine:docking_face`, `engine:front_face`, `engine:axis_face`) are
    engine-reserved block properties of the kind `face` (written as a word or a code); the colour of a face is not a property but the definition's `face_colors` (2026-11-07). Merging is `ServerWorld::merge_grids`, undocking `split_grid`.
  - **The dev command seat and the dev rocket engine** (owner, 2026-11-04; `voxunami_cave:dev_command_seat` and `dev_rocket_engine`, creative only, like the dev docking port): the first way to fly a ship with the keys of a
    space game. `/ship sit` or `U` sits a player in the seat they look at (within 6 voxels, aboard the ship); W S pitch, A D yaw, Q E roll, shift raises the throttle and control lowers it (half the whole a second). The seat gives
    **a large torque, about a radian a second a second about any axis whatever the ship weighs** (so it works from an estimate of the ship's inertia), up to a turn of a radian a second; an axis with no key down is braked to a stop,
    exactly, so that a ship can go on a rail. *Mine:* the braking and the rate cap are mine (the owner asked for torque on the keys); without them the ship tumbles on. Every engine of the ship pushes it with 200 kN at full
    throttle, opposite its exhaust and from its own voxel (so an engine off the middle also turns the ship), with no fuel and no gimbal. The engines work only while someone sits; getting up cuts the throttle. A pilot is in the
    record of pilots (the hover controls of `/ship pilot` and the seat keep out of each other's way). The readout of the flight (throttle, turn, distance and speed against the planet that pulls most, the orbit) is a message
    to the seated player, drawn as lines of the HUD. Not done: a seat that moves the player into it, a dedicated key for the throttle to full and to nothing, an altitude over the ground (the server does not know a planet's
    surface radius), any gimbal.
  - A ship is saved while in flight, as a grid in a file of its own, portable to another world. A player whose ship file cannot be found is asked: world
    spawn, midair, or the title screen.
  - **Units are metric**: a voxel is a metre; kilograms, newtons, newton metres, seconds. Until materials have densities every block that is not air weighs
    1,000 kg a cubic metre (`engine:density`). Gravity in the overworld is 5 m/s^2 (owner, 2026-10-22).
  - **Every block has an orientation**, saved the same way for all blocks (channel `base_blocks:block_orientation`, 0 to 23, the order of
    `LatticeRotation::all()` pinned as a file format), so turning is composing numbers with no knowledge of the block, and a plugin that is not loaded is
    turned too. `BlockTable` is indexed by block, state and orientation and de-duplicates shapes. A block with a front face is turned to face the player, one
    with an axis lies along the face it was put against; the client says which face it clicked (`SetBlock.against`) and the server works out the turn.
  - A rule with chance keyed by grid does not go on bit for bit across a merge or a split, only in distribution (owner).
  - Added by the owner 2026-10-20 (`future-goals.md`, "Ship goals"): huge ships pull; ships are drawn with levels of detail far away; fluids may flow
    inside a moving grid and cross a ship's edge; a ship may vanish with its pilot's logout (a server setting); the simulation distance for ships is a
    server setting; felt acceleration and fossilization are future options. Unpiloted ships stay simulated; every part of a split and every merge gets a
    new id; a logged-out passenger returns aboard; a blocked arrival asks the pilot.
  - Order of work: moving grids (Phase 32) come before the native and WASM loaders (Phase 33), because the loader ABI encodes the coordinate model.

## Decided (entities on the wire; built in Phase 27c)
- **Protocol versions.** (Revised in Phase 28.) A version is bumped whenever a message changes, and a program reads only its own version: no
  recording has been made and nothing is released, so nothing older is kept readable (the `OLDEST_READABLE_PROTOCOL_VERSION` constant, the
  old `Players` message and the session's fallback for it are gone). Once there is a release, keeping recordings watchable becomes a decision
  to take again. The version is in the `Welcome`, so changing it changes the stream hashes of the golden sessions and the pinned recording.
- Entities are replicated by interest: those whose grid is the root grid of the watched level and whose brick is in the watched region.
  The server sends the difference from what each client was last told (despawns, spawns, changes, in that order, in order of id), only the
  components a kind marks replicated, and a client store (`ClientEntities`) is built from the stream alone, so a replay shows the same
  entities.

## Decided (what a player is called; scripting-spec.md phase 1, 2026-11-24)
- **A nickname is a label, never an identity.** A player asks to be called something in the hello; the server makes of it a nickname of one to 32 of `A-Z a-z 0-9 _` (anything else becomes `_`, nothing at all becomes `player`), unique among the players there at the time (compared without regard to case; a second `Alex` is `Alex_2`), and says which in the welcome. A nickname is never used to decide what anyone may do, and no file keeps one: a player is their key. The characters are limited so that a nickname pasted into a command by a command block or a script cannot hold a space, a brace or a quote that changes what the command means (`permissions-survey.md`). A client that asks for nothing is `player` (the game's `--nickname NAME` sets it).
- **Chat is a protocol message each way** (`Chat`), not a command: the line a player sends is chat unless its first character is `/`, `.` or `>` (the client decides; the server reads no sigil). Limits are in ticks. `scripting-spec.md` section 5.

## Decided (who a player is; built in Phase 27e, the owner's decision after review of 27d)
- **A keypair per install, no accounts.** The player is an Ed25519 public key, made once and kept in a file in the game's data folder (`--identity
  FILE` chooses another; the file is 32 secret bytes, never overwritten if it is not). There are no names, passwords or servers that know players.
  A client proves it holds the private key: `Hello` carries the key, the server answers `Challenge` (32 bytes), the client sends `Prove` (a
  signature of a text that names the game, the challenge and the key, so a proof is good for one login to one game). A key can play once at a
  time. Nothing on the wire is encrypted: this is proof of who, not secrecy. Moving to another machine is copying the file.
- **Challenges are random in real servers and counted where the only client is in the same process** (tests, the single-player host used by
  tests and headless runs), so recorded sessions are byte-identical. A server anyone can reach over a network must never count them.
- **A join takes two server ticks** (challenge, then welcome). A recording starts with the challenge, then the welcome; players of a replay
  prove nothing to anyone and use a throwaway identity. The golden sessions were repinned once for it; the cause was checked, not assumed (the
  old code with an idle tick before each join, against the new stream with the challenge removed and the version set back to 3, gives the same
  hashes in all three games).

## Decided (a body put inside terrain is moved out of it; found in Phase 27f by a flaky test)
- **`CharacterBody::new` and `teleport` clear the body at the next `update_terrain`**: if its box (a hair smaller than the body, 0.02 each
  way) reaches into terrain, as the collision source says voxel by voxel, it is moved the *shortest* way out: up, down, or sideways along an
  axis, in steps of an eighth of a voxel up to 64 voxels, up first at equal distance. Not "straight up": that launches a player through a roof
  or over a wall. If there is no room within 64 it stays where it was put. A voxel the world does not have counts as solid.
- **Why it is explicit**: the physics alone did not resolve it. Rapier's depenetration pushed a body some way sideways and left it inside
  blocks, and the brick colliders omit boxes buried in solid terrain, so a body deep in the ground touched nothing and fell through it.
- **The colliders of a brick are made from the voxels of the bricks beside it too** (found 2026-11-16): a box is left out where nothing open touches it, and reaches a little into a brick that is solid across the seam, and both are found by looking at the voxels just across the face of the brick. So a changed voxel on a face of its brick changes the colliders of the brick across that face as well, and both are made again (`physics::bricks_whose_colliders_read`, used by the walkers' bodies and by the plugin that moves ships). A brick that is solid with solid all round it has no collider at all, so a dig to its face that remade only the brick dug left a floor with nothing in it: a walker sank 3 voxels into the rock below a shaft 8 deep, and a ship over such a shaft did not come to rest on it.
- A body that is not inside anything is never moved (teleporting to where it already stands changes nothing, to the bit).
- Cost: only on placement, and only when inside terrain; a failed search is about a millisecond plus the generation of the bricks it looks at,
  which is why the limit is two bricks and not more.

## Decided (a planet pulls as a ball inside its solid core; found 2026-12-08 as a server that never finished a tick; built 2026-12-09; the choice is mine, the owner's to overrule)
- **Inside its solid core a planet pulls a body as a ball of even weight does: `G M r / R^3` toward its middle**, a straight line from nothing at the middle to the point's pull at the edge of the core; past the edge the pull is the point's, **to the bit** (the
  two are the same at the edge, so nothing at or above the surface moves; `games/voxunami_cave/tests/ship_at_the_planet_centre.rs` compares them for three axes and six distances). The core is what the planet's generator says is ground all through (`TerrainGenerator::solid_core`:
  63,156 voxels for the home planet, whose surface is 560 or so past it), the middle is the planet's centre of mass, and a ship (no core) is a point as it was. `voxel_space::MassPull::core_radius`, found by `ServerWorld::solid_core_radius_of`.
- **Why:** the pull was a point's with a softening of one voxel all the way in, so it grew without end toward the middle: 2.9 million voxels a second a second at 117 voxels from it (the surface's is 10; ran). A ship made there (30 by 1 by 30 of stone, at (14, 116, 14), near where
  the old spawn was, (16, 110, 16)) went 102,000 voxels a second after one tick, and the ground it needs is the tube it goes through in the next two ticks: 49,782 bricks in that tick, each real terrain (the inside of the planet is sheets of caves, so hardly a brick is all one block), about 4 ms to make each (0.3 of it the brick and 4 the colliders from it, a look at the voxels of a brick whose kind is not known; the split inside the colliders was not measured; ran, release), minutes for the tick and more bricks in the next as the ship went faster (280,000 voxels a second at the middle; calculated), 6 GB of memory. It was not the blocks that break (it happened with them off) nor being inside rock (a ship 40 voxels under the surface is said to be fine; not run here).
  The speed that a body falls to inside a ball is about that of a circle at its surface (800 voxels a second here; calculated), not 280,000.
- **After (ran):** the same ship, 60 ticks: its speed 7.5 voxels a second at the worst (believed to be the rock round it, that it was made inside of, pushing it out: gravity's share is 0.04), ticks of 1 to 11 ms, a brick of ground made at the most in a tick.
- **Not changed, and left to the owner:** *the ground a fast ship needs is not bounded by anything but its speed.* It was first measured (ran, after this change) as a ship in the middle of the planet given a speed along an axis (`set_grid_velocity`): 0.36 s at 1,000 voxels a second, 3.1 s at 3,000 and 8.1 s at 10,000 "in the first tick after". **Those were the second tick; the first costs 1.1, 8.9 and 20.3 s, and where it goes was measured on 2026-12-09: the next section.** Nothing now makes a body go so fast inside the planet, but a ship that comes down on it does (the same cost, ran).
- *Mine, the owner's to overrule:* a ball and not a larger softening (a softening that stops the pull from growing at the middle also weakens it at the surface); the core of the generator and not the whole radius (so that nothing a body stands on or flies over changes by a bit); the planet's centre of mass for the middle (it is within a voxel
  of the generator's own, the hills being the only asymmetry); the same rule for every body that has a core, and none has but a planet today. *Not run:* Linux (the arithmetic is products, quotients, `sqrt`, `max`; the new tests compare only to the same formula and to bits that this change leaves alone).

## Open, measured, nothing changed (what the ground a fast ship needs costs and what could be done; run 2026-12-09 on `75616c6`; the choice is the owner's)
- **What is true (ran; the tables, the method and the raw numbers are in `ship-terrain-cost.md`, "Measured, not changed").** A free ship that is given a speed in solid ground, or comes down on it, has colliders made for every brick it could reach in two ticks, at **about 5.6 ms a brick to make and 2.7 ms to drop** (the tick after, when it has stopped), and there are **about 0.28 bricks for each voxel a second of speed** (900 and more besides). So the cost is **linear in the speed and nothing bounds it**: 0.4 s at 600 voxels a second, 1.6 s at 1,000, 12 s at 3,000, 29 s at 10,000, for the tick the speed is given in and the one after; the server, and everyone on it, waits. A ship that comes down from space pays the same in the two ticks before it touches and the one after (a slab at 10,000: 7.7, 8.4 and 8.3 s). **Where it goes:** not the planning of the tube, not the generator, not Rapier's solver (together under 8 percent at 10,000), but parry's `set_voxel` called for each of the 28,500 voxels that change in a brick (77 percent of making a brick, 91 percent of dropping one). The figures in the section before this one were the second tick (the drop), and its counter read 0 because that tick makes none.
- **The options** (each: what it does, what it cost, what it does to the ground-and-ship tests, **ran** or **believed**; the tests are the 55 Cave programs with ships near the ground, 494 tests, which all pass with nothing changed):
  1. **Leave it.** Fine under about 600 voxels a second (a few tenths of a second at a contact); 12 s at 3,000. Rockets reach 2,300 voxels a second powered and 6,000 coasting (`ship-terrain-cost.md`); a rocket coming down on a planet is the case. *Believed, from the blocks-break rule on `graphics-world-painting` (its decision file, not run here):* where a ship punches through the ground, the ground behind the first contact is needed too, which the ships here (they stop) do not show.
  2. **Take the bulk insert** (`edde8fc`, the owner's parry fork, `[patch.crates-io]`, on `graphics-world-painting`, not on `main`). *Ran* in a scratch copy: every brick made and dropped and every lowest height the same as without, **3.1 to 4.1 times less in the first tick and 6 to 7.5 in the next** (10,000: 20.3 and 9.2 s to 5.3 and 1.4 s; 3,000: 8.9 and 3.2 to 2.2 and 0.5). Still seconds above 1,500 voxels a second. What is left at 10,000: reading each voxel's collision through `collision_at` 51 percent (0.82 ms a brick), the chunk insert 27 percent (0.43 ms), generating 19 percent; the drop is 0.40 ms a brick. **Needs the owner:** a git dependency (taken on that branch on 2026-12-08) and a merge of a branch that holds more than this. The 494 tests were not run on it.
  3. **Read a brick's collision in bulk** (its block ids once, mapped by the table, not 32,768 calls of `collision_at`, 25 to 31 ns each). Takes the 51 percent left after 2. *Believed* several times cheaper, not run; no wire, format or dependency change, and the colliders must come out the same (a test of the new reader against the call by voxel on a sample of bricks).
  4. **Make the colliders on the threads that generate the bricks** and put them in on the tick thread (item 5 of `terrain-collider-options.md`; a collider is a pure function of the voxels, so no result changes). *Believed* to spread the reads over the cores (12 here; the generating of 3,323 bricks takes 1.0 s on them); not run. **With 2, 3 and 4 and the drops spread (5), a brick costs about 0.5 ms on the tick thread and 0.4 to drop (calculated): a tick is still over 50 ms from about 1,000 voxels a second (0.1 s at 1,000, 0.7 s at 3,000, 1.7 s at 10,000).** Above that only a count of bricks a tick, or fewer needed bricks (option 8), brings it down.
  5. **Drop colliders at a count a tick** (64: 26 ms with 2, 170 ms without). The drop is 30 percent of the whole cost (8.8 of 29 s at 10,000), 20 percent with 2. A collider kept longer is the real ground, so *believed* to change nothing a ship meets; not run (the golden sessions are the check). It costs the memory of the colliders held for some ticks.
  6. **A count of needed bricks a tick, nearest first** (as `SETTLING_TERRAIN_BRICKS_PER_TICK` is for a ship being made). *Ran* as a throwaway prototype (rings of 32 voxels, at most N made in a tick on a planet's ground): **a count of 8 keeps a tick under 0.15 s and lets a ship through the planet** (at 10,000 a slab went 983 voxels below the ground of its column and a cube 49; at 3,000 a slab 107 and a cube 11; `fast_ships.rs` fails a ship below -40), **a count of 64 did not, in these runs, and still takes 0.3 s a tick** (80 ms with 2, calculated). **All 494 tests pass with either**: the existing tests stop at 600 voxels a second and cannot tell them apart, so a count needs first a test of this shape (a thin slab at 10,000 voxels a second, how deep it goes). It also changes where a ship in rock ends (319 voxels and not 130 at 10,000). A count that *holds the ship* (a fixed body, as a ship being made is) until its needed ground is made would not let it through and would freeze it for 3,330 / N ticks (52 at 64: 2.6 s): a rule of play, the owner's.
  7. **One tick of margin ahead and not two** (`TERRAIN_NEEDED_SECONDS` 0.1 to 0.05; `needed_reach` says why two). *Ran:* 1.5 to 2.2 times less (10,000: 10.5 and 4.2 s); no ship went lower or stopped elsewhere beyond a voxel (the slab at 3,000: 0.9 and not 1.9). **493 of 494 pass**; `group_on_the_ground::the_ground_that_a_group_holds_grows_with_the_speed_it_closes_on_it` pins the size of the needed set ("10 bricks at 50 and at 400 voxels a second"). A golden session with a hit at speed would move by a voxel and be re-pinned: the owner's to weigh against what the second tick was for.
  8. **Stop the tube at the first thing the ship hits** (*calculated, not run; mine*): make the needed bricks nearest first, as in 6, and stop where a cast of the ship's shape along its way against the colliders made so far finds a touch, since nothing beyond it can be reached in the tick. A ship in rock needs then only the cube (900 bricks, not 3,330 at 10,000); one coming down, the bricks to its first contact. It changes no result if it is right, and the cast is parry's, as `first_touch.rs` uses it (the same on Windows and Linux); it is new logic with its own tests.
  9. **The bigger ones in `terrain-collider-options.md`** (ships on rails above some height, coarse colliders for fast flight, the ground from the generator's field) are about speed and not the cost of a brick; this section gives the cost they would save: 8.3 ms a brick, 1.7 with 2.
- **What I would do** (*mine, the owner's to overrule; fairly sure of the order, less of the sizes marked believed*): **2 first**, since it is built, ran with the same results and is the largest single step for no change in what a ship does; then 3 and 4 (no format change, and the colliders are tested against the old way), and 5 if the drop is still the long tick. **Not 6 as the bound**: it passes every test and goes through the planet. If a count is wanted at all, the safe forms are 8 (which makes a count unnecessary for a ship that stops) or 6 with the ship held, and the thin-slab test written first. 7 is a free 1.5 to 2 times at the price of one pin, if the owner wants it. Leave 1 for ships under about 600 voxels a second.
- *Not run:* Linux (6 and 7 change counts, not floating-point work); a window; more than one ship at once (the cost is a count of bricks for each ship with a tube, believed to add); the 494 tests on 2. A planet on a rail is covered: `ground_cost_on_a_planet_on_a_rail.rs` (the count of bricks does not depend on the planet's speed) passes in every setting above.

## Decided (a walker that a wall stops climbs the step the controller declined; found 2026-11-02)
- **A character that walked exactly along an axis into the foot of a stair (yaw 0.0, the default look direction) stopped at it.** The cause is in Rapier's own
  stepping, not in the f64 interface or the nudge: it casts the body up along the face of the step, a graze at exactly the distance a hit counts at, and
  whether that hits is the sign of a 1e-14 rounding in the contact's normal (measured, and the mechanism is in `docs/history/joint-probe.md`).
- **Rapier's stepping is still tried first, and `CharacterBody::step_up` is the second try**, for a grounded walker that a wall has stopped (less than half of
  its push into the wall got through): raise the body by the step height, go on by the move, let it down, each by the controller's ordinary move with its
  stepping off (those mind a graze no more than a slide along a wall does). It takes the step only if the body could be raised by all of it, has the room on the
  step that Rapier's stepping asks for (half the radius and the skin), and comes down onto a floor not steeper than the controller climbs (50 degrees).
- **Why a second try and not a replacement**: where Rapier's stepping climbs, nothing changed, to the bit (the pinned hashes of the scripted run and of
  both ship runs are the ones from before); a replacement would have moved all of them with nothing to say which of the moves was a fix.
- **Kept as the controller has it**: a step with less room above than a step and a skin (0.61) is not climbed, even if the body would fit after the step.
- Tests: `a_character_walking_exactly_along_any_axis_into_a_stair_climbs_it_from_wherever_it_starts` (four directions, four places each),
  `..._is_stopped_by_what_it_may_not_climb` (a block, a wall, a ledge with no room on it, a stair under a low ceiling) and, in `foreign.rs`, a steep slope.

## Decided (players are entities; built in Phase 27f)
- **A player is an entity** of kind `player_presence:player`, with the key (server only), the connection number and the look angles (told to
  clients) and `engine:hidden`. Its pose is the player's pose; its level is the root grid. A player who leaves is hidden, not removed: it is
  in the save, and its key finds it again (the player resumes where they were, and is told their level). Another key never takes it over.
- **`engine:hidden`** is an engine component: replication skips a hidden entity (and despawns it for those who knew it); the world keeps it.
- **Clients know the players they can see**, by the entity replication, not everyone: players in another level, or beyond the watched region,
  are not known. `PoseBook` and the `Players` broadcast are gone (the message itself was deleted in Phase 28).
- **A client is always told of the ship its own body is aboard** (2026-11-08), wherever its watched region is and before the budget of ship bricks: a client places its own
  body, and so its camera, by the ship, and the box it watches follows its camera, so a client that lost the ship it rides could never get it back (the owner's hour at full
  throttle: the box is asked for when the camera's brick changes and answered a tick later, and at 6 bricks a tick the ship was out of it). The game names each client's body
  with `ServerWorld::set_client_focus` (`player_presence` does, for players); the engine reads the ship from that entity's pose.
- The look angles are kept as reported (a component) beside the orientation quaternion, so that nothing recovers angles from a quaternion.
  The calls that read or move players take the world (`Presence`), a game holds it as it held the book.

## Decided (ships a player can make and fly; built in Phase 32h; the choices are mine unless marked, the owner's to overrule)

- **Ships come from `/ship`, Cave's command, on an engine that only knows how to detach blocks into a grid** (owner, 2026-10-20: approved). The engine
  gained two small questions and no rule: `ServerWorld::generated_voxel` (what the terrain generator made at a voxel, whatever was built there) and
  `Presence::view_in_the_world` (a player's eyes and the turn of their view, in the world).
- **A ship is made of what was built, not of the ground it stands on:** `/ship create` takes the blocks that differ from the generator's, joined
  through faces to the one the player looks at (up to 4096); `all` takes every solid block, which is the first text and is nearly always too many,
  since a boat built on a beach is joined to the planet.
- **A command is about the ship you are aboard, else the nearest within 48 voxels** of the box of its bricks.
- **A ship has colliders for the terrain close to it, not for the bricks around it:** within 8 voxels of the bounds of its own colliders and five ticks of its speed, and
  they are let go 16 voxels farther out. A brick of natural terrain costs 10 to 25 ms to generate and make colliders of on the thread of the tick, and a ship of a few
  blocks occupies a whole brick, so the bricks around its bricks were 16 to 64 of them at a time and stopped the game for a quarter of a second as it came to the
  ground (found by the owner playing, 2026-10-21). A walking player is the same: terrain within 8 voxels of the character and a quarter of a second of its speed, let go
  16 voxels farther out, where it had the 27 bricks around its brick (a hitch of 100 to 125 ms at each new brick edge).
- **A brick of air is not asked for** (owner's report, 2026-11-20: a rocket at full throttle for 24 hours, 420 km/s, ticks of 9 to 20 seconds): a ship is given no colliders for a cube that the one generator that makes all of it says is air all through (`TerrainGenerator::is_air`, which is as much a part of the generator as its bricks: a generator that says air of a cube with ground in it lets a ship through the ground) and that has no stored brick in it, whatever its speed; for a ship in empty space that is nothing, so the server's tick is the same at 420 km/s as at rest (1.5 ms against 0.4). The stored bricks (built or dug) are kept from the bricks that changed in each tick and checked against the grid's count every tick, and a mistake there is a ship through what was built, so it is made again from the grid if the two disagree (tested with a floor built in empty space). A generator that does not say (the default) is asked for everything as before.
- **A ship's collision with thin ground is kept by solver steps, not by Rapier's continuous collision detection (planned as 32j; measured 2026-10-21):** a ship's whole cubes are
  one `Voxels` collider, which Rapier's CCD leaves out, so the flags do nothing. `BodyWorld::step` will use more solver steps for the tick when a body is fast (3 below about
  48 voxels a second, 24 at most), which leaves every slower scene bit for bit as it was. A floor of one voxel is gone through from about 96 voxels a second today.
- **Work a tick may do is limited by a count of work, never by time (planned as 32k):** a budget in milliseconds would make the simulation depend on the machine, against the hard
  rule on wall-clock time. What a ship needs this tick (the terrain it can reach) is never limited; what it will need soon is made nearest first, a few a tick, and the same budget
  serves the connectivity check of splitting (32l).
- **A pilot flies by force, in the physics the ship already has:** the keys never move the ship's pose. Each tick before the ships move, a force holds the
  ship up against gravity, speeds it up toward the keys, and takes a part of its speed away, so the ship's mass, its collisions and the
  other ships' pull all still apply, and a recording of the stream is a recording of a flight. The way the keys point is taken from the pilot's
  request of this tick, not from the record of their view, which is a tick behind (found: the first W of a pilot who had just looked level went up).
  The numbers (24 a second a second, doubled by control; drag 1.0 a second) are a first guess for the owner's feel.
- **Turning is the physics's:** no key turns a ship yet; a force off its middle does. The controls are for the command chair (Phase 35).

## Decided (players aboard ships; built in Phase 32g; the choices are mine unless marked, the owner's to overrule)

- **A player's record is the truth about which frame they are in and where; the body is made to agree with it.** A player is an entity whose
  `grid` is a level's root grid or a ship (owner, 2026-10-18: "a character's pose is `(frame, local)`"). Everything that asks where a player is
  (`Presence::pose_of`, `players`, `level_of`) answers in the world, so a rule never has to know about frames; what moves players uses
  `local_pose_of` and `set_pose_in`. Taking a ship away (`remove_grid`) puts what was aboard in the level, in the same call.
- **Aboard is simulated in the ship's own coordinates, with the world's gravity turned into them** (owner, 2026-10-18/20): exact carry, no
  fictitious forces. The body's box and controller stand in whatever up the field gives; the way a character faces is carried along as up turns
  (parallel transport by the shortest turn), so a ship that yaws turns the player's view with it and a ship that pitches or rolls does not tip it.
- **Boarding and leaving are geometric rules looked at once a tick, not counted** (changed from the 3-tick hysteresis of the first text; the owner's
  to overrule): aboard when on the ground with a block of a ship a tenth below the feet; left when in the air with nothing of the ship under
  along gravity within the ship's box, or the body's middle a voxel outside it. The two conditions cannot hold together, so nothing flaps.
  Boarding takes away the part of the speed relative to the ship that points away from it: a body that stands on something is not moving off it
  (a walker that a falling ship has lifted onto itself was thrown ten voxels up at the speed the ship had, before this was added).
- **A body that has stepped off a ship is stepped against that ship until it stands on something** (owner's report 2026-11-05; supersedes "air control measured from the world"
  in `specs/moving-grids-spec.md`, "Momentum on leaving"): the keys' walk and the air's braking are on the character's speed *against the speed of the place of the ship it left*
  (the place is kept in the ship's coordinates, so a ship that turns gives the right speed there), and the fastest it falls is against it too. It is forgotten when the body is
  grounded, flies, boards a ship, is put somewhere (`/tp`, another level), or the ship is gone or in another level. *Mine:* a ship that is gone is no reference (the body is
  then braked by the air as every body was), and the reference is not forgotten by distance. Nothing changes for a body that never left a ship (the step is the same to the bit:
  `engine/physics/tests/against.rs`).
- **The speed of a body in a level is against the planet that carries it; a ship's is the world's** (found by reading 2026-11-05, measured and fixed 2026-11-07): inside the sphere of a
  planet on a rail (`ServerWorld::influence_radius`) the world moves the player's record, and the body with it (`agree_with`), by the planet's displacement every tick, and the body goes
  on from there at its own speed, so that speed is *against the planet*; where no planet carries the body it is the world's. A ship's `linear_velocity` is always the world's (the plugin
  writes the planet's speed added to what the ship has in the planet's frame). So a speed that passes between a body and a ship is made against the carrier, or the world's, by the speed
  of the planet that carries the place (`ServerWorld::carrier_of_entity` says which carried the player; Cave keeps it in the body): **boarding** takes the body's speed plus the carrier's
  less the ship's, **leaving** takes the planet that will carry the place (found as the next tick's `apply_rails` will, `planet_carrying(.., None)`: the body was not carried while aboard)
  off the world's speed, and the speed a body is **stepped against** is that of the place of the ship less the carrier's. Without it a body had the planet's speed twice and went at the
  planet's speed past the ship it had left (6.28 voxels a tick beside a planet at 125.7 metres a second; a walker who landed on a held deck was off it in five ticks). Where no planet is on a
  rail nothing is changed. **A body that goes out of a sphere, into one, or from one into another's keeps the speed it had in the world** (2026-11-07; before, a kink of the planet's
  own step, 6.26 voxels, in its path at the edge): at the end of its step in a level the body asks the world which planet will carry it in the next tick (`planet_carrying`, with
  the planet that carries it now keeping it a quarter farther out, which is how `apply_rails` will find it, so the next tick agrees) and its speed is changed by the old carrier's less
  the new one's (`CharacterBody::change_velocity`). *Mine:* a body that stands on something or flies is not changed (the ground and the keys ask for its speed), and one that was
  *put* since its last step (it came in, `/tp`, a ship taken from under it, another level: `PlayerBody::put`) is not either, because it is at rest against whatever carries the place and
  what the world said carried it was for where it was before. The flier's gate is tested (`a_walker_who_flies_into_the_sphere...hovers_against_it_from_then_on`: without the gate a flier slid 45 voxels in the world going round, and none in the slow-rail control). The grounded body's gate is not: a body stands on ground that reaches 10,880 voxels from a planet's middle, and a sphere's edge is 16,320 out (kept to 20,400), so it is reached on the ground only where the sphere of a planet on a rail dips into another planet's ground (a low orbit, which no pack here has and which would drag a walker off the ground anyway); it is kept as a guard, and a test would pin that layout. Not tested either: a record that puts a body in another level.
- **What a planet on a rail carries falls with it** (2026-11-07): a body in a level that the world carries is pulled by everything but what the planet goes round
  (`ServerWorld::gravity_in_the_free_fall_of` its carrier), as the ships in the planet's frame are and as a body aboard the planet is; pulled by every body it drifted from a deck in orbit
  by the home planet's 0.127 metres a second a second (79 voxels in 36 seconds, 5 now). With no carrier nothing changes.
- **A walker aboard a ship must feel what the ship falls with** (2026-12-20): the planet that carries the place, or else, past its sphere, the planet the ship's own rail goes round
  (the rail of a group is on its first ship, `ServerWorld::planet_its_rail_goes_round`). The pull must leave out what that planet goes round, and the planet's own acceleration
  must be taken off the ship's, so that a ship on a rail is a place to float wherever it is. Before, a walker on an open deck was pushed off it the moment it took a rail round a
  planet whose orbit does not match its parent's mass. In the tick in which what the ship falls with changes, the walker must be moved as in the tick before: there is no speed of
  the new planet from the tick before to measure against, and one tick of an unmeasured pull turns their down. Nothing must be measured across a jump of the date (every tick of a
  time warp is one), nor against how the ship went before the walker was last away from it. While buckled it is kept track of, so that the tick they are let go is measured.
  Where there is no tick before at all (just come aboard, or put there), a ship that goes round a planet on a rail must be taken to fall as its rail has it, by the pull at its
  centre of mass (2026-12-24: a walker put aboard a ship in orbit was dropped off it).
- **The picture carries every moving thing on between ticks the same way** (2026-11-04): the camera, ships and planets, the room the camera's angles are measured in, and the other players are carried on at the speed (and turn) of the last two
  things told, with the times of the beat of the server's ticks (`TickClock`) and not of the frames that saw them, and a change of speed that is too big to be travel is a jump and is shown at once. They must be carried on *together*: a camera carried
  on that looks at a ship shown where it was last told shakes by the speed times a tick. The clock creeps toward a later beat at 5 ms a second (so that speeds stay steady) but takes the beat of the last 10 to 20 ticks at once when all of them came more
  than a tick later than it has the beat (2026-11-07; the host's loop skips ahead after a tick more than a second late, and the old clock then carried the view 0.25 s ahead for minutes: a walker was shown 1.24 voxels past where they stopped, not 0.42). Entity boxes are not yet. Presentation only: nothing recorded or compared (see the hard rule on wall-clock time).
- **`/ship buckle` and `/ship unbuckle`** (owner, 2026-11-04): hold a player where they stand in the ship they are aboard, turned as they are, so that they cannot fall off a ship they test. *Mine:* the body is not stepped at all while buckled (exact, and gravity, keys and touch do nothing); the look angles stay free; a planet cannot be buckled to; buckling is let go if the ship goes or the player is not in it any more; sitting, piloting and the rest still work buckled. It does not put the player in the seat.
- **Every ship in reach is a collider, whichever frame the body is in** (found 2026-11-04: aboard a planet a walker walked through the ships on it): a body aboard a ship meets the other ships near it as colliders, in the coordinates of the ship it is aboard, and a walker aboard one ship who stands on another leaves the first and boards the second.
- **A character is never left inside what it can touch**: every tick one that something has moved into is moved out the shortest way (`CharacterBody::keep_clear`: up first, steps
  of an eighth, at most 8 voxels, else it stays), for terrain by its voxels and for ships by their colliders, with a box 0.02 smaller on every side. Found by measuring in 32g: a
  ship that fell on a walker pressed them through the floor of the world.
- **The view is the player's own angles in the room the body's frame says** (`PlayerPose::view_orientation`): the entity's orientation is the turn
  of that room and then the angles, so the angles are never converted when a player boards or leaves, and the stream of a player who never
  boards is byte for byte what it was. The camera has a `frame_rotation` and looks at its angles in it.
- **A ship that sleeps has no speed on record, and one that is held has none until whoever moves it says how fast** (`set_grid_held(true)` stops it):
  what a player who steps onto it inherits is its recorded speed at the place (`MovingGrid::velocity_at`).
- **A rule asks about the world through the engine's any-grid calls and is tested on a ship** (2026-10-22): `WorldData::grid_frame` / `voxel_in_world`, `PlayerPose::distance_to_voxel_of`,
  `PlayerReach`; `ship_parity.rs` runs a rule's scenario in terrain and in a ship, so "a mod's rules work aboard" is tested, not trusted. The level-keyed voxel calls are gone (owner,
  2026-10-22: pre-alpha, be bold): the one way to read and write voxels is `ServerWorld::grid(GridId)` and `GridView`, for the terrain of a level and a ship alike.
- **A ship that goes away with its pilot comes back where it was, or the player decides (32i):** it is stopped and put in a file; when a player who was aboard joins it is looked at
  against the terrain and the other ships, and if it fits it is there. If not the player is asked (move it, break the terrain, break its blocks, put it there anyway, or go to the spawn);
  the engine does not guess. A ship with another player aboard does not go. The questions are not saved.
- **Ships are kept by the distance of the nearest player in their level (32i, `engine/grid_lifecycle`):** moving within the simulation distance (1,024 voxels by default: it was 256 until the owner's answer of 2026-11-09, made so for every ship, jointed or not), frozen beyond
  it, in a file beyond the unload distance (1024, the same, so a ship is put away as soon as it stops moving and the frozen state between lasts about a tick), with a tenth more to leave a state than to enter it. A server with no player in a level keeps no ship of it awake. The host chooses
  the distances and what a pilot's logout does (`ShipSettings`). **Ships coupled by their joint ends (`ServerWorld::coupled_ships`) are kept as one group, by the distance of the nearest ship of it** (`joints-and-cars.md`, step 4b).
- **A ship is saved as a file of its own, named by the ship and a write counter saved with the world, and a world is saved as a set (32i):** the ship files first, the world file that names
  them last, then the ship files nobody names are removed. Whatever stops a save, the world file that is there is whole and every ship file it names is there. A passenger is saved in the
  frame of its ship with its place in the world.
- **A player who comes back is told where they are** (`player_presence:placed`, in the world), because a client watches around its camera and a
  returning player may be anywhere. (Not yet done for `/tp`; a follow-up.)

## Decided (a ship too big for a tick comes alive over several; the owner, 2026-11-19; built, `build-log.md`)

- **A ship that comes into memory and has more bricks than a tick's budget (4, all the ships together) is made over several ticks, and held where it is meanwhile** (a fixed body whatever it is to be; the world keeps its weight and
  speed; no docking or coupling; the terrain it needs after its own bricks, 2 costly bricks a tick); it goes on from where the world has it in the tick it is made. A ship whose bricks fit is made whole in its tick, as before. The owner's words:
  "Spread the work out over multiple ticks, please", after the first tick of a ship of 20,480 bricks was found to stop the server for minutes. The budget is a count, never a time (the hard rule about machines). *Mine, the owner's to
  overrule:* held rather than going on with half its colliders and weight (a half-weighed ship would fly wrongly); the order of coordinate; a brick of each ship in turn so that a small ship is not kept waiting by a big one.

## Decided (blocks that grip differently; the owner asked for friction that varies between the blocks of one ship, 2026-12-04; built; the choices are mine, the owner's to overrule)

- **A block's friction is the property `engine:friction`**, in thousandths. 600, the default, is no friction of its own.
- **What two faces rub with:** where neither has a friction of its own, what they always did (the average of the colliders' coefficients: 0.55 for a ship on a level's terrain, whose colliders have Rapier's 0.5, and 0.6 between two bodies, a planet's ground among them). Where either has one, the **square root of the product** of the two, the other counting with its collider's, so that what grips little grips little against anything (an average would give ice on rubber 0.5).
- **A flat contact rubs with the average over the places that touch**, one for each voxel face under it (at most 16 each way), each counting alike. Not by where the weight rests: Rapier puts a patch's load on up to four points and takes one coefficient for it.
- **How:** a hook of Rapier's (`engine/physics/src/bodies/surfaces.rs`) that is asked only of the contacts of colliders that hold a voxel with a friction of its own. A world with no such block is what it was, to the bit; no saved file and no message changed shape.
- **Not yet:** characters walk the same on every block; bounce is none; a joint has no friction of its blocks.
- **Cost, measured** (release, one awake ship resting flat on level terrain, microseconds a tick, ordinary against with surfaces): 4 x 4 bottom 13 and 38; 8 x 8 13 and 79; 16 x 16 13 and 253; 32 x 32 38 and 752. A ship that sleeps or touches nothing costs nothing more. Making a brick of terrain's collider costs about the same either way (1.1 ms in the test).
- **A known unevenness:** the boxes of two bricks of terrain reach a twentieth of a voxel into one another at their seam, so a ship whose edge lies against a seam has a sliver of a second patch there, which carries a share of the weight far above its size: a ship half of one friction and half of another, with its edge on a seam, slid 5.46 where the average gives 4.39.

## Probed, then built: bounce (restitution; 2026-12-06, the owner asked for the probe and then for the build, which is the next section)

**Do not use Rapier's own restitution; if bounce is built, apply it as an impulse of our own after each piece of a step, with Rapier's restitution left at zero.** Measured with throwaway code (kept outside the repository), release build, a cube or plate dropped on level terrain, rebound ratio (the best upward speed over the speed of the hit) and the greatest turn in radians a second in the four ticks after the first hit; the default settings throughout.

| | Rapier's restitution | Our impulse at the impulse-weighted middle of the contact |
|---|---|---|
| 2-cube, e 0.6, hit at 5, 20, 60 | ratio 0.56, 0.58, 0.58; turn 0.48, 1.8, 5.5 | 0.57, 0.60, 0.60; turn 0.000 |
| 8 x 8 plate landing flat, e 0.6 | ratio 0.38 to 0.41 (too little); turn 0.33, 1.3, 3.8 | 0.57, 0.60, 0.60; turn 0.000 |
| plate on four legs, e 0.6 | turn 0.2, 0.76, 2.3 | turn 0.000, 0.000, 0.002 |
| two cubes head on, e 0.5 and 1 (zero gravity) | ratio 0.49 and 0.98; turn up to 7.6 | 0.50 and 1.00; turn 0.0000 |

- **Why Rapier's turns a body:** it drives each of a patch's four contact points to its own rebound speed once, one after the other, after all the substeps (`apply_restitution`), which is one sweep of a solver that needs several, so the points that come first bounce more. The turn grows with the speed of the hit (0.3 of it in radians a second for a cube). It is not the settling passes or the cut at first touch: the rebound ratio did not depend on either.
- **What the impulse does** (prototype, about 80 lines): for each contact pair after a piece, if the pair's bodies were closing at over 1 voxel a second before it, add the impulse that makes the closing speed at the impulse-weighted middle of its contacts minus e times the speed of the hit. The middle that the impulses weigh is the centre of pressure, so a flat landing has no turn: with the plain middle of the points the plate on legs turned as Rapier's does, and with each point given e times its own impulse the first bounce was clean and later ones turned.
- **Still needed, as before:** the settling passes and the extra passes of a hit. With one settling pass the cube turned 1.4 to 9.8 radians a second even with our impulse, and with no extra passes up to 2.4.
- **At rest:** a stack of five and a single cube dropped and left (awake for 600 ticks): the same rest as with no bounce (a speed of 1e-14), and sleeping at 21 to 35 ticks for e up to 0.9 (a stack of five). A cube of e 0.9 dropped at 10 was still bouncing at 400 ticks, which is what 0.9 is. Same calls, same bits.
- **Cost** of the prototype, six awake bodies resting: 413 to 475 microseconds a tick (+15%); it was not made lean. A body asleep costs nothing.
- **Not probed:** cars coupled by joints hit by a stranger (their hits are chaotic, `loop-probe.md`); a ship that lands tilted on one corner first (it spins, as a rigid body does, and with Rapier's inelastic hit it did not); a body that bounces off a moving planet; characters; the property itself (`engine:restitution` would be a thousandths value like friction, the larger of the two sides' at each place, 0 for ordinary blocks, kept by the same hook in `bodies/surfaces.rs`, which can leave it in the patch's `user_data` for the pass to read); and no bounce is tied to any material yet.
- **If built:** a protocol-free change, but the property's declaration moves every game's package and stream pins as friction's did (about 110 bytes), and the pinned scenes of the physics tests would need a bounce scene on Linux.

## Decided (blocks that bounce; the owner asked for it built as the probe showed, 2026-12-06; built; the choices are mine, the owner's to overrule)

- **The property is `engine:restitution`**, in thousandths: the part of the speed of a hit that a body leaves with. 0, the default, is none. More than 1,000 is taken as 1,000, before places are averaged.
- **The bounce is ours, not Rapier's** (the section above says why). After each piece of a step (`engine/physics/src/bodies/bounce.rs`), for each pair of touching colliders in which a patch has a restitution, and which were closing at more than 1 voxel a second at the middle that the patch's impulses weigh, the bodies are given the impulse that makes their closing speed there minus the restitution times the speed of the hit. The patch's restitution comes from the same hook as friction (`bodies/surfaces.rs`): the **greater** of the two sides' at each place, averaged over the places that touch, left in the patch's `user_data` in thousandths. Ordinary blocks have none, so a block that bounces bounces on anything and two that do not never do.
- **Nothing changes for a world with no block that bounces:** the pass is not made and the pairs are not asked about it, to the bit.
- **Measured** (`tests/bounce.rs`): a cube, a flat plate and a plate on four legs leave at 0.55 to 0.62 of the speed of their hit for 0.6, at hits of 5, 20 and 60, and turn under 0.01; two bodies of 8 to 1 in weight with their middles in line part at the restitution of their closing speed (3% over 0.5 and 1) and keep their momentum; a contact half on blocks of 0.8 bounces by 0.4; a stack of five on ground of 0.6 sleeps in the place it would without; a cube that lands on a corner never has more energy than it had (5% allowed). A hit off to one side turns both bodies, as it does with no bounce at all (a light cube against a heavy one with its middle a voxel off: 1.1 radians a second at e of 0.001, 4.3 at 0.5).
- **Not done, and not checked:** cars coupled by joints hit by a stranger; a body that bounces off a moving planet (kinematic ground is a body that is not moved by the impulse, which is right, but nothing was run); characters do not bounce; **a ship that is set on to ground that bounces and comes to a second hit at under 1 voxel a second does not bounce again, so a bouncing ball comes to rest sooner than a real one**.
- **Costs** nothing where no block bounces; where one does, the speeds of every body are kept before each piece and each contact pair is looked at after it (the prototype cost +15% for six awake bodies at rest, +62 microseconds a tick).
- **The declaration moves every game's pins** by 153 bytes, as friction's did; the controls are in the pins' comments.

## Probed, then built: what a hit gives the contacts (for blocks that break; 2026-12-07, the owner asked for the measurement; built 2026-12-08, the last section)

**A rule for breaking on impact can be read from the contacts: sum the normal impulse of each pair of bodies over a tick, and divide by the voxel faces that touch.** It is steady at rest, the same at every phase of a tick, and sees hits that pass through stacks and joints. **A bug must be fixed first** (below): without it a ship that skids would break at every brick seam of level terrain. Measured with throwaway code (a recorder of every contact in every piece of a step; kept outside the repository), release build, the default settings, gravity 5.

| Case | What the contacts gave |
|---|---|
| At rest, awake: cubes, plates (one over a terrain seam, one of two bricks), 64 voxels on one, a stack of ten | The force of every piece is the weight above it to 3 decimals; closing speed under 4e-6 voxels a second |
| Dropped at 1.5 to 300, 8 phases of the tick, five shapes | Closing speed is the speed of the hit; impulse is mass times it, in one piece (1.00 to 1.04 of it in the largest piece); the same on a seam; no spread between phases beyond the pull over the fall |
| Two cubes head on in space, 1:1 and 1:64, 2 to 200 | Impulse is the reduced mass times the speed (0.997 to 1.000) |
| A cube onto a stack of five, at 20 | Every contact down to the ground carries 1.1 to 1.3 of its momentum; **the lower ones close at 0** |
| Six cubes coupled in a column, end on to the ground | The ground contact carries the momentum of all six (6.3); **the closing speed and the mass of the touching body give a sixth of the energy** |
| A 4-cube landing on an edge or corner | The points of the contact cover no area; at 5 degrees it is two hits, the edge and then the face |
| Colliders made again under a resting body, a leg cut off, the two halves of a cut rod (spinning to 20 radians a second) | No hit |
| The same drop twice; a world with and without the recorder | Same bits |

- **So closing speed alone is not enough** (it misses what is under the top of a stack, and a train's weight behind its first car), and energy from the touching body's mass has the same fault. Impulse sees both. The pull of rest is in it too: over a tick, a column of N voxels presses as one voxel of the same stuff hitting at N / 4 voxels a second, so a threshold on impulse also **crushes** what carries enough. Whether that is wanted is the owner's to say.
- **The area is not the points'.** Count the voxel faces a patch lies over, as `bodies/surfaces.rs` does for friction, at least one; the boxes of two terrain bricks overlap a twentieth at their seam and would be counted twice.
- **Not measured:** hits of cars through ball joints sideways, a thruster pressing a ship into the ground, planet ground, characters, cost (the bounce pass, which reads the same contacts, cost 62 microseconds a tick for six awake bodies).

**Found while measuring, and fixed (2026-12-08): a ship that slid on level terrain hit the seam between two bricks as if it were a wall.** The terrain of a level is boxes made brick by brick, a resting body is sunk about 0.0001 into them, and the cut of a step at the first touch (`first_touch.rs`) cut where the front of a sliding body met the side face of the next brick's box, so that the contact's normal was along the ground: it stopped dead or was thrown up (from 2 voxels a second; 23 to 1 and 4 voxels up in a running server). **A graze of level terrain is not cut at:** a touch that is missed when the shape is moved a twentieth of a voxel to a side of it (the lowest step in terrain is an eighth). It is asked first as a question of overlap a little after the touch, and the four more casts are made only where the shapes do not overlap on every side, so a square landing pays almost nothing (2.4 ms and 1.2 ms for the touch of a ship of 8,640 voxels, before and after). **Not asked between two bodies**, whose voxel shapes never had the fault: asked of them too, the corners of swinging cars counted as grazes and a chain swung differently at 70 and at 140 kilometres (`group_on_a_rail.rs` caught it). Held by `engine/physics/tests/seams.rs`. Compared before and after, landings on ground (square, turned and tilted, 5 to 150 voxels a second) came out the same in every figure printed, and those on a ship are untouched; slides over a seam come out as they do with the cut off. **That was not all of it:** a step with no cut that ends with the front less far past the buried face than the body is sunk caught in the same way, 18, 6 and 9 of 3,000 crossings at 2, 5 and 12 voxels a second and none at 30 (a 4 by 4 plate, ordinary gravity; more under a hard push, which sinks it deeper). **Fixed the same day, in Rapier's contact hook (`bodies/buried_faces.rs`): a contact patch is left out of the solver if every point of it is on a face of level terrain with solid terrain right beyond it, and the whole patch is within a twentieth of a voxel under open air.** What really is in the way has air before it at one point of the patch at least. The faces between two boxes of one brick are such faces too. **The second half is there for a body that is well inside the ground,** whose contacts are on buried faces as well and are what holds it: with the first half alone, bodies that started 0.9 voxels or more inside flat ground at a seam fell out of the world (found by trying it before the commit). With both, of 1,980 starts inside the ground (0.02 to 20 deep) none ends lower than it did before the change. **A brick of terrain asks only while something moves near it** (faster than 0.05 voxels a second), because Rapier reuses no contacts of a pair that is asked about: asked everywhere, a hull of 24 by 12 by 48 at rest and awake cost 0.36 ms a tick against 0.04. So the results of bodies that move on level terrain are not what they were to the bit (the pins moved); those at rest, and everything on planets and between bodies, are untouched. Planet ground, made as voxel colliders, never had the fault (run, with the same cases). **Not covered:** a body sunk more than a twentieth by a great load catches as before.

## Decided (blocks that break; the owner asked for blocks that break under impact and crushing weight, 2026-12-08; built)

**The owner's choices** (asked 2026-12-08): a ship that breaks something **goes on through it**, slower by what breaking took; **the ground breaks too** (planets and level terrain), as well as ships; **a broken block leaves nothing** (it becomes air, no item); and the **medium strengths**: stone gives way under about 400 blocks of weight on one face, and a ship 5 blocks tall breaks it landing at about 20 blocks a second.

**A correction to the first of those figures, which was mine:** 400 is where gravity is 5 (the overworld). **The planet pulls at 10, so there stone gives way under about 200 blocks** on one face, and dirt and grass under about 100. The figure for a landing does not depend on gravity (a 20 a second landing is a fall of 20 on the planet, 40 where it is 5). Left at these strengths; doubling them would give 400 on the planet and a landing figure of 40.

**The rule** (`engine/physics/src/bodies/breaking.rs`, which says how and why in full; the choices in it are mine, the owner's to overrule):
- A block has a **strength** (`engine:strength`, kilonewtons a face; 0, the default, never breaks). A face takes its strength for one tick: **a hit counts its momentum as spread over one tick of 50 ms**, a weight counts itself times the tick, so one measure covers both.
- After each piece of a step, the patches by which two things press on each other one way are taken together; the pressure is their impulse over the area they cover (never under one face, nor fewer than the voxels of the smaller side), and every face they touch carries it, summed over the tick. (Judged patch by patch, a ship turned against the voxels of the ground put up to four times the average on some.)
- **A hit counts only above 8 voxels a second of approach** (a fall of about three blocks on the planet, six where gravity is 5), and then whole, which is what makes the owner's figure of 20 come out. Slower, only the weight counts. **This safe speed is the choice most worth the owner's look.** Tried first at 4, taken off every hit: stone then gave way at 24 and not 20, and a stone cube of 125 set on a hilltop lost 40 blocks rolling down. With no safe speed at all, ships set down on hills dug themselves in.
- What a broken voxel could not take is given back: each body that pressed on it is left between the speed the solver gave it and the speed it had, in proportion to what gave way. The voxel leaves its collider at once, so a fast ship goes through layer after layer within a tick.
- **A blow (above the safe speed) also breaks what lies within a tenth of a voxel round it.** A ship square to a wall's voxels so punches a hole one voxel wider all round; one lying across them breaks what it overlaps. (Without the margin, a hole of exactly the ship's size stopped it: Parry makes contacts at the rim that carry all its momentum, even with where the collider has nothing. A turning ship still met them, and came back out of its own hole; those catches are recognized and given back.)

| Block | Strength, kN |
|---|---|
| leaves | 100 |
| glass, lamp | 700 |
| dirt, grass | 1,000 |
| wood | 1,500 |
| stone | 2,000 |
| dev docking port, command seat, rocket engine | 6,000 |
| dev joints | never break (**the owner, 2026-11-09: a joint never breaks**) |
| generated materials | drawn, hidden (`specs/procedural-materials-spec.md`, "Strength") |

**What follows from the rule, which the owner may want otherwise:**
- A **tall ship breaks more easily** than a flat one at the same speed: all its momentum goes through its bottom faces.
- On the planet **a ship of 4 dropped 10 blocks** lands at 14 and crushes its bottom layer if it is of dirt or grass; of stone it stands.
- A **tilted ship lands on a corner or an edge**, which takes the whole of it (shared among the voxels along an edge; a corner has it alone).
- A **ship set on a hilltop rolls off and loses blocks on the way down**: of stone, a cube of 125 lost 6, a slab of 12 by 3 by 12 lost 119 of 432, one of 24 by 4 by 24 lost 213 of 2,304. All stayed in one piece.
- A **ship made inside rock** (by a command, or "put it there anyway") is flung out by the solver, as before, and may smash on the way.
- **Not broken by:** joints' forces, ships of different frames touching through a contact ghost, and characters (which neither break nor are broken).

**Cost** (release, a running server, one run each, ships driven at the planet): the worst tick in milliseconds, with breaking and without.

| Ship | 50 voxels/s | 200 | 600 |
|---|---|---|---|
| 5 by 5 by 5 | 23 / 10 | 27 / 18 | 52 / 42 |
| 12 by 6 by 20 | 30 / 16 | 58 / 22 | 72 / 70 |
| 24 by 12 by 48 | 147 / 19 | 91 / 31 | 221 / 73 |

- A raft of 40 by 40 dropped 14 onto hills: 4.0 s of computing for its first 150 ticks against 3.2, and it takes 30 s to settle where it took 20, at about twice the computing in all. Most of a broken raft's cost is its large pieces lying on each other, which cuts each tick again at their first touches.
- **The worst case, on the overworld, was a cost of the physics library and is fixed (2026-12-09).** A ship of 40 by 8 by 24 (7,680 blocks) let fall about 110 onto the hills cost 140 to 450 ms a tick (worst 1,300) for over 25 s, against 41 without breaking. **All of it was the narrow phase: 28,000 contact manifolds held at once with a few dozen points between them**, not the solver (0.5 ms of 223) and not the breaking pass (2 to 10). Parry made a manifold for each pair of one voxel of a ship that lies in a hill and one box of the ground that the voxel's canonical shape (which reaches through the solid) touches; our copy of it (`f414470`) tries a voxel only against the boxes within a voxel of it, with the same manifolds in the same order for every one that has a point so near its box (`docs/ship-terrain-cost.md`). **Now at most 1,546 manifolds, 20 to 50 ms a tick (up to 87 at the hit), 600 ticks in 10.5 s against 173 s.** **It also now comes to rest, at about 21 s with 2,015 blocks broken, where it was still crushing three blocks a tick at 30 s and sinking** (I think the contact points the old way kept that were a voxel or more from their boxes took the places of near ones in Rapier's four points a cluster, so that less of the weight was held; not tested). **On the planet** the same ship costs 15 to 33 ms a tick for 20 s and then rests; one of 24 by 12 by 48 at 50 costs 61 for 5 s and then 9 for good. The planet's ground is voxels, which another routine of parry handles; the boxes were the cost.
- **Wreckage stays.** A crash of the largest ship leaves up to 80 pieces, most of them a few blocks, and every piece costs the server about 0.08 ms a tick even asleep. Removing pieces under 8 blocks as they appear was tried on an earlier form of the rule: it helped some cases a lot and others not at all. Not built: it deletes parts of ships, the owner's to say.

**Found on the way, and fixed:** how far a spinning body reaches, which sets how many steps a tick is cut into, was measured from where its grid begins and by the boxes of chunks of 8, so a tumbling loose block was taken to go at over 1,000 voxels a second and cut every tick into 24 steps. A crumb (under 8 voxels), and a body whose centre of mass is more than 32 voxels from where its grid begins, are now measured from the centre of mass. Other bodies are measured as before, so no pinned motion moved. (Measuring them all the new way was tried: two tests of a chain of ships failed, and why was not found.)

**Not looked into:** a ship made at the very centre of a planet hangs the server and takes gigabytes of memory, with breaking off as well as on.

**Tests:** `engine/physics/tests/breaking.rs`, `games/voxunami_cave/tests/breaking_blocks.rs` (a pinned crash that Windows and Linux must agree on, and the manifolds a big ship in hills holds, by count: 1,546, and 27,998 before the fix), `engine/physics/tests/embedded_in_hills.rs` (440 and 3,117), and in the parry fork the checks of the near boxes against the old way. Cave's tests about other things turn breaking off (`common::nothing_breaks`), with their assertions unchanged. Run on Windows and on Linux (WSL). **Not tried in a window.**

## Decided (blocks that give way; the owner asked for squishy blocks of several kinds, from sponge to waterbed, 2026-12-09, chose springs of our own, 2026-12-10; phases 1 to 5 built)

**The design, the numbers and what is not done are in `specs/squishy-blocks-spec.md`.** In short: a block says how deep it gives (`engine:squish_depth`, 0 is not at all), how far one face sinks under 10,000 newtons (`squish_sag`) and how fast bouncing and rocking die (`squish_damping`, `squish_tilt_damping`). The solver's contact is moved back to the bottom of the give, and the springs are forces of our own given before each piece of a step (`engine/physics/src/bodies/squish.rs`), spread over the area that touches and not put at the solver's contact points. A contact that is hard somewhere between contact points that all give way is treated as hard, so that a ship does not sink through a hard block under its middle; it rests level there even when the block is off its middle (two ways to let it lean rocked for ever). A body on a spring must be ten times stiller than others to sleep. **What the springs push with counts toward breaking** (a weight on them crushes, a hit that they stop is counted over the ticks they take, the soft blocks break too), except that a landing slower than the safe speed counts the weight and not what a spring pushes while it stops what lands, as on hard ground (mine, the owner's to overrule). A world with no such block moves as it did, to the bit. Characters walk on it as on a hard block, and it does not change shape on screen. **Three more kinds** (`squish_slow_return`, `squish_firming`, `squish_crumple`: memory foam, a spring that is stiffer deeper, and a face that never pushes back harder than a set force), and **one generated material in 19 is squishy** (1 in 15 that is no metal and, the owner's choice of 2026-12-11, 1 in 80 metals; the number, the ranges and the kinds' odds are mine, the owner's to overrule: `materials/properties.rs`).
