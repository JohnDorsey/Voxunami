# Squishy blocks

**Phases 1 to 5 are built (2026-12-11).** To try it: a creative world has the blocks `dev_sponge`, `dev_rubber` and `dev_waterbed`; build a pad of them,
and put a ship on it (`/ship create` on blocks you built in the air, and it falls). The owner asked whether some blocks can be squishy (other things sink into them), for some materials only, with no cost to ships
that have none, and in several kinds: sponge, which damps rocking; waterbed, which lets a thing rock freely; what lies between; and others. Two routes were probed with
throwaway code, and the owner chose the one in which the springs are our own (the other, making Rapier's solver follow a spring, could only be a sponge).

## What a player gets

A squishy block lets whatever presses on it sink in, and pushes back like a spring. How far, and how it wobbles, is the block's. **The block does not change shape on
screen:** the other thing is seen going into it. (A block that visibly bulges needs the server to tell clients how deep it is pressed, which is a protocol change, not in this
plan.) Characters walk on it as if it were hard.

## What a block says

Whole numbers, like friction. A block with `engine:squish_depth` 0, the default, is not squishy.

| Property | What it is |
|---|---|
| `engine:squish_depth` | How far it can be pushed in before it is solid, in thousandths of a block (at most 900) |
| `engine:squish_sag` | How far one face sinks under one block of water resting on it on the planet (10 kN), in thousandths of a block: smaller is firmer |
| `engine:squish_damping` | How fast bouncing dies, in thousandths of critical damping: 80 wobbles for seconds, 1,500 does not wobble |
| `engine:squish_tilt_damping` | The same for rocking; 0 is the same as `squish_damping` |
| `engine:squish_slow_return` | How many times slower it comes back out than it went in, in thousandths (8,000 is eight times); 0, and up to 1,000, is no slower |
| `engine:squish_firming` | The depth at which it is twice as stiff as at its surface, in thousandths of a block (the stiffness grows as the square of the depth over this); 0 is as stiff at every depth. The sag is the sag at the surface |
| `engine:squish_crumple` | The most one face pushes back with, in thousandths of 10 kN (the load a sag is stated for); 0 is no limit |

Three blocks to start with, the dev blocks of Cave (creative only):

| | depth | sag | damping | tilt damping |
|---|---|---|---|---|
| sponge | 500 | 130 | 1,500 | the same |
| rubber | 500 | 130 | 500 | the same |
| waterbed | 800 | 200 | 80 | 50 |

Three more kinds (phase 5), each one further number, all probed: **memory foam** (`slow_return`: comes back several times slower than it went in; the damper acts as hard on the
way out as that many times its number, and not on the way in), **firming** (`firming`: stiffer the deeper), and **crumple** (`crumple`: a face never pushes back harder than a
set force, so that what the block stops cannot be hit back harder than that, until the block's depth is used up and its bottom takes over). A block that says none of the three is as it was, to the bit
(`engine/physics/tests/squish.rs`, the pin of the soft scene, which did not move).

## How it works

1. The contact hook that friction uses (`engine/physics/src/bodies/surfaces.rs`) moves the solver's stop back by the block's depth, so that Rapier's own contact is only the
   hard bottom.
2. A pass, `engine/physics/src/bodies/squish.rs`, runs **before** each piece of a step and gives the solver the springs as forces. After the solver, as in the first probe,
   is wrong: the spring never feels what is stacked on a ship.

| A block of 288 t on a sheet of 36 t, on a pad: how deep (blocks), in the probe | sponge | rubber | waterbed |
|---|---|---|---|
| What the spring's own law says | 0.143 | 0.143 | 0.223 |
| Springs after the solver | 0.501 | 0.254 | 0.244 |
| Springs before the solver | 0.140 | 0.145 | 0.231 |

3. **The springs are spread over the area two things cover**, one place for each half voxel of the voxels' own grid, gathered into at most 4 by 4 for each flat contact by where
   they lie among those that are in, each as stiff as the area it stands for and put where its force really acts. The probe put them at the solver's contact points, which is wrong twice over: the solver adds points along the seams between bricks of terrain, where the
   springs then gathered and tipped a level ship over by 4 degrees; and it drops the points of a tilted face that have come out of the ground, so the springs must follow
   the tilt to where the face really leaves it.
4. Each of these was found necessary by a failure:
   - **The spring must be looked up part of a piece ahead:** `(N - 1) / 2N` of the piece's time, `N` being the solver's substeps. The force is held through all of them, and
     without this a pad with little damping gains energy: a cube let go at 3 blocks was at 37 a minute later.
   - A contact that is new must be given the push it missed (it is noticed a piece late).
   - Stiffness must be limited to what a piece can follow: stiffness times time squared over mass at most a quarter. Without it very stiff pads threw cubes about.
   - Friction must be Rapier's form (one force at the centre of pressure and a twist) and must build up a twentieth of its correction a piece; at a quarter a waterbed chattered.
5. What a contact keeps from piece to piece (its friction, whether it is new) is part of the simulation: it is visited in a fixed order. It is not copied into a contact
   ghost that is made anew: a new ghost does not know that two things touch until it has stepped once, whatever it was told, and what that costs is a bump of a hundredth
   of a block (made again every second, which is far more often than the game does it).
6. **A body on a spring sleeps only when it is slower than 0.005 voxel a second**, a tenth of Rapier's own: with Rapier's it fell asleep up to a quarter of the way short.
7. **A contact that is hard between points that all give way is hard** (a hard block under the middle of a ship whose corners are over sponge). Without this the ship sank
   through the block, since the solver has points only at the corners. Two ways to let such a ship lean into the sponge were built and left, because a ship that tipped on
   the block rocked for ever: moving the solver's points onto the block, and holding it with springs as stiff as a step can follow.

8. **What the springs push with counts toward breaking** (`bodies/breaking.rs`). The solver feels none of it, so it is added to the press of the same two things the same way,
   over the voxel faces that the springs lie on (the same places they are spread over), and with what the solver carried at the bottom. **A hit is counted over the time the
   springs take to stop it, which is how a cushion protects.** What counts goes by how the two came together: if ever faster than the safe speed (8 voxels a second) since they
   last parted, all of it; else what went into slowing them is left out (twice over, as for a hard contact), so that what is left is the weight. Without that a cushion
   made a slow landing worse than hard ground, since a spring pushes several times the weight while it stops what lands (a drop of one block: 4 to 6 times).

**A world with no squishy block moves bit for bit as it did before there were any** (`engine/physics/tests/pinned_surfaces.rs`), and the pass is not made.

## What the build measures

Tests in `engine/physics/tests/squish.rs`; the same bits on Windows and Linux. A cube of 8 t unless said. (Measured again after phase 3, 2026-12-11.)

| | Result |
|---|---|
| How far it rests in, sponge, rubber, waterbed | 0.130, 0.130, 0.200 of a block, for 0.13, 0.13 and 0.20 asked |
| Rubber under one, two and four times the standard weight on each face | 0.130, 0.261, and 0.500 (solid) |
| A ship that leans | within 3% of what the lean of springs spread under it works out to, also where one edge is out of the ground |
| Hardest push of a 1-block drop, over a tick | waterbed 3.8 times the weight, rubber 4.0, sponge 6.4, hard ground 13 |
| Sliding at 3 blocks a second | stops after 1.44 blocks on sponge, 1.31 on rubber, 1.23 on a waterbed, where it still rocks after 10 s (hard 1.63) |
| Slopes | a plate holds on sponge and rubber at 20 degrees |
| Rocking | on a waterbed a slab turns back 13 times in 10 s, on sponge once |
| Falling asleep | within 1% of the depth it would come to if it never slept (3% on a block damped four times critical); a waterbed takes up to 40 s |
| Cost, an awake ship of 4 by 2 by 4 resting | 0.12 ms a tick (hard ground 0.015; hard blocks that grip differently 0.05) |
| Cost, a hull of 20 by 6 by 20 | 0.63 ms a tick (hard 0.015; grippy 0.42: most of it is that contacts the hook is asked about are not reused) |

Breaking (phase 4; a cube of 4, which weighs 1,000 through each face a tick; the most any face of it carries, found by bisection over what a voxel takes):

| | Hard | Sponge | Rubber | Waterbed |
|---|---|---|---|---|
| Set down, or dropped 1, 3 or 5 blocks | 1,005 | 999 | 1,005 | 1,005 |
| At 8.5 voxels a second (just over the safe speed) | 140,588 | 10,770 | 4,027 | 33,906 |
| At 12 | 196,985 | 46,713 | 48,861 | 49,692 |
| At 20 (all three go to the bottom) | 324,877 | 81,039 | 81,039 | 81,039 |

A tower of 4 by 12 by 4 that has settled on rubber puts 3,016 through a face where it weighs 3,000, the springs' and the bottom's shares together. A cube that lands half on soft
and half on hard ground takes more than on hard (338,000 at 8.5), which is right: it lands on half the faces. Cost of breaking on a resting hull on rubber: 0.05 ms a tick more
for 4 by 2 by 4, 0.17 for 20 by 6 by 20 (on hard ground the larger one pays 0.4 for breaking).

Phase 5 (a cube of 2 dropped from a voxel up, rubber of depth 500 and sag 130 unless said): memory foam of 8,000 goes in as deep as rubber (0.352 both) and takes 34 ticks to come back to
within 0.02 of where it rests, where rubber takes 7; at rest it sits where rubber does. A block that firms at 600 rests at 0.125, 0.227 and 0.375 of a block under one, two and four
times the standard load, where its law says 0.125, 0.227 and 0.374 (plain: 0.13, 0.26, 0.52). A block that crumples at 1,500, under a cube that lands on it from 0.3 of a block, pushes back with
exactly 1.5 times the weight (without the limit 2.4) and goes in 0.62 of a block. Each was checked by putting the opposite fault in: foam damping the way in, or not at all; firming left out;
the limit on the spring and not the damper; the limit of a face used for each part of it.

**Tried and not needed:** a limit on how stiff a spring may be at the depth it has, as the one at the surface is (`MOST_STIFFNESS`). A cube let go from 3 blocks on a block 500 times as
stiff at its bottom as at its surface, and a light one on a block 80 times as stiff, stopped and settled without being thrown, so there is none (and no test for it, since the fault could not be shown).

## Known faults and limits

- **A ship with a hard block under it, off its middle, rests level** where a real one would lean into what is soft beside the block (item 7 above).
- A hard block under a ship more than 16 blocks across may not be found between its corners: 16 places are looked at each way.
- Through a contact ghost (two ships whose physics are apart: jointed ones near others, ships on rails) a thing rests 14 to 29% deeper than in one world, because the
  ghost has no ground in it. Hard contacts through a ghost are off too (0.027 of a block).
- A waterbed still goes to the bottom under a fall of two blocks.
- A very stiff block under a thin, light thing that carries much weight sinks too far: the stiffness limit goes by the thin thing's own mass (probe: 0.088 block where
  0.009 is right). It stays still; it is only deeper.
- The damping of rubber read about a quarter under what was asked for in the probe (0.37 for 0.5); not tuned.
- Tall, thin things fall over on soft blocks. That is what they would do.
- The dev blocks have no strength, so they do not break themselves; what stands on them can. A block with a strength and a depth breaks as any does.
- A tilted cube set down on very firm soft ground (sag 10) carried 3,900 through a face where hard ground gave 2,700: what slaps down after the edge goes in is stopped
  over a shorter time. Soft ground of Cave's dev blocks gave less than hard (1,100 to 1,800).
- Not tried: soft blocks that are not whole cubes, thinner than they are deep.
- **A crumpling block limits the spring, not the bottom:** a hit that goes deeper than the block's depth is stopped by the hard bottom as on any block, so a crumpling block wants a depth.
  Where one face of a press crumples and the rest does not, the whole spring there has no limit (the uncapped part adds infinity); not tried.
- A block that firms has its stiffness limit at its surface stiffness, and its sag is the sag at the surface.
- The generated materials' numbers (about 1 in 15 that are no metal and, the owner's choice of 2026-12-11, 1 in 80 metals: about 1 in 19 of all; depth 0.2 to 0.8 of a block, sag 0.02 to 0.4, the kinds' odds) are my choices; **not tried in a window**.

## Phases

Each ends with tests, clippy, rustfmt, a commit and a push.

1. **Built.** The data; nothing moves differently. First a pinned scene of bodies on blocks with friction and bounce. Then the four properties, carried by `Surface` to the physics. A
   brick with no squishy voxel must store nothing more. Done when the old pins hold to the bit. (The packages' pins move, as friction's declaration moved them.)
2. **Built.** The springs. `bodies/squish.rs` and the hook's stop; a squishy patch does not also get the bounce impulse. The probe's cases become tests with the numbers above as
   bounds, the energy one among them, and a pinned scene that Windows and Linux must agree on. **Ends with sponge, rubber and waterbed blocks to try in a window.**
3. **Built.** Sleep and edges. A body must not sleep while it still creeps on a spring. Contact ghosts, moving ground, joints, hard and soft under one face, thin walls and
   depths over half a block, each with a test.
4. **Built.** Breaking. The spring's push counts toward breaking: while it carries, the solver's impulses are zero, so the old rule saw nothing, and a ship on a squishy
   block was never crushed. Tests in `engine/physics/tests/breaking.rs` (weight at rest on each kind, the soft blocks themselves, springs and bottom together, slow
   landings, a hit that firm ground stops), each checked by breaking the rule on purpose.
5. **Built.** More kinds and materials. The three properties and their law (`bodies/squish.rs`: the damper, the stiffness at the depth the spring has, a limit on what a spring and its
   damper push with together), each by a test checked by breaking the rule on purpose; and some generated materials drawn squishy (below).

Phase 2 was the large one.

## Choices made here that the owner may overrule

- A block states **how far it sags under a standard weight** (10 kN on a face) and **how fast wobbles die**, not a raw stiffness and damping coefficient. More weight must sink
  further, in proportion, until the block reaches its depth. A light thing and a heavy one wobble about as many times before they settle; the heavy one sinks deeper and bobs
  more slowly.
- The spring's push counts toward breaking, so a cushion protects by spreading a hit over time and not by hiding it. **A landing slower than the safe speed counts the weight
  only**, as on hard ground (mine): the alternative, counting the spring's whole push, made a slow landing on a cushion more dangerous than on stone.
- About 1 generated material in 20 squishy (phase 5; the draw and the kinds' odds are in `games/voxunami_cave/src/materials/properties.rs`).

## The probe's code

Not in the repository: `E:\s\vx\bulk\squish_probe\` on the development machine (`probe3.patch` for the three lines it hooks in, `squish_lab_v2.rs`, the cases in
`zz_squish_stacks.rs` and `zz_squish_lab3.rs`). Every number above is from it, except hard ground's 230, which is from its first run.
