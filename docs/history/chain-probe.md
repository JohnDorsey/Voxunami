# Chain probe: keeping jointed ships whole (2026-12-07, branch `physics-bugs`)

The owner asked: can chains of jointed cars be kept from breaking apart with joints other than impulse joints, looking again at what was set aside over conservation worries; breaking apart for
no real reason matters far more than energy. Prototypes ran inside the game's own `BodyWorld` behind temporary switches (`spikes/chains/prototype.patch`, which applies to commit 9c7f54a, with
its two harnesses; set `PROBE_JOINTS`), Windows, Rapier 0.36.1 `f64`, with the revolute joint of `engine/physics/tests/joint_stability.rs`. Every number *ran* unless it says otherwise.

**Built the same day** (the owner: "Yes"): cut-only, as `engine/physics/src/bodies/joint_correction.rs`. One thing below was then found wrong: promise (a)'s test was not only a coin flip, its
two chains were not the same at the start. From one start the promise holds on a rail and fails free of one: see the build log. As built, one stress scene stretched to 0.43 of a voxel for one tick (the table's 0.29 is the prototype's).

## What had been set aside, and why (read: `loop-probe.md`, `decisions/joints-and-cars.md`)
- **Multibody (reduced-coordinate) joints**, set aside on 2026-11-09 mainly over **momentum**, not energy: a spinning free rig's centre wandered (2.7 m in 40 s at a 1 ms step), cost grew
  with the cube of the cars (56 cars 71 ms of a 50 ms tick), and energy was gained only at a coarse step or a huge mass ratio.
- **A direct solve of the joint rows beside Rapier**, prototyped for loops on a multibody (section 5): closed the gap to 1e-14, not built.
- "Multibody with an MLCP solver for the loops" was named; **Rapier has no such solver** (its only small LCP solve is for the two points of a contact).

## The methods
1. *As it is*: impulse joints, two pivots as one revolute joint.
2. *Warm*: Rapier's `warmstart_joints`.
3. *Multibody*: Rapier's `MultibodyJointSet` for the tree joints.
4. *Direct*: the impulse joints stay, and after **every** solve all joint rows are solved at once (block LDL^T from the far ends toward the anchor, no fill on a tree), positions (two
   passes) then velocities, in the mass metric: internal impulses, so momentum is kept and velocity correction can only lose energy.
5. *Direct with a slack*: only what a joint is apart by beyond a slack is corrected.
6. **Cut-only**: the direct solve of 4, but only after the pieces of a step that was **cut at a touch** (`first_touch.rs`); every other piece is as today.

## Breakage
*Chain test*: the ignored test of `joint_stability.rs` (3 and 6 cars of every joint, a dozen blocks beside or on). *Harsh*: chains of 1 to 24 cars, cars up to 200 times unlike, blocks
beside, on, rained, shot and slammed (144 scenes). *Extreme*: cars of 20 and 38,600 kg a voxel (144 scenes). "Blew up": over 1.5 voxels apart or over 300 radians a second.

| method | chain test | harsh: blew up (widest gap of the rest, voxels) | extreme: blew up |
|---|---|---|---|
| as it is | fails (671 voxels) | not run to the end (too slow when it blows up) | 26 |
| warm | | blows up (to 20,000 voxels) | blows up (to 8e16 voxels) |
| multibody | | **ball chains of unequal cars blow up once a car swings into the block it hangs from** (to infinite speed, with the game's solver, Rapier's own, or 12 steps a tick), then Parry panics | blows up and panics |
| direct | passes | 0 (1.5e-9) | 0 |
| slack 1 mm, velocities in full | passes | 0 (1.25e-3) | 1 to 2 (a light axle car's free spin) |
| slack 0.1 mm | passes | not run | 0 |
| **cut-only** | passes | 0 in 3 timings (0.11) | 0 (0.29) |

## What each costs
- *Free flight* (a chain of 4 or 16 pushed, then left 40 s): *as it is*, *direct* and *cut-only* keep momentum to 1e-13 and lose the same energy; *direct* holds the joints to 1e-9, cut-only as
  they are today. Multibody holds the joints to 1e-14 but momentum changes by 10 to 270 percent.
- *Cost* (ms a tick, a free chain, 64 cars, axles / balls): as it is 3.2 / 2.4; direct (unoptimized prototype) 3.3 / 3.0; multibody 40 / 310 (cubic); cut-only 3.1 / 2.4, for it runs only
  in a step that was cut.
- *Rest*: overlapping jointed cubes with contacts on stay at rest in every method. **Direct** leaves a rigid column with a heavy top, standing on the ground, jittering at 0.5 to 11 mm/s
  (today 3e-9): its correction resets what a loaded joint rests apart by (0.05 mm) every piece. A slack of 1 mm or cut-only leaves it as still as today.

## The existing tests
- *Cut-only*: the physics crate's tests all pass and **no bit-exact pin moves**; the whole gate (without the graphics programs) 4,307 passed, 1 failed (promise (a), below), 3 ignored. On Linux
  (WSL) four scenes with 188 to 300 cuts each give the same bits as Windows, and the joint tests pass.
- *Direct*: the three coupling pins move; "extra substeps make a gap smaller" has no gap left to shrink; the two coin flips below fail.
- **Two game tests are coin flips already today.** `group_on_a_rail.rs`, promise (a) (an impact of the swinging chain with itself with two outcomes): over 30 distances, misses of 1e-7 on a
  rail / with a stranger: today 23 / 13, direct 26 / 20, cut-only 21 / 12; before the impact every one gives 1e-10. `group_hit_beside_a_planet_on_a_rail.rs`, misses of 1e-3 voxel over 80
  starting distances: today 45 (4 by over a voxel, the worst 2.8), cut-only 45 (3, the worst 3.7); over the first 32 of them direct 13 and no cut in a coupled world 12, where today 14.
  **This corrects the last report**, which set "no cut" aside partly for being 1.9 voxels apart at that hit: today's code is too, at other distances.
- *A second joint between the same two bodies* (the rod with an axle at each end) leaves redundant rows, which the solve leaves out: consistent or a millimetre off, nothing blew up (not
  a test of the consistency rule that such a pair needs).

## Opinion (mine; the owner decides)
**Cut-only is the fix to build.** It targets the cause (every blow-up seen comes from the uneven pieces of a cut), it held every stress scene, it changes nothing at all where nothing
touches (every pin holds), it costs nothing at rest, and it keeps momentum. It is not a different joint type: the impulse joints stay, because the contact solve needs them, and the
direct solve takes out what they are left apart by. A joint can still stretch for a moment under a violent hit (0.29 of a voxel at the most seen, 38,600 against 20 kg a voxel), as today;
full *direct* would make that nothing, at the price of the rattle and moved pins. *Medium-high confidence*: the stress set is mine and finite, the direct solve is a prototype (dense small
blocks in `BTreeMap`s, deterministic arithmetic only), and a long chain in a pile of ships has not been watched in the game.
