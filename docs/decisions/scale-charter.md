# The scale charter: how the game stays able to grow without limit

**Proposed (Claude, 2026-12-12), for the owner to confirm or change.** The owner's aim: the whole world space may one day hold generated galaxies and stars, galaxies billions of times larger than real ones, meta-galaxies (a galaxy whose "stars" are galaxies), and a space billions of times the observable universe, with no loading screens, and nothing built today may lock the project into small-scale thinking, **while the burden of complexity stays low**. Nothing of that is to be built now. This document is what a change must hold to so that it stays possible, and how to tell planning ahead from building too much.
Tags: **[measured]** a program was run; **[read]** from the code; **[arithmetic]** worked out from stated sizes (1 voxel = 1 metre in Cave).

## What the numbers allow

- The edge of the world is 2^120 voxels from the origin (`VOXEL_COORDINATE_MAXIMUM`, `engine/voxel_space`): 1.3 x 10^36 m, **1.5 billion observable-universe radii** (3 billion across: "billions of times the universe" fits, with 3 times to spare) **[arithmetic]**.
- Brick coordinates are within +-2^115 (a brick is 32 voxels). The type, `i128`, could hold 2^12 times more; the limit leaves room for the arithmetic of distances **[read]**.
- A **faithful meta-galaxy** (every star of a galaxy a galaxy, the same proportions; the factor is a Milky Way over a Sun, 6.8 x 10^11) is 2^109 and fits; **a second such level is 2^148 and does not** **[arithmetic]**. A looser meta-galaxy (billions of galaxies spaced as real ones are) is about 2^89.
- The wire format already takes longer integers (a length byte, up to 255 bytes: `binary_codec`), so a wider coordinate later changes the in-memory types and the octree keys, not the files **[read]** (`future-goals.md`, "A universe of 93 billion light years"). The other way to a deeper nesting is a scale on a grid or nested frames: a decision for when a second level is wanted, not before.
- Known ceilings inside the range **[read]**: a noise octave's wavelength is at most 2^56, a turned grid is exact only within 2^53 voxels of its own origin, an orbit's radius is at most 2^120 voxels and its period 2^80 seconds. A galaxy generator is therefore a different kind of function from noise (as the great rivers already are: `great_river.rs`, which spans the universe).

## The rules

1. **Existence is free; only engagement costs.** What a system costs a tick, the memory, the network and the save file must follow what is *near, seen or changed*, never what *exists*. The question for any new system: **if ten billion more of these existed and nobody was near them, would anything cost more?** The answer must be no. The rail of a body is a pure function of the world's clock (`rails-and-recipes-spec.md`), so a body can be placed when asked and not in between; this is what makes the rule possible, and it must not be given up (no integrated orbits). **Mended in part (2026-12-12):** `place_rails` placed every ship on a rail every tick whatever was near it (13.5 microseconds a circular body and 27 an elliptical one, linear in the bodies, plus a ships-times-bodies term **[measured]**, `many-bodies-options.md`). A level with nothing in it is no longer placed, its ships are not sent, and the lifecycle and the coasting leave it alone (a thousand bodies: 13.5 ms a tick to 0.25 **[measured]**); what is left is a pass over the flags of every body, about 0.1 microsecond each (a million bodies would still cost 0.1 s a tick **[calculated from the thousand]**), which a per-level index of the grids would remove, and the clients are still told of every planet of their level (step 4). The test that holds the line is `games/voxunami_cave/tests/idle_cost.rs` (a thousand bodies nobody is near cost a tick at most 0.5 ms; in the gate).
2. **The universe is a function; a world file keeps only what was changed.** Anything that can be made from a seed, an address and a generator version is made, not stored. A world with no edits has the file of an empty world, however large the generated universe. A generator answers, for any cube at any level, what *could* be in it (`DensityField::bounds`, sound bounds: `engine/terrain/src/density.rs`), so empty space costs nothing. Every generator that spans a large space must give that answer.
3. **Foundations are designed up front; content is built when something needs it.** A **door** is a number, a format, a name, a rule or a test: cheap now and costly to change after the first release, so it is decided and written down early. A **room** is a system, a renderer or content (a galaxy generator, a catalogue pipeline, a pass that draws stars): it is not built until a game needs it. Before building any item, say which it is. (This is the repository's rule "new code starts in the game that needs it" applied to scale.)
4. **A promise is kept by a test with a stand-in, not by code.** To show that something scales, build the cheapest fake of the large thing (a billion rows made from a hash; a body that is only a rail; a generator that is only bounds) and test that the cost stays flat. Do not build the real large thing to find out.
5. **The first release freezes; only additions follow.** Until it, ids, versions and formats may change for a better design (`CLAUDE.md`). After it, a generator version is a file format and a saved world keeps its generator for good, so **every generator in the first release is permanent**: release few, and ones worth keeping. Anything that should stay free to change after release lives under an `experimental:` namespace, which worlds may be told to reset. Additions (a new generator id, a new level, a new version for new worlds) are free; changes to what exists are not.
6. **Nothing may assume 128 bits, one voxel size, or one scale.** New code takes the width from the types (`VoxelCoordinate`, `BrickCoordinate`, `WorldPosition`) and the voxel size from a named constant, never from a literal, so that a wider coordinate or a scale on a grid stays a change of a few types. No new code may be added that cannot be explained without "the world is at most N metres".
7. **Each phase says what it adds to what must be carried.** A phase's last line states: the code and tests added, the seconds added to the test gate, and any **new frozen format** (yes or no). The pace of building (402,000 lines of Rust, 924 files, about 40 crates, 5,797 gate tests of about 11 minutes, in 8 weeks, counted 2026-12-12) is possible only because tests and documents keep each piece cheap to change; a phase that cannot say what it adds is too large or too vague.

## The scorecard (read every few weeks; none depends on Claude's word)

| What | How it is held |
|---|---|
| Idle cost: a world with Cosmos ticks as fast as one without | `idle_cost.rs` (in the gate); 13.5 ms a thousand bodies before step 2, 0.25 after step 3; and `lazy_levels.rs`, a count of the rails worked out, in the gate |
| Distance cost: a player at 2^100 voxels costs a tick what one at the origin does | **not yet written**: a test with a synthetic far field |
| A world with no edits is the size of an empty world however large the universe | **not yet written** |
| Gate time per thousand lines of code does not rise | `tools/test_gate.py`; compare CPU-seconds, the machine is shared |
| Every released generator has pinned samples | golden tests of generators exist; held for each new version |
| **Sameness**: twenty random places at five scales, can they be told apart? | by eye, monthly; no test can say it. Size comes from a number; variety is the hard part, and the owner's eye is the instrument |

## Planning ahead or biting off too much: four questions

1. Is it a **door** or a **room**? (Rule 3.)
2. Would changing it after the first release break saved worlds or the wire? If yes, decide it now, in writing. If no, it can wait.
3. Does its cost follow what exists or what is engaged? If what exists, fix it now. (Rule 1; this is what Cosmos showed.)
4. Can a stand-in prove it? (Rule 4.)

A door that is hard to change later and costed by what exists is planned now. Everything else waits. Signs of a phase that is too large: its result cannot be said in five lines; nobody can say what a player sees at its end; the gate time rises faster than the features.

## What the first release is for

**What the project is willing to be stuck with, not how much it holds.** The frozen foundations; a few generators worth keeping for good; one complete loop of play (ground, orbit, another body); the rest under `experimental:`. The universe beyond what is built is a promise kept by rules 1 to 6, not by content.

## Open for the owner

1. Is this the charter (the seven rules and the four questions), or what should change?
2. Is the first release defined as above (what to freeze, not how much), and should `experimental:` be a reserved namespace now?
3. Should the next step be the cost steps of `many-bodies-options.md` (a level's rails placed only while something is in it; then the engaged set), the draw distance of planets, or the generated ground (`planet_v3`)?
