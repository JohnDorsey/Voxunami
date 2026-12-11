# Squishy blocks

**A plan, 2026-12-10. Nothing is built.** The owner asked whether some blocks can be squishy (other things sink into them), for some materials only, with no cost to ships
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

Three blocks to start with (the numbers are the ones probed):

| | depth | sag | damping | tilt damping |
|---|---|---|---|---|
| sponge | 500 | 130 | 1,500 | the same |
| rubber | 500 | 130 | 500 | the same |
| waterbed | 500 | 200 | 80 | 50 |

Phase 5 adds three more kinds, each one further number, all probed: **memory foam** (comes back several times slower than it went in), **firming** (stiffer the deeper), and
**crumple** (never pushes harder than a set force, so a hit cannot exceed it).

## How it must work

1. The contact hook that friction uses (`engine/physics/src/bodies/surfaces.rs`) moves the solver's stop back by the block's depth, so that Rapier's own contact is only the
   hard bottom.
2. A new pass, `bodies/squish.rs`, must run **before** each piece of a step and give the solver the springs as forces. After the solver, as in the first probe, is wrong: the
   spring never feels what is stacked on a ship.

| A block of 288 t on a sheet of 36 t, on a pad: how deep (blocks) | sponge | rubber | waterbed |
|---|---|---|---|
| What the spring's own law says | 0.143 | 0.143 | 0.223 |
| Springs after the solver | 0.501 | 0.254 | 0.244 |
| Springs before the solver | 0.140 | 0.145 | 0.231 |

3. Each of these was found necessary by a failure:
   - **The spring must be looked up part of a piece ahead:** `(N - 1) / 2N` of the piece's time, `N` being the solver's substeps. The force is held through all of them, and
     without this a pad with little damping gains energy: a cube let go at 3 blocks was at 37 a minute later.
   - A contact that is new must be given the push it missed (it is noticed a piece late).
   - Stiffness must be limited to what a piece can follow: stiffness times time squared over mass at most a quarter. Without it very stiff pads threw cubes about.
   - Friction must be Rapier's form (one force at the centre of pressure and a twist) and must build up a twentieth of its correction a piece; at a quarter a waterbed chattered.
   - Stiffness must be by the area that touches (voxel faces, as breaking counts them) shared among a patch's points: a pad that assumes the wrong number of points sags
     double.
4. What a patch keeps from piece to piece (its friction, whether it is new) is part of the simulation: it must be visited in a fixed order and copied with a world that is
   copied (the contact ghost).

**A world with no squishy block must move bit for bit as it does now,** and the pass must not be made (a count of the bricks that have one, kept as bricks change).

## What the probe measured

A ship of 8 t on four contact points unless said; rubber unless said.

| | Result |
|---|---|
| Rest depth, one ship; two ships with the soft contact between them | within 4% of the spring's law |
| Stacks of 2 and 4 on a pad | within 7% |
| One end of a ship on soft ground, the other on hard | within 3%, settles and sleeps |
| Peak force of a 1-block drop | 4.0 times the weight (sponge 9.2, waterbed 3.6; hard ground about 230) |
| Sliding at 3 blocks a second | stops after 1.27 blocks (hard 1.38); on a waterbed 0.88, and it hops about 0.6 |
| Slopes | holds at 28 degrees, creeps 0.2 block in 3 s at 32 (hard ground holds 34); two stacked ships hold at 28 |
| No damping at all | the bounce slowly dies: it gains no energy |
| Cost | 0.035 ms a tick more for a small ship on a pad, 0.02 for a hull of 20 by 6 by 20 |
| The same run twice | the same bits (Windows only; Linux not run) |

## Known faults and limits

- **A very stiff block under a thin, light thing that carries much weight sinks too far:** the stiffness limit goes by the thin thing's own mass. The worst case run (the heavy
  block on the sheet, stiffest pad) sank 0.088 block where 0.009 is right. It stays still; it is only deeper.
- The damping of rubber reads about a quarter under what was asked for (0.37 for 0.5). Phase 2 tunes it against tests.
- Tall, thin things fall over on soft blocks. That is what they would do.
- A body can fall asleep a few percent from its rest depth (phase 3).
- Not probed: planet ground, the edge of a pad, hard and soft blocks under one flat face, joints, the contact ghost, depths over half a block on thin walls.

## Phases

Each ends with tests, clippy, rustfmt, a commit and a push.

1. **The data; nothing moves differently.** First a pinned scene of bodies on blocks with friction and bounce. Then the four properties, carried by `Surface` to the physics. A
   brick with no squishy voxel must store nothing more. Done when the old pins hold to the bit. (The packages' pins move, as friction's declaration moved them.)
2. **The springs.** `bodies/squish.rs` and the hook's stop; a squishy patch does not also get the bounce impulse. The probe's cases become tests with the numbers above as
   bounds, the energy one among them, and a pinned scene that Windows and Linux must agree on. **Ends with sponge, rubber and waterbed blocks to try in a window.**
3. **Sleep and edges.** A body must not sleep while it still creeps on a spring. Then everything under "not probed", each a test; anything that cannot be made right is brought
   to the owner.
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
