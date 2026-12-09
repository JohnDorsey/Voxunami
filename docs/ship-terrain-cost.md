# What a fast ship costs the server, and what could be done about it (held back)

Written 2026-10-31 after profiling the tick of one fast cube. The owner held it back (2026-10-31) because the shape of the fix depends on what a ship
will be: ships of several grids joined by a hinge or a tether, grids that travel together, and ways of changing shape that are not known yet, even within a tick. An optimisation
written for one grid with one box of bounds may be wrong for those, so it waited for the hinge prototype (`future-goals.md`).

**Option 2 below, the tube, was done on 2026-11-07, for ships and for walkers, because the owner flew the dev rocket and the game ran at two ticks a second** (see "Done"). The rest is still
not scheduled. What was done takes the bounds of the body's colliders and its velocity, as the cube did, so it is no more tied to one grid than the cube was; a ship of several grids that is
cut into bodies should find its tube from each body's own bounds and velocity. The one number it adds is `physics::TERRAIN_EVERY_WAY_VOXELS`.

## What was found (measured)

A free 3-voxel cube of stone, 2 km over Cave's planet, costs the server this much a tick (`engine:grid_bodies_move`; the tick is 50 ms):

| Speed (m/s) | Near the planet, before phase A | After | Far from it, before | After |
|---|---|---|---|---|
| 0 | 0.06 ms | 0.05 | 0.05 | 0.03 |
| 100 | 0.30 | 0.17 | 0.13 | 0.06 |
| 400 | 2.0 | 1.4 | 0.59 | 0.38 |
| 786 (a circular orbit there) | 14.7 | 8.5 | 4.5 | 1.9 |
| 1,500 | 168 | 55 | 70 | 11 |

- **It is not Rapier.** One fast cube in `physics::BodyWorld::step` costs 0.04 ms a tick at 24 solver steps; the server's whole step of Rapier is 0.08 ms. (An earlier note blamed the 24
  steps; it was wrong, and `build-log.md` says so.)
- **It is `grid_bodies::keep_terrain`**, 99 percent of the system. A ship needs colliders for the terrain bricks near it. The margin is `8 voxels + 0.25 s x speed` ahead (wanted) and
  `2 + 0.1 s x speed` (needed), **in every direction, as a cube**, and the planet's extent holds the ship, so the planet is asked as a second ground.
- Before phase A the ring loops went over every brick of the whole cube once per 8-voxel ring: about 47,000 visits a tick at 786 m/s, growing about as the speed to the third or fourth power.
  About 110 bricks a tick came into the cube and 110 left, each a collider made or removed (air, at that height).
- Method, for doing it again: time each system in `plugin_host::PluginHost::tick`, the stages of `grid_bodies::Bodies::step`, and the parts of `keep_terrain`, with throwaway counters (none are
  committed); run a cube at several speeds in a `Scene` of `games/voxunami_cave/tests/common`. `tests/orbit.rs` has the orbit that makes a fast ship.

## Done

- **Phase A** (`ca88c4a`): `wanted_rings` works out each brick's ring once, from the ring of each coordinate along each axis, instead of once per ring. The result is the same (a property test
  against the old way, and a mutation that fails it). It is the safe part, whatever ships turn out to be.

- **The tube, 2026-11-07** (`physics::SweptBricks`, `BodyWorld::{bricks_ahead, bricks_ahead_in}`, `CharacterBody::load_terrain_around_character`, `grid_bodies::bricks_to_change`). Reported by the owner:
  flying the dev rocket up from a planet, the server ran at two ticks a second after getting off it, and rotation looked like 5 to 10 a second. **Measured** (release, one rocket of 4 engines and a seat
  and a pilot, a new world, from 70 km; the tick is 50 ms):

  | | before | after |
  |---|---|---|
  | powered, 2.3 km/s: the ship's tick | 40 ms (`keep_terrain` 34) | 4 ms |
  | coasting, 4 km/s | 210 to 230 ms | 5.8 ms |
  | coasting, 6 km/s | 700 to 850 ms (the first ticks 2.7 s) | 8.7 ms (the first ticks 60 ms) |
  | bricks in one region of a ship at 6 km/s (needed, wanted, kept: a cube 94 across) | 912,673 | 11,583 along an axis, 16,701 slanted (boxes overlap; the distinct bricks are fewer) |
  | bricks that got colliders in a tick, a ship at 6 km/s | 30,422 | 2,000 |
  | a walker who stepped off a ship at 6 km/s: the tick | 3,050 ms (`CharacterBody::update_terrain`) | about 70 ms, 11 of it in `update_terrain` |
  | bricks the walker's source was asked about in one tick at 6 km/s | 857,375 | 4,212 (the frame is rebuilt each tick at that speed, so it is the whole tube) |

  The margins are the cube up to `TERRAIN_EVERY_WAY_VOXELS` (128 voxels, 4 bricks) and past it that cube carried along the way the body goes for the rest of the margin, in boxes of 128 voxels of the way. It is
  **exactly the cube for a body slower than about 416 voxels a second** (`8 + 0.25 s x speed + 16 <= 128`; the needed margin, to 1,260), so the golden traces, the pins and every scene of the suite did not
  move; past that it is always some of the cube (never a brick the cube had not: a property test), always the bricks ahead (every place the body's box is on its way, to the end of the margin: a property
  test), and nested as the margin grows (the rings of the wanted bricks need it). Tests: `physics::sweep` (5, with 4 mutations caught), `bodies::tests::the_bricks_a_body_will_reach...` (hand-worked
  extents, in a turned frame too), `grid_bodies` (`wanted_rings` against the old way, for boxes and now for regions of several boxes; 2 mutations caught), `tests/fast_ships.rs` (the bricks made
  in a tick, counted: red with the cube), `engine/physics/tests/fast_character.rs`.
  **Correction, 2026-11-07 (later the same day): the "after" times of this table did not reproduce.** Measured again in a release build, with timers inside `keep_terrain` and `BodyWorld::set_brick` (the whole tick, server and test client; the same
  rocket and the same brick counts, about 1,900 bricks a tick at 6 km/s), the tube alone left 7.0 ms at 1 km/s, 25.8 at 3 km/s and 50.6 at 6 km/s, not 4, 5.8 and 8.7. Why the first measurement was so much lower is **not known** (a different span of the tick, or a different scene; it was
  not kept). The brick counts and the "before" column stand. The measurement that is broken down is the later one (below).
  **What it gives up:** the bricks behind and beside a body that goes faster than that are those within 128 voxels and no more (they were a quarter of a second of its speed), so a body that is thrown back at
  more than 2,500 voxels a second by a blow in one tick may reach terrain that was let go; the bricks it has to reach going on are all made. **What is left of the cost** is a count of bricks a tick that
  grows as the speed (about 2,000 made and 2,000 let go a tick at 6 km/s; see the correction above for the time): option 4 below, and the character's frame being rebuilt each tick above 3,800 voxels a second.

- **An empty brick where a body has nothing is left alone, 2026-11-07** (`BodyWorld::set_brick`; option 4 below, in the form that was needed). Measured (release, timers, removed again): of the 50.6 ms of a tick at 6 km/s, `set_brick` took 35.1 ms for the 1,875 calls a tick, **every one of them a
  no-op** (the brick was air, and the body had nothing there before); it went over all 32,768 places of the brick (19 us each) and called `colliders.get_mut` on the body's voxel collider, which probably marks it changed for the next step even when no voxel changes (what is measured: it changed the bits of a
  sleeping body's next tick; that Rapier's change flag is the reason is a belief, not checked). Asking the generator whether a planet brick is empty costs 0.1 us, and Rapier is not in it. The shortcut: `Empty` hint, no filled voxels and no boxes of the body in that brick: return. Tests: `engine/physics/tests/empty_bricks.rs` (4; the bits of the simulation are
  those of a world that never made the call; whole cubes and boxes that were there are still taken, 3 mutations caught), and the pin of `the_same_calls_give_the_same_bits...` and every golden session did not move. The cost itself is not asserted (it is time; the counts do not change).

  | The same rocket, release, the whole tick | 1 km/s | 3 km/s | 6 km/s |
  |---|---|---|---|
  | before | 7.0 ms | 25.8 ms | 50.6 ms |
  | after | 2.6 ms | 7.4 ms | 14.4 ms |

  What is left at 6 km/s (from the timers before the shortcut, so approximately): working out the bricks to change in `bricks_to_change` about 9.8 ms (the three sets are rebuilt from scratch every tick: option 5), making the bricks of the space level 3.4 ms (3.7 us a brick), the rest small.
  The bigger options (a largest empty cube from the generator's bounds, ships on rails above an altitude, colliders made on a worker, coarse colliders for fast flight) are in `terrain-collider-options.md`.

- **The rings of the wanted bricks in one pass, 2026-11-20** (`physics::visit_bricks_by_first_margin`, `BodyWorld::visit_bricks_ahead`, `grid_bodies::bricks_to_change`). Found by the owner, who left a rocket at full throttle for 24 hours and came back at 444 Mm and 420 km/s: the game clock had run far under real time, and a server tick at that speed took 9 to 20 s. Sampled and measured (release, the rocket of `probe_speed`, a new world): the ticks took 0.4 ms at rest, 14 ms at 6 km/s, 460 ms at 60 km/s and 9 to 20 s at 420 km/s, 85 percent of them in `wanted_rings`. The wanted bricks are in rings of margins 8 voxels apart, nearest first, and a ring was a `SweptBricks` of its own: at 420 km/s 7,900 rings, each a tube of up to 550 boxes of 128 voxels, so 4 million boxes (400 MB) were made in each tick, and then each of the 820,000 bricks of the outermost one was looked for in them by halving over the rings and a scan of the boxes. That is the square of the speed. The boxes of the tubes are the same pieces whatever the margin but the last, so now each piece is looked at once, and the first ring of each coordinate along each of the three axes is found by halving over the (at most 17) margins whose last piece differs; a brick is in a box when its three coordinates are, so its first ring is the last of the three (`visit_bricks_by_first_margin`; the needed, wanted and kept sets are the same pass, as the first, the others and the last of the margins). **The plans are the same:** every field of 28,000 plans of `fast_ships`, `orbit` and `flight`, and of every scene of the suite (3,858 tests), was compared with the old way's while it still existed (a temporary check, removed), and the new function is tested against making every margin's bricks with `swept_bricks` (property tests for margins in the cube, past it, 8 voxels apart, and a body that goes nowhere; 6 mutations caught, the seventh equivalent; 100,000 rings in one pass). Measured after, the same rocket and the same brick counts: 0.4 ms at rest, 11.7 ms at 6 km/s, 128 ms at 60 km/s and 0.6 to 1.3 s at 420 km/s. What is left is a count of bricks (about 7 to 9 us for each of the 18,800 made a tick at 60 km/s and the 65,600 at 420 km/s, all of them air): option 3 below, which the owner's report makes the thing to do next.

- **Air is not asked for, 2026-11-20** (`TerrainGenerator::is_air`, `WorldTerrain::is_air`, `physics::visit_bricks_by_first_margin` with a `skip`, `grid_bodies::bricks_to_change`: option 3 below, for ships). The rest of the owner's report of 24 hours at full throttle: the bricks of a tube through empty space are all air, and a ship at 420 km/s was given 65,600 to 131,000 of them in each tick (made, kept in the loaded set, and let go again), 7 to 9 us each. Now a cube that the one generator that makes all of it says is air all through (`is_air`: for a field the bounds of the field over the cube at full detail are nowhere above the surface, which is the test that makes a brick all air when it is generated; the empty terrain says it of every cube; the planet's and the great rivers' use their own fields) and that has no stored brick in it is **not looked into**: the tube of each piece is cut into aligned cubes from 64 bricks to an edge down, a cube that is air is one question however big, what is said of a cube of more than one brick is remembered through the call, and the tables of first rings are made only for a piece that has bricks left. The bricks that are stored (built or dug) are in an octree per level and per planet (`StoredBricks`), kept from the bricks that changed in each tick and checked against the grid's count every tick (made again from the grid if they disagree), so a floor built in empty space is still met. For a planet the cubes inside the bricks its generator makes are asked of the generator, and a cube wholly outside them is air if the layout's default is. **Measured** (release, the rocket of `probe_speed`, a new world; the server's tick in ms, with the number of bricks made a tick in brackets for the last column):

  | | 0 | 6 km/s | 60 km/s | 420 km/s |
  |---|---|---|---|---|
  | the first measurement (above) | 0.4 | 14.3 | 460 | 9,000 to 20,000 |
  | the rings in one pass | 0.4 | 11.7 | 128 | 600 to 1,300 |
  | air not asked for | 0.4 | 0.5 | 0.7 | 1.5 to 1.9 (none) |

  **Tests:** `physics::sweep` (what is visited is the bricks that are in no cube said to be air, against making every margin's bricks, with four oracles for the air: all of it, everything over a height chosen among the rows the region has, half of the cubes of 4 bricks like the squares of a board, a third of the bricks here and there; 1,000 questions for a tube of 800,000 bricks through empty space, counted; 12 mutations caught, 2 equivalent), `terrain` (`cube_is_air`: every brick of a cube that is air is air, with and without caves, on a grid of 9 by 9 columns; the loosened-bound mutants caught), `voxunami_cave` (the planet's and the rivers' `is_air`, with the always-air mutants caught), `WorldTerrain::is_air`, `grid_bodies` (`StoredBricks`), and in `games/voxunami_cave/tests/fast_ships.rs`: **a ship at 420 km/s in empty space is given no colliders (counted), and a floor built in empty space stops a ship at 800 voxels a second** (it passes against the old behaviour, and fails if the stored bricks are not asked about: the ship goes through the floor). While the change was made every plan of every scene of the suite (3,867 tests) was compared with the plan with nothing skipped, and every brick left out was asked of the real source and had to be empty (a temporary check, removed).
  **Behaviour that changed, on purpose:** (1) a brick of air is no longer made, so the counts of `terrain_bricks_made` are lower wherever the ground has air (two tests that counted them in the sky say so: `the_terrain_a_ship_only_wants_gets_colliders_one_brick_a_tick_and_all_of_it_in_the_end` has a stone in each brick now, so that the budget is still what it looks at, and there is a test of the empty sky beside it; `a_planet_has_colliders_only_for_the_bricks_near_the_ships_that_can_hit_it` expects none for a ship in the sky); (2) the one wanted brick made in a tick (`TERRAIN_WANTED_BRICKS_PER_TICK`) is now the nearest that is not air: a brick of air used to take that place, so the ground ahead of a ship waited behind the air in front of it; (3) a collider lookup of a ship no longer reads (and so no longer gives a generator to) the regions of the air it passes through: the server's assignments grow with the region a player watches and no more.
  **Not done:** a walker (`CharacterBody::load_terrain_around_character`) has the tube too and no skip, and was not measured at speed; a cube that is air in all but some bricks, or whose generator is not here, or whose region has two generators, is looked into as before; the stored-brick index costs one scan of a level's bricks the first time a ship is in it (an octree: tens of bytes a brick), which was not measured for a level with a million bricks stored.

- **A ship that crashes, 2026-12-08** (`physics/src/bodies/voxel_cast.rs`, `ServerWorld::make_bricks_together`). The owner saw a lot of lag when a ship crashes at high speed. Measured in a running server (release,
  a solid ship driven at the planet of a new world at a slant, 60 ticks, with temporary timers): **two things, neither of them Rapier's solver** (under 1 percent).
  1. **Ground for the colliders**, 90 percent and more of most crashes: the *needed* bricks are made whatever they cost, and the server made two of every three there and then, one after another, 6 to 9 ms each (the worker that makes bricks ahead
     is one thread with a queue). Now the bricks of a tick are made on all the threads but two, 64 at a time at the most (31 bricks: 270 ms of generator in 34 ms).
  2. **The question when two voxel shapes touch** (`first_touch.rs`), most of the cost of a ship of 14,000 voxels in the second it comes down: parry casts every voxel of the first shape, the buried ones too, near anything or not (2.8 ms
     a time, at each step in which there is no contact yet). Now only voxels with an open face that can reach the other are cast, from the same numbers, so the time is parry's to the bit (6,000 random poses; five mutations of it
     caught). 1,103 ms of one crash came to 5. Ships that start out touching or overlapping are given to parry whole.

  | A solid ship, middle of three runs of each, alternated | 3 s of ticks, ms | the worst tick, ms | ticks over 50 ms |
  |---|---|---|---|
  | 5x5x5 at 200 voxels a second | 1,271 to 866 | 84 to 31 | 7 to 0 |
  | 5x5x5 at 600 | 2,180 to 1,664 | 372 to 292 | 11 to 9 |
  | 12x6x20 at 200 | 505 to 356 | 95 to 42 | 2 to 0 |
  | 12x6x20 at 600 | 3,318 to 2,170 | 310 to 183 | 20 to 13 |
  | 24x12x48 at 50 | 909 to 330 | 75 to 33 | 2 to 0 |
  | 24x12x48 at 200 | 2,315 to 1,428 | 124 to 90 | 12 to 2 |
  | 24x12x48 at 600 | 3,839 to 1,860 | 673 to 430 | 15 to 8 |

  The ships ended in the same state to the bit in all 27 runs. Timings on this machine vary by up to twice from run to run, so compare only within an alternated set.
  **What is left**, at 600 voxels a second: about two thirds of a bad tick is Rapier's one voxel collider of the ground taking the new voxels in one at a time (`set_voxel`, about 0.2 us each, 900,000 in a tick), then reading
  the bricks' voxels, then the generator. No brick there is wholly solid (the caves), so none can be left out for being buried. **Not measured:** the client (drawing the crash), crashes onto level terrain or other ships in a server,
  and what many threads generating at once do to the frame rate of a game that is its own server.

- **Only the ground a crashing ship can reach is made at once, 2026-12-08** (`grid_bodies`, `needed_reach`). The ground *needed* (made in the tick, whatever it costs) was all of it within two ticks of travel **every way**, behind the ship
  too. It is two ticks the way the ship goes and one tick every other way, and never under 32 voxels, so ships under 300 voxels a second are as before; what is wanted and what is kept are as before. A ship that hits what stands
  cannot be thrown faster than it came; one hit by a faster, heavier one can be.

  | A solid ship at 600 voxels a second, middle of three runs of each, alternated | 3 s of ticks, ms | the worst tick, ms | ticks over 50 ms |
  |---|---|---|---|
  | 5x5x5 | 1,103 to 776 | 175 to 76 | 3 to 3 |
  | 12x6x20 | 1,564 to 1,327 | 178 to 129 | 8 to 7 |
  | 24x12x48 | 1,247 to 922 | 298 to 134 | 6 to 4 |

  At 50 and 200 nothing changed. The ships ended in the same state in every run, 600 included.
  **What is left in a bad tick** (the worst, 126 ms, timed in parts): 65 ms the ground's voxel collider taking new voxels one at a time, 32 the generator, 20 reading the bricks' voxels. Removing the ground behind took 20 to 45 ms of
  some other ticks; spreading it over ticks was tried and left out (the worst ticks did not change).

- **Voxels go into a collider a chunk at a time, 2026-12-08** (`physics/src/bodies/voxel_chunks.rs`; the owner approved a patched copy of parry: `design-decisions.md`, physics). Parry has no way to put a whole chunk of voxels in at once, so our copy has one,
  `Voxels::set_chunk`, which works a chunk's neighbour bits out from its own mask. Chunks are added and taken away in the order `set_voxel` would, so **the shape is the same in every field and no result of the simulation changed**
  (150 random brick changes compared field by field; six ways of breaking it caught; no pinned hash moved). Alone: 7 to 8 times as fast for adding, 4 to 5 for removing (more in a bench of the shape by itself: 22 for adding).

  | A solid ship, middle of three runs of each, alternated, on a quiet machine | 3 s of ticks, ms | the worst tick, ms | ticks over 50 ms |
  |---|---|---|---|
  | 5x5x5 at 200 voxels a second | 781 to 589 | 30 to 19 | 0 to 0 |
  | 5x5x5 at 600 | 789 to 514 | 77 to 43 | 3 to 0 |
  | 12x6x20 at 200 | 345 to 267 | 39 to 22 | 0 to 0 |
  | 12x6x20 at 600 | 1,333 to 888 | 128 to 69 | 7 to 1 |
  | 24x12x48 at 200 | 904 to 733 | 49 to 32 | 0 to 0 |
  | 24x12x48 at 600 | 927 to 633 | 139 to 72 | 4 to 3 |

  The ships ended in the same state in every run. **What is left** of a bad tick is mostly the generator and reading the bricks' voxels.

- **A ship that is deep in a ground of boxes is tried only against the boxes near each voxel, 2026-12-09** (our copy of parry, commits `3928538` and `f414470`; tests `embedded_in_hills.rs` here and `contact_manifolds_voxels_composite_shape.rs` in the fork). The ground of a level is a compound of boxes for each brick. **Found by counting**, with
  Rapier's own profiler (its `profiler` feature, switched on for the measurement only): of a tick of 223 ms for a ship of 7,000 voxels that had broken its way into a hill, 222 was the narrow phase, 0.5 the solver and 2 to 10 the breaking pass,
  and the narrow phase held **28,000 contact manifolds with a few dozen points between them**, 1.5 microseconds each, which is the whole of it. Parry's voxels against a composite shape tries each voxel against every box that the voxel's *canonical* shape
  touches, and that shape reaches through the solid (to the bounds of the boxes) on each side that has another voxel against it: a ship that lay in a hill made a manifold for every box under and around it. A box is now tried only if it also is within a
  voxel (and the prediction distance) of the voxel itself, and the manifolds are put in the order they were in and named for the voxels they were named for, with the points of a face that are far from the voxels near a box that is turned against it still
  kept, for the voxels they are on. **The same manifolds, to the bit and in order, for every one that has a point within a voxel and the prediction distance of its box**: a test of random bodies in random boxes, turned or not, over several steps, with the voxels
  first or second, checks it against the old way (kept in the fork as `LeavesTried::Canonical`). The reach is a voxel because a body moves at most 0.8 voxel a step here (`MOST_A_STEP_MOVES`) and a contact point that is farther from its box than that and the prediction
  distance is not taken by the solver for such a body. **What is not the same:** a manifold of which every point is farther than that, which the old way made for a canonical shape that no voxel near the box has; and **Rapier cuts the points of a cluster of manifolds to
  four, and in one control scene (no cut at a first touch, `bodies.rs`) such far points took the place of near ones**: its pin moved, and comes back with the reach at two voxels or with the old parry. The other three pins of the scene and the bounce pin did not move.
  A ship of 40 by 8 by 24 let fall 110 onto the hills, 600 ticks: 28,000 manifolds held at once become 1,546; **173 s of ticks become 10.5**, the worst tick 1,318 ms becomes 87, the ticks over 50 ms 479 become 42, and a tick while it lies in the hill 230 to 450 ms becomes 20 to 50
  (5 to 8 at the hit). **It now comes to rest at about 21 s (2,015 blocks broken); before, it was still crushing three blocks a tick at 30 s (2,620).** Why it differs is not known: I think the old far points took contact slots from near ones, so that less of the ship's weight was held, but I did not test it.
  With the reach at two voxels the same ticks are 40 percent dearer and every pin comes back. Only the ground of boxes was slow: a planet's ground is voxels, which another routine of parry handles, and the same ship over it measured 15 to 33 ms a tick before (not looked at in parts).

## Not done (options, with what each needs)

1. **The planet is not a second ground unless the ship is near its surface** (biggest of what is left: about 6.6 ms of 8.5 near the planet at 786 m/s). The planet's extent box holds a ship 2 km up, so its
   wanted bricks (thousands, mostly air) are asked for every tick, and the worker that makes them has a cache of 256 (`plan.md`, "Still waiting"). *Belief, not measured:* the prefetch of the wanted
   bricks and their six neighbours is much of it. *Needs:* a measurement of that first; a rule for "near" that is true for a ship of several grids (the nearest grid, not the first).
2. ~~**Look ahead in a tube along the velocity, not a cube.**~~ **Done 2026-11-07** (above), for a tube whose cross-section is the cube of 128 voxels round the body's bounds. (It was thought it would move
   the tests that count made bricks and the golden sessions; it moved none, as it is the cube below 416 voxels a second.) Still open: what a ship of several grids, or one that changes shape within a
   tick, should take its bounds and velocity from.
3. ~~**Skip the lookahead when the generator's bounds say the region is air.**~~ **Done 2026-11-20** (above), as `TerrainGenerator::is_air` and the stored bricks, for ships; not for walkers.
4. ~~**Do not make and drop colliders for air.**~~ **Done 2026-11-07** (above): the cost was not in making the entry but in `set_brick` going over the brick to find there was nothing to do; 70 percent of a tick at 6 km/s. What is not done is not *asking* for the bricks of air at all
   (about 1,900 a tick at 6 km/s are still asked for and left at once): options 1 and 3, and `terrain-collider-options.md`.
5. **Fewer, steadier changes of the set.** The set of wanted bricks is rebuilt every tick from scratch; a ship that moves 39 voxels a tick changes only a slab of it. Keep the set and move its edges.
   *Needs:* the same questions as 2, since what "the set" is depends on the ship's shape.

## What to keep true whatever is done

- What is simulated must not depend on the machine: work is limited by counts, never by time (`design-decisions.md`, ships). A budget in bricks a tick is fine; one in milliseconds is not.
- A ship must never reach a brick that has no collider (the *needed* bricks are made whatever it costs). (Ahead of it this holds at any speed. Behind and beside a body faster than 416 voxels a second, only
  as far as 128 voxels does, since 2026-11-07.)
- Golden sessions change only with a reason written down beside the new pin, and a check that only that reason changed them (the F5 move did it by writing the old names back).
- A ship of several grids, a hinge, a tether, grids that travel together: the cost should be of what moves, not of how many bodies there are, and a body that is a part of a ship should not ask for the
  terrain round the whole ship again.
- The prototype ball joint (`decisions/joints-and-cars.md`) starts with a bounds per car, the sum of its longest dimensions as a diameter; whether two cars cost more than one is to be measured before any of the five options above is chosen.
