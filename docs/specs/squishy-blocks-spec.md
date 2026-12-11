# Squishy blocks

**Phases 1 and 2 are built (2026-12-10); 3 to 5 are not.** To try it: a creative world has the blocks `dev_sponge`, `dev_rubber` and `dev_waterbed`; build a pad of them,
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
| `engine:squish_depth` | How far it can be pushed in before it is solid, in thousandths of a block (at most 500 until phase 3 has tried deeper) |
| `engine:squish_sag` | How far one face sinks under one block of water resting on it on the planet (10 kN), in thousandths of a block: smaller is firmer |
| `engine:squish_damping` | How fast bouncing dies, in thousandths of critical damping: 80 wobbles for seconds, 1,500 does not wobble |
| `engine:squish_tilt_damping` | The same for rocking; 0 is the same as `squish_damping` |

Three blocks to start with, the dev blocks of Cave (creative only):

| | depth | sag | damping | tilt damping |
|---|---|---|---|---|
| sponge | 500 | 130 | 1,500 | the same |
| rubber | 500 | 130 | 500 | the same |
| waterbed | 500 | 200 | 80 | 50 |

Phase 5 adds three more kinds, each one further number, all probed: **memory foam** (comes back several times slower than it went in), **firming** (stiffer the deeper), and
**crumple** (never pushes harder than a set force, so a hit cannot exceed it).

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

3. **The springs are spread over the area two things cover**, about one place every half voxel, gathered into at most 4 by 4 for each flat contact, each as stiff as the area
   it stands for. The probe put them at the solver's contact points, which is wrong twice over: the solver adds points along the seams between bricks of terrain, where the
   springs then gathered and tipped a level ship over by 4 degrees; and it drops the points of a tilted face that have come out of the ground, so the springs must follow
   the tilt to where the face really leaves it.
4. Each of these was found necessary by a failure:
   - **The spring must be looked up part of a piece ahead:** `(N - 1) / 2N` of the piece's time, `N` being the solver's substeps. The force is held through all of them, and
     without this a pad with little damping gains energy: a cube let go at 3 blocks was at 37 a minute later.
   - A contact that is new must be given the push it missed (it is noticed a piece late).
   - Stiffness must be limited to what a piece can follow: stiffness times time squared over mass at most a quarter. Without it very stiff pads threw cubes about.
   - Friction must be Rapier's form (one force at the centre of pressure and a twist) and must build up a twentieth of its correction a piece; at a quarter a waterbed chattered.
5. What a contact keeps from piece to piece (its friction, whether it is new) is part of the simulation: it is visited in a fixed order. It is **not yet** copied with a
   world that is copied (the contact ghost: phase 3).

**A world with no squishy block moves bit for bit as it did before there were any** (`engine/physics/tests/pinned_surfaces.rs`), and the pass is not made.

## What the build measures

Tests in `engine/physics/tests/squish.rs`; the same bits on Windows and Linux. A cube of 8 t unless said.

| | Result |
|---|---|
| How far it rests in, sponge, rubber, waterbed | 0.125, 0.127, 0.203 of a block, for 0.13, 0.13 and 0.20 asked |
| Rubber under one, two and four times the standard weight on each face | 0.127, 0.253, and 0.500 (solid) |
| A ship that leans | within 3% of what the lean of springs spread under it works out to, also where one edge is out of the ground |
| Hardest push of a 1-block drop, over a tick | rubber 4.0 times the weight, sponge 6.4, hard ground 13, **waterbed 12.5: it goes to the bottom** |
| Sliding at 3 blocks a second | stops after 1.46 blocks on sponge, 1.28 on rubber, 1.44 on a waterbed (hard 1.63) |
| Slopes | a plate holds on all three at 28 degrees |
| Rocking | on a waterbed a slab turns back 12 times in 10 s, on sponge once |
| Cost, an awake ship of 4 by 2 by 4 resting | 0.11 ms a tick (hard ground 0.015; hard blocks that grip differently 0.05) |
| Cost, a hull of 20 by 6 by 20 | 0.55 ms a tick (hard 0.015; grippy 0.41: most of it is that contacts the hook is asked about are not reused) |

## Known faults and limits

- **The waterbed is shallow for how soft it is.** It rests 0.2 in and has 0.5 before it is solid, so a ship that drops a block onto it hits the bottom as hard as it would
  hit hard ground. A firmer one, or a deeper one (phase 3), would not.
- A body can fall asleep a few percent from its rest depth, and one that rocks very slowly can fall asleep where it turns (phase 3).
- A very stiff block under a thin, light thing that carries much weight sinks too far: the stiffness limit goes by the thin thing's own mass (probe: 0.088 block where
  0.009 is right). It stays still; it is only deeper.
- The damping of rubber read about a quarter under what was asked for in the probe (0.37 for 0.5); not tuned.
- Tall, thin things fall over on soft blocks. That is what they would do.
- A block that breaks under weight does not yet break through a spring (phase 4).
- Not tried: planet ground, hard and soft blocks under one flat face, joints, the contact ghost, depths over half a block on thin walls.

## Phases

Each ends with tests, clippy, rustfmt, a commit and a push.

1. **Built.** The data; nothing moves differently. First a pinned scene of bodies on blocks with friction and bounce. Then the four properties, carried by `Surface` to the physics. A
   brick with no squishy voxel must store nothing more. Done when the old pins hold to the bit. (The packages' pins move, as friction's declaration moved them.)
2. **Built.** The springs. `bodies/squish.rs` and the hook's stop; a squishy patch does not also get the bounce impulse. The probe's cases become tests with the numbers above as
   bounds, the energy one among them, and a pinned scene that Windows and Linux must agree on. **Ends with sponge, rubber and waterbed blocks to try in a window.**
3. **Sleep and edges.** A body must not sleep while it still creeps on a spring. What a contact keeps must go with a copy of the world. Then everything under "not tried",
   each a test; anything that cannot be made right is brought to the owner.
4. **Breaking.** The spring's push must count toward breaking: while it carries, the solver's impulses are zero, so today's rule would see nothing, and a ship on a squishy
   block would never be crushed.
5. **More kinds and materials.** Memory foam, firming and crumple; some generated materials drawn squishy.

Phase 2 is the large one. Phase 3 is where surprises are likeliest.

## Choices made here that the owner may overrule

- A block states **how far it sags under a standard weight** (10 kN on a face) and **how fast wobbles die**, not a raw stiffness and damping coefficient. More weight must sink
  further, in proportion, until the block reaches its depth. A light thing and a heavy one wobble about as many times before they settle; the heavy one sinks deeper and bobs
  more slowly.
- The spring's push counts toward breaking, so a cushion protects by spreading a hit over time and not by hiding it.
- About 1 generated material in 20 squishy (phase 5).

## The probe's code

Not in the repository: `E:\s\vx\bulk\squish_probe\` on the development machine (`probe3.patch` for the three lines it hooks in, `squish_lab_v2.rs`, the cases in
`zz_squish_stacks.rs` and `zz_squish_lab3.rs`). Every number above is from it, except hard ground's 230, which is from its first run.
