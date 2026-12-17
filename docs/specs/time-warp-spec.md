# Time warp (design draft, 2026-12-16; **nothing built; the owner and I are working the experience out first**)

Step after step 4 of `many-bodies-options.md` (rails told to clients once, `rail-messages-spec.md`). The owner (2026-12-16) wants: the date set to anything; the rate at which time
advances for rails changed; ships in atmospheres or landed **not** to have their motion affected; later, depending on server settings, a warp that stops for everyone when one player
enters an atmosphere, or a player who goes on in regular time while the others warp; players on planets to see the universe move quickly while their own physics is unaffected; crops
to grow quickly before their eyes while dropped items do not vanish faster (item expiry is a performance feature, not a copy of anything real). Labels: **[verified]** I read it in the
code or ran it; **[belief]** I reason it; **[mine]** a choice of mine, for the owner to change.

## 1. What is true in the code today

- **[verified] One clock does two jobs.** `WorldData::clock` (whole ticks since the world was made, saved as `engine:clock`) is the time that rails and the sun are a function of
  (`RailTime::of_tick(clock, ticks_per_second)`; `sun.rs`: `clock % day_ticks`), **and** it is the `now` of the plugin host: bans and mutes (`perm_words.rs`: `until - world_tick()`), forms,
  shared commands, script timers (about 30 call sites in `engine/plugin_host`). A warp that moved this number would expire every ban and timer at once.
- **[verified] Nothing moves it but one a tick.** `Server::step` calls `advance_clock(1)`; `set_clock` only when a world is prepared. `WorldClockSet` (protocol 23) exists so that a client is told of a jump; **no
  command or rate exists**.
- **[verified] A planet carries by displacement, not by turn.** `ServerWorld::carry` moves a carried entity or ship by the planet's change of *position*; a planet that only spins has no
  displacement, so nothing is carried by its spin (the Cosmos spec's question 4 says the same: a player arrives at the pole "where there is no turn of the planet to carry them"; a launch
  east from the equator "starts with 465 m/s of the Earth's spin" is a wish, not what the code does **[belief: read, not run]**). At a warp of 1,000 the ground of the Earth would go at 465 km/s under a
  standing player. So **a warp for landed players needs the carrying to turn what it carries with the planet**; that is a change to the game at 1x too.
- **[verified] What a planet carries**: what is inside its sphere (1.5 times the reach of its ground, at most the reach plus 120 km); the carried are simulated in a frame that goes with the planet, so
  their own physics does not see the planet's speed. This is the "unaffected" the owner asks for, **and its edge is that sphere, not the top of the air** (question 5).
- **[verified] A free ship alone for `QUIET_SECONDS` = 1 s is put on a coasting rail** (an orbit from its place and speed); a disturbed one is taken off. A ship on a rail is a function of the
  clock, so it **will** warp; a ship under thrust is on no rail and, outside every sphere, is carried by nothing.
- **[verified] Crops and item expiry do not exist in the code** (I searched the games for them); they are features to come, so the split below is made for the first of them.
- **[belief, not measured] The Cosmos rails are two-body fits** (`tools/make_cosmos_bodies.py`: elements at one epoch, no perturbations), so far from that epoch the planets, and above all the Moon,
  drift from the real sky. The engine will place a body at any date; whether the sky matches history is a different claim (question 9). I have not yet checked which instant clock 0 is in Cosmos.

## 2. The model [mine]

**Two times.**

| | Play time | Universe time |
|---|---|---|
| What it is | whole ticks the server has run; never set, never faster | the time rails and the sun are a function of |
| Moves | one a tick, always | `rate` a tick; can be set to a date |
| Type | `u64`, saved as now (`engine:clock`) | signed (so the past can be reached), saved in a new section |
| Used by | physics, bans, mutes, forms, timers, scripts, item expiry, cooldowns, fuel, health | rails (planets, moons, coasting ships), the sun and sky, crops and growth, weather, anything that models nature |

**The rule for which**: a process that models *nature* (orbits, light, growth, decay, weather) runs in universe time; one that models a *player's action or the server's housekeeping*
(cooldowns, expiry, fuel, crafting, a furnace) runs in play time. A block or entity type may say otherwise in its data. **A process that is a function of a time it was started at (a crop's `planted_at`)
needs no work per tick and grows while nobody is there**, the same principle as the rails ("existence is free, only engagement costs"). That is also why it needs the third number in question 2.

**What is affected.** Everything on a rail moves with universe time. Everything **carried** by a planet (inside its sphere), landed or in the air, is in the planet's frame and runs in play time, **including
the planet's turn** (needs the turning carry of section 1). A free body that is on no rail and carried by nothing (a ship under thrust in open space, a player outside it, a dropped item out there) **has nothing to be unaffected by and would be left behind by the
planets**: so a warp must settle or refuse (question 4).

**Cost [belief]**: nothing per tick beyond today's placing: a rail is an exact function of the time, so a rate is as cheap as 1; the client needs the rate to add that much a tick (a message once, not
`WorldClockSet` every tick). A **jump** of any size is one placing.

**Messages [mine]**: `Welcome` and `WorldClockSet` keep meaning "universe time" (they are what the client places rails by); a rate is told when it changes and in the welcome; protocol 24.

## 3. Walking through it (what a player sees)

1. **Standing on the Earth, warp 1,000.** Nothing under the feet moves. The Sun crosses the sky in 1.2 s of a 1,200 s day (**the strobe**: question 7), the stars turn, the Moon is seen to move, a crop planted a minute ago is
   ripe. A thrown item flies at its normal speed; an item on the ground still has its normal time left.
2. **In orbit at 100 km, warp 1,000.** The ship is inside the Earth's sphere: it is carried, its orbit **does not** speed up, though the Moon's does. A player who expects to skip an orbit must first go above the sphere, where the ship
   is put on a rail (question 5).
3. **Thrusting in open space.** The planets would go away from it. [mine] The warp **will not start**, and says whose ship holds it ("Ada's ship is under thrust"); engines **must** be off, and after 1 s the ship is settled onto a rail and the warp goes.
4. **Set the date a year ahead with a ship at rest in open space.** The server settles it onto a rail first (it already knows how); the ship goes on its orbit and the Earth is where a year puts it. A ship that cannot be settled (it would be inside something)
   **must** stop the jump, and the jump says why.
5. **A player joins during a warp.** The welcome tells the universe time and the rate; nothing else differs.
6. **A second player on the ground while the first warps from orbit.** The ground player sees what 1 shows; nobody is stopped. This is what needs no special machinery: it falls out of the model.

## 4. What the owner's "later" options need

- **Stop the warp for everyone when one player enters an atmosphere [mine: cheap]**: a server setting; the rate is held at 1 while any player is carried by a planet (or inside an atmosphere). It is a rule about the rate, not new machinery.
- **That player goes on in regular time while everyone else warps [mine: hard, and I advise against it]**: there is one Earth. Its place is a function of one time, so two players cannot both see it at their own time, and
  a ship on a rail (universe time) would be in two places. What can be had is (a) a **visual** choice for the ground player (the client draws the sky and the sun at the rate it chooses) which does not move the Earth and disagrees with
  what grows; (b) a **time bubble**: a planet and what it carries given a time of their own (the Earth at 1x while the rest warps), which makes the Earth fall behind the other planets and jump to catch up when the bubble ends. (b) needs its own design (what
  the other players see of the Earth) and I would not start it until the owner has seen the warp without it.

## 5. Order of building [mine] (each: tests first, the checks, a commit)

1. **Split the clocks with no change in behaviour**: `universe_time()` beside the clock, equal to it at rate 1; every rail, sun and client reader moves to it, the plugin host stays on play time. Tests lock the current behaviour first (the end-to-end
   rails test, `sun_view_tests`, the permission tests), and a test that a ban does not expire when universe time jumps.
2. **Rate and date on the server and the client**: the rate, the message (protocol 24), saving, the welcome; `/time` (rate, set, skip) behind a permission; settle-then-refuse; the end-to-end test with a landed player and a jump of a year **(the landed player's place against the ground must be the same bits before and after)**.
3. **The turning carry** (its own phase: it changes 1x, so it has its own questions).
4. **The sky at a high rate** (client only).
5. **Policies** (stop on atmosphere, who may warp) as server settings.

## 6. Questions for the owner

1. **The rule of section 2**: nature in universe time, a player's action and housekeeping in play time; a type may say otherwise. Is a furnace smelting while the world warps a process of nature (it goes fast) or of the player (it does not)? [mine: play time; a type may opt in.]
2. **What "set the date" does to growth.** If the date goes **back**, a crop planted in "the future" must not un-grow. [mine: three numbers: the *sky date* (set freely, forward or back), and an *elapsed time* that only goes forward (what growth and decay are a function of); a warp or a date set forward advances both, a date set back moves only the sky.] Does the owner want setting the date back to change only the sky?
3. **Rates.** [mine: integers: 0 (pause), 1, 10, 100, 1,000, 10,000, 100,000, 1,000,000, no reverse, no slower than 1 except the pause; the cap a server setting.] Is a slow motion (a half) wanted? It would need the clock in finer units.
4. **What holds a warp back.** [mine: a free thing carried by nothing and on no rail (a thrusting ship, a player outside a ship in open space, a ship that cannot settle) holds it at 1x and the player is told by name; things quiet for 1 s are settled onto rails automatically.] Or: the warp should go on and leave them, which throws a pilot away from every planet?
5. **Where "unaffected" ends.** Today the edge is the carrying sphere (up to 120 km above the ground), so a low orbit does not speed up. Is that right, or should the edge be the top of the air, with the orbit above it sped (a ship in a low orbit would then have to be put on a rail as the ones above are)? And **should a planet's turn carry what stands on it at 1x too** (a standing player rotates with the ground, a launch east gets the 465 m/s)? That is the change in section 1 and it is the owner's to decide, because it changes how every launch feels.
6. **Multiplayer v1.** [mine: one universe time and one rate for the world, set by operators; nobody is stopped; the two "later" options of section 4 are settings added afterwards, the first soon, the second not before the warp has been seen.] Agreed?
7. **The sky at a high rate.** At 1,000 a day lasts 1.2 s: the sun and the light would strobe, which is a photosensitivity hazard. [mine: the picture is never to cycle faster than once in a few seconds; above that the sun is smeared into its arc, the sky holds a steady twilight and the stars become trails (a time-lapse); the limit is a client setting, with an off.] What should a fast day look like?
8. **Saving and joining.** [mine: universe time is saved; the rate is not (a world loaded after a save made at 1,000 starts at 1); a joiner is told the rate in the welcome.]
9. **Dates.** [mine: a proleptic Gregorian date in Terrestrial Time, the clock's zero given a date by the level; the display says the date and the rate; I will compare Cosmos with a published ephemeris (JPL Horizons) before the owner is told the sky is right at a distant date, and will say how far it drifts.] Is a historical date (1969) a promise or only a way to set a number?
10. **Telling the player.** [mine: always on the screen while the rate is not 1 (date, rate, who set it); a chat line at every change naming the operator; the same to a recording.] Anything more?
11. **Who may warp.** [mine: a permission (`engine:time`), operators by default, so that one player cannot grow every crop on a server; a ship's own control later, by the same permission.]
