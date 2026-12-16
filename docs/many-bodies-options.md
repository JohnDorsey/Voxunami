# Many bodies: what a body costs and how far bodies can be free (options, 2026-12-11)

**Status (2026-12-15): step 4 is built too** (`specs/rail-messages-spec.md`, section 11; protocol 23: a planet's rail is told to a client once and the client works its place out from the clock, a jump of the clock is a message; one client, two bodies, 1,000 ticks: 154,090 bytes before, 15,533 after; the views of two real clients are equal to the sent-every-place way after every tick). The server still places every body and scans every ship of a level, and the client places every railed ship eagerly; the engaged set and the per-level index are what is left of the server's cost, and time warp comes after. **Earlier (2026-12-14): steps 1, 2 and 3 are built** (`build-log.md`, "Many bodies, step 2", and "The rest of step 3"): a thousand bodies that nobody is near cost a tick 0.25 ms, where they cost 13.5; what is left is passes over the flags of every body (about 0.1 microsecond each), which a per-level index of the grids would remove, and step 4 (rails sent once) was not started then. The owner chose these steps and chose not to do step 6 (cheaper arithmetic) now. **Before that: options; nothing was built.** The owner asked (2026-12-11), after the level Cosmos was built and its ten bodies were found to cost every world a little: why, and how to manage or remove such costs *ahead of time*,
because the aim is **billions of stars from public astronomical data**, and the stars of other galaxies (the same level, no loading screen between a player and them) **must cost nothing**.
Tags: **[measured]** a program was run (`docs/history/spikes/cosmos/many_bodies_spike.rs`, release build, this machine); **[read]** from the code; **[inference]** mine.

## Why Cosmos costs a world that never goes there

A body of the solar system is a **ship on a rail**: a held ship with ground, whose place is a pure function of the world's clock (`rails-and-recipes-spec.md`). Every tick `ServerWorld::place_rails` goes over every
ship that is on a rail, **whatever level it is in and whoever is near it**, and works out where its rail puts it: the orbit's offset in numbers of 128 bits or more (the same bits on every machine, which a hard rule asks
for, and which makes a planet's place exact to a small fraction of a voxel at 10^12 metres), its turn, its speed, and what a planet carries. **The server does not know that nobody looks at it**, so it does what looking needs.

**[measured]** the cost is **linear in the number of bodies and not small each**:

| Bodies on rails | Circular orbits | Elliptical orbits |
|---|---|---|
| 0 | 0.004 ms a tick | 0.004 |
| 100 | 1.3 ms | 2.8 |
| 1,000 | 13.2 ms | 26.9 |
| 4,000 | 55.7 ms (a whole tick: 50) | 111 |

That is **13.5 microseconds a body for a circle and 27 for an ellipse**, in a world with no player near any of them. The arithmetic of one orbit (`Rail::state`) alone is 22 and 37 microseconds without the cache of
prepared elements, so nearly all of it is the exact placing; the bookkeeping round it (a pass over every ship, the memo) is small. **[measured]** Cosmos's ten bodies: 0.27 ms a tick.

**And it is worse with ships:** with 500 bodies and no ship a tick is 7.5 ms; with 30, 90 and 180 free ships and a walker it is 11.5, 19.6 and 31.8: **0.134 ms a ship at 500 bodies against 0.023 at one**, a term in
(ships x bodies) (what a planet carries, which planet pulls, what is near: each looks at every body for each ship, `pick_carrier`, `gravity_at`, `near_with`) **[measured; the places are read, not each timed]**.
So the cost is not one number: it is bodies, and bodies times everything that moves.

## What the aim needs

Billions of stars cannot be ships: **a body must cost nothing until something is near it or looks at it**, and what costs something must be found without going over all of them. Three facts make that possible:

1. **A rail is a function of time** (`rails-and-recipes-spec.md`: "nothing is integrated, so there is nothing to drift"). Any body can be placed when it is asked for, at any time, to the same bits; **not placing it in
   between loses nothing**. (This is the property that a game with integrated planets does not have.)
2. **Most of the universe is only looked at**, and a catalogue star seen from a light year away needs a point on the screen, not a body in the world.
3. **What a player can do to a star is nothing until they are at it**: a system need not exist until someone comes. What it *is* can be a function of its catalogue number (and the world's secret) so that it is the same
   every time it is made.

## Tiers (the design I would build toward; moderate confidence)

| Tier | What it is | Server cost | Where it is |
|---|---|---|---|
| **Catalogue** | a star or a galaxy as a row of data: place, speed, mass, kind, a number | none; streamed in tiles by level of detail to the clients that look | static files (a public catalogue made into tiles, named by hash like a pack: `pack-archive-spec.md`) |
| **Dormant body** | a body that has a record (a rail and a generator) and is placed when asked | none until asked | the world (a few hundred bytes), or made from a catalogue number |
| **Engaged body** | a body that something is near (in what it carries, in its pull's reach), or whose ancestor is | what it costs now: 13 to 27 microseconds, placed every tick | placed ships |

A body is **engaged** when a ship, a player or an item is within its sphere (the one that it carries, `sphere_of`, or the one it pulls inside, **which no body has today: see "What the engaged set needs first"**), and so is every body it goes round up to the root (a moon's place needs its
planet's and the star's). Everything else is dormant: its place is worked out when something asks (a command, a script, a map) and not otherwise. **Promotion** (catalogue to dormant: a star's system is generated from its
number the first time a player is near enough to matter, and dropped when they leave, keeping only what players changed) is the same idea one tier up. The galaxies are frames: a galaxy is a body with a rail (its
motion) and the stars in it are catalogue rows in its frame, so a galaxy that moves moves them all by one evaluation.

## What the engaged set needs first (found 2026-12-16)

The tiers above speak of a sphere that a body "pulls inside". **There is no such sphere** (a mistake of this document): `ServerWorld::gravity_at` adds the pull of every ship of the level that weighs at least what pulls (1e19 kg in Cave), however far it is. So a body that heavy cannot be left unplaced while anything in its level falls.

**[measured]** (a throwaway probe, not kept) in Cosmos, 100 m above the Earth, when the world is new: the Sun pulls 6.1e-3 m/s^2 (left out for what the Earth carries), the Earth 9.8, the Moon 3.1e-5, Jupiter 2.7e-7, Saturn 2.3e-8, Venus 1.1e-8, and Uranus, Mars, Mercury and Neptune less than 1e-9. With 1,000 bodies in a level that has a walker a tick costs 13.7 ms (release), 11.3 of them the placing; bodies heavy enough to pull add 0.2.

Ways to go:

1. **A floor under the pull** (the one I would take if the set is built): a body must pull only where its pull is at least a floor, a server setting. With a floor of 1e-6 m/s^2 only the Sun, the Earth and the Moon pull at the Earth, the Sun reaches 1.15e13 m (past Neptune) and Jupiter 3.6e11 m. What a planet carries would be the more right for it, because the planet itself, on its rail, does not fall toward the others. A drifting ship that is not on a rail would miss at most 3.7 km a day for each pull left out **[calculated]**; a ship on a coasting rail feels one body already **[read]**.
2. **Every pull kept**: only bodies lighter than what pulls can sleep (asteroids, rubble), and Cosmos gains nothing.
3. Place the far bodies cheaply and not exactly. That is step 6, which the owner set aside.

The rest of the work is the same for 1 and 2: how far from what it goes round each rail can reach, so that a sleeping body need not be placed to be ruled out, and every pass over the ships must leave the sleeping ones out (gravity, carrying, what is near, the ships' views, the bodies' plugin, the lifecycle). **What it would save today:** in Cosmos, nine bodies at 13 to 27 microseconds, 0.1 to 0.25 ms of a tick of 50 **[calculated]**. It pays where one level has hundreds of bodies, which no content has.

## The costs, one by one, and what removes each

| Cost | Why | Remedy | Size |
|---|---|---|---|
| **A level nobody is in is placed every tick** (Cosmos in a world that stays in Mini Cosmos: 0.27 ms) | `place_rails` goes over all grids | **place a level's rails only while something is in it** (a player, an item, a ship); place them all at once, exactly, when something comes (a pure function: nothing is lost). Reads of a far planet's place go through one accessor that places it if it is stale | **S to M**: the 155 places that read `.pose` of the server and the plugin must each be looked at; the arrival and `/tp` need the place at the time they ask |
| **Bodies nobody is near in a level that has players** (the planets of Cosmos while a player is at the Earth: Neptune is placed every tick) | the same | **engaged set**: place only bodies with something in their sphere and their ancestors; the rest are dormant | **M**: needs the index below, and a rule for what "asks" (clients, scripts, commands) |
| **Finding what is near what** (ships x bodies: `pick_carrier`, `gravity_at`, `near_with`, `planet_near`) | each scans every grid | **a spatial index of spheres** (an octree of the bodies' spheres of influence, in the level's i128 bricks; a system is one node whose sphere holds its moons and a query descends only where it lands). Cost then goes with what is near, not with what exists | **M to L**; the pulls and the carrying already use spheres, so the rule is there, the index is not |
| **The poses of planets told to every client every tick** (a planet's place is a message each tick: `rails-and-recipes-spec.md`, "the wire") | the server is the only one who knows the place | **tell the client the rail once** and let it work the place out from the world's clock (it is the same function of the same numbers; the client's view comes from the server's messages, so the rail is a message). Then a dormant body costs the network nothing either | **M**: whether the client has this arithmetic already was not looked at; the exactness at 10^12 m must be shown on the client |
| **13 to 27 microseconds a body** | exact arithmetic of 128+ bits | cheaper where it need not be exact: a far body drawn from a client needs an `f64` offset from the camera; the exact place is for the bodies that engage. A circle's turn as an exact angle step. **2 to 5 times, at most; it does not change the order** | **S to M**; last, and measured first |
| **Bodies in the world file** (each a ship with a section and a generator recipe) | a world file holds what the world has | dormant and catalogue bodies are **not in it**: a star's system is made from its number, and the file keeps what was changed there (as a planet keeps only the bricks that were edited) | **M**: a recipe family named by catalogue and number, so that a generator needs no entry until it is edited |
| **Stars drawn** (the renderer draws voxel nodes) | there is no star as a point | a **point-sprite pass** fed by catalogue tiles chosen by magnitude and distance (what the sky maps of Gaia do); a far galaxy is a few points or a sprite until the camera enters it. Planets and moons that are engaged are drawn as now | **L**, and its own spec |

## Order I would go in (each step measured and kept by a test)

1. **A cost test that holds the line**: a test that a thousand dormant bodies cost the tick under 0.1 ms, which fails now (13 ms) and is what each step below is for.
2. **Place a level's rails only while something is in it** (removes the Cosmos tax; the smallest step, and the accessor it needs is the one the rest needs).
3. **The engaged set and the spatial index**, with the cost of ships times bodies gone; measured with the spike's scenes (500 bodies and 180 ships: 31.8 ms to under 2).
4. **Rails to the clients once.**
5. **The catalogue and promotion**: a spec of its own (the format of a tile, which public catalogues, how a system is made from a number, the frames of galaxies), with a prototype on a real catalogue (Gaia has about
   1.8 billion stars) and the cost of a view, before any of it is built into the server.
6. **The arithmetic**, if the steps above leave it as the cost.

Steps 2 to 4 also make **time warp** free for the unengaged (a jump in the clock), which the solar system wants anyway.

## What I do not know

- **How much of the 155 readers of a pose are of planets**: the accessor's size is a guess until each is read. **[inference]** a good share are of ships, which are not dormant.
- **Whether a client can work a body's place out to the exactness the map and the carrying need** at 10^12 m and beyond in its own numbers: the server's are 128 bits and more. **Probed 2026-12-15 (`engine/world_storage/tests/rail_on_a_client.rs`, which fails if a client is a tick off or a rail a bit off): yes, because it is the same function.** The client crate already depends on `world_storage`, where `Rail` and `WorldData::put_ships_on_their_rails` live (and so on `wide_kepler`; no client code calls them yet). A world rebuilt from nothing but the rails as `encode_rail`/`decode_rail` carry them, with no memory of an earlier tick, puts five bodies (a planet, its moon, a far planet at 4.5e12 m, a body at 3e20 m, and a moon of it) bit for bit where the server's world puts them, at nine times from tick 0 to 10^18. Cost measured in release on the shared machine: 15 to 36 microseconds a body, so a client that has just joined pays what the server pays now. **What is still open**: the client has `ticks_per_second` and `world_clock` (the Welcome, and one added for each tick), but a jump in the clock (time warp) is a message that does not exist; the wire message for a rail; which bodies a client is told of; and that the client's drawing and carrying work from a pose it works out itself.
- **Which catalogues**, and what a star's system should be made of when only the star is known (planets are not in Gaia): drawn from the star's kind and number, so the same each time. This is a design of its own and
  the owner's taste.
- **What other galaxies' stars are**: public catalogues of other galaxies' stars are few (resolved stars of the nearest, and no single stars beyond some tens of millions of light years): most of a far galaxy is a
  density to draw from, and **generated** stars in it (from a number, in a frame) would be the honest version. Stated plainly so that "based on publicly available data" is understood to stop at the catalogues' edge.

## Questions for the owner

1. **Steps 1 and 2 first** (the test, and no placing for a level nobody is in), then 3? They are small, they remove today's tax, and they do not decide the catalogue.
2. **Is a star's system generated from its number** (the same for everyone, in every world) or is it part of the world's secret like the materials? (Both are a function of the number; the first is public and the same in
   every world.)
3. **Should far galaxies' stars be generated** when no catalogue has them, as above?
4. **A floor under the pull** ("What the engaged set needs first"): yes, and how high? Or every pull kept, and only light bodies ever sleep?
