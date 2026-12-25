# The level Cosmos: the real solar system (2026-12-11)

**Built (phase 1, 2026-12-11).** The owner asked (2026-12-11) for a more permanent test level, **Cosmos**, with full-size planets based directly on those of our solar system, with approximate terrain heights
that match real life, no new hard-coded materials (water and the like: the materials are the generated ones), and the gas giants solid. Its purpose is rocket testing, orbits and the map. The level that
players start in and that was the test level until now is **Mini Cosmos** (`voxunami_cave:mini_cosmos`, its planet is 1 percent of the Earth's); it is not changed. Tags: **[measured]** a program was run;
**[read]** from the code; **[agent]** a research agent's reading of a source I did not open; **[mine]** a choice of mine, the owner's to overrule.

## What a new world has

A new world has three levels: Mini Cosmos (where players start), the overworld, and **Cosmos** (`voxunami_cave:cosmos`, third). `/level go cosmos` takes a player to the equator of the Earth at longitude 0, standing on
its ground. Cosmos has no ground of its own (air, `voxunami_cave:empty_v1`: no great river, which is a hard-coded water), no pull of its own, and **it is lit from the Sun that is a body in
it** (below, "The Sun's light"). A world saved before the level existed loads without it: make a new world.

Ten bodies, each a planet of Cave's own data (`games/voxunami_cave/data/bodies/cosmos_*.json`), on a rail, held. They are the **last** ships of a new world (after the home planet, which is ship 0, and the bodies of any
pack: `PackageSpec::late_builtin_bodies`, so that the numbers of the ships of a pack's bodies, and of the first ship a test makes, are what they were before there was a solar system), in the order of what goes round
what:

| Body | Mean radius | Surface pull (GM/r²) | Spin (day) | Goes round | Year |
|---|---|---|---|---|---|
| Sun | 695,700 km | 274.2 m/s² | 25.38 d | (at the origin of the level) | |
| Mercury | 2,439.4 km | 3.70 | 58.65 d | the Sun | 87.97 d |
| Venus | 6,051.8 km | 8.87 | 243.0 d, backward | the Sun | 224.7 d |
| Earth | 6,371 km | 9.82 | 23.93 h | the Sun | 365.26 d |
| Moon | 1,737.4 km | 1.62 | 27.32 d | the Earth | 27.32 d |
| Mars | 3,389.5 km | 3.73 | 24.62 h | the Sun | 686.98 d |
| Jupiter | 69,911 km | 25.92 | 9.925 h | the Sun | 11.86 y |
| Saturn | 58,232 km | 11.19 | 10.66 h | the Sun | 29.46 y |
| Uranus | 25,362 km | 9.01 | 17.24 h, backward | the Sun | 84.0 y |
| Neptune | 24,622 km | 11.27 | 15.97 h | the Sun | 164.8 y |

**Not in it:** Pluto and the dwarf planets, the moons of the other planets, rings, the asteroids and the comets; the Sun is here because every orbit is round it, and the Moon because an orbit round a planet
that goes round a star is what a ship has to be tried in. **[mine]** (The owner said planets.)

## The data, and where each number comes from

`tools/make_cosmos_bodies.py` holds the table and writes the ten files (`--check` says whether the files are what the table makes; `tests/cosmos_level.rs` runs it where there is Python). **The table is the source; the files are not edited.**
Every number was read by a research agent from a primary file **[agent]**: the GM of each body from NAIF's `gm_de440.tpc` (DE440, the planet alone); radii and poles and turns from the IAU's report of 2015
(Archinal et al. 2018, Tables 1 to 5, checked against NAIF's `pck00011.tpc`); orbits from JPL's *Keplerian elements for approximate positions, 1800 AD to 2050 AD* (Table 1, mean ecliptic and equinox of J2000);
the Moon's from Meeus's mean elements (a table of the agent's reading of JPL D-32296 and a port of Meeus's code; the book itself was not read); heights from MESSENGER (Mercury, the global model of 2016),
Magellan (Venus), the sea (Earth), LOLA (the Moon: Smith et al. 2017) and MOLA (Mars). The full JSON of the agent is in the history of this session only; the sources are named here.

- **Mass** is GM over the game's G (6.674e-11, the pull strength of the game, not the CODATA value), so the pull the game works out is the real GM, and a ship's orbit is the real one. The masses come out within 3e-5 of the
  catalogued ones.
- **Time:** tick 0 of a world is **J2000** (2000-01-01 12:00 TT). The elements are the table's at that epoch, and the ellipse of a rail goes round at a steady rate. **Since 2026-12-22 the planets and the Moon are not placed by
  it but by a computed series** (VSOP87A and ELP2000-82B, trimmed: `tools/make_series.py`, `tools/data/series/`; `specs/time-warp-spec.md` sections 5 and 13), within 0.03 degrees from 3000 BC to 3000 AD; the ellipse says how large the path is and how long it takes. The planets' years are Kepler's from the Sun's mass alone, so within 0.07 percent of the real ones (JPL's fit puts Neptune's year 0.064 percent long and Uranus's
  0.049); the Moon's month is the Earth's mass alone makes of it, **27.45 days against the real 27.32** (0.47 percent long: the Sun's pull shortens the real month and a rail does not model it; the real month in the file made the
  load warn, at every world made, that the period is not the one the mass gives), so that a ship on the Moon's orbit keeps pace with the Moon.
- **Axes and hand:** the ecliptic's north is the level's **+y**, the vernal equinox **+x**, and the ecliptic's +Y is the level's **-z** (so that the hand is the same). Every orbit is counter-clockwise looking down its normal,
  as the planets' are seen from the north. Tests place the bodies against JPL Horizons (`tests/cosmos_level.rs` at J2000, `tests/cosmos_series.rs` over six thousand years).
- **Spin:** the axis is the IAU's north pole as a direction in the level and the period is 360 degrees over the rate of the prime meridian, negative for Venus and Uranus (the IAU's pole is the north side of the invariable
  plane, and they turn backward about it). The poles are the report's values **evaluated at J2000**, so for Mars (a long term of 0.4 and 1.6 degrees) and Neptune (0.5 degrees of declination) not the constant terms; Neptune's
  rate is the 2015 report's (15.966 hours; the fact sheet's 16.11 is from Voyager); the Moon's pole is the mean-Earth axis without the libration series (1.6 degrees from the real pole at J2000). **The angle of the prime
  meridian at time 0 is 0, and not the real one (the ground of a body is not its real ground), but for the Earth**, whose turn is real for the sake of dates: its axis goes round the ecliptic's pole in 25,772 years, its day is counted from the equinox, and its +x is where Greenwich was.
- **Heights.** A body's ground reaches the real extremes about its mean radius: Mercury -5.38 to +4.48 km, Venus -2.9 to +11.0 (**weakly sourced**: the lowest figures are from an unreviewed page quoting Pioneer Venus),
  Earth -10.935 to +8.849, the Moon -9.129 to +10.792, Mars -8.2 to +21.3. **The Sun has none: a smooth ball** (no hills at all). **The four giants have no ground: the figures are the IAU's Table 4 for the 1 bar level, the only
  published ones, whose basis the report does not state:** Jupiter -102 to +31 km, Saturn -205 to +8, Uranus 0 to +28, Neptune 0 to +14 (Galileo saw cloud heights vary by 30 km near the Great Red Spot, which agrees for
  Jupiter). They are solid ground here, as the owner said. The noise of a planet reaches 1.47 to 1.53 times its `hill_height` either way over a sphere (**[measured]**, 600,000 directions for each of the ten sizes,
  `docs/history/spikes/cosmos/relief_probe.rs`), so the hill height is a third of the range and the mean radius is moved to the middle of the range. The largest hills are 2^k voxels with 2^k not over the radius (a few
  continents round the body) and the smallest 2^11, two kilometres: the ground is smooth where a ship lands. The seed of each body is a number of its own, so the Earth is the same in every world (the Earth's, 144, is the one of 100 to 400 whose ground at the pole where players arrive is within 50 metres of
  the planet's radius and flat to 50 metres for ten kilometres round it: a launch pad and not a mountain top, which the first seed was, 6.5 kilometres up).
- **Air (2026-12-20, mine).** How high above the mean radius a ship is in the air and goes on no rail (`atmosphere_radius` of the body file; `specs/time-warp-spec.md`, section 10): the Earth 100 km (the Karman line), Mars 125,
  Venus 250, each giant 1,000 above its 1 bar level. Round figures of where a spacecraft is said to enter, not measurements of the game's. The others have none.
- **Materials: none new.** The bodies are of the family `planet_v2`, as the first planet is: the ground is the game's grass, dirt and stone (the blocks the planet has had since it was made; the owner's rule is
  that no *new* hard-coded material is made: no water, no ice, no sand), and the **deposits of the materials of the world's secret**, drawn for each body as for the first planet. **[mine]** I took "the materials will be
  randomly generated" to mean what the first planet already does; if the owner means that the whole ground of every body is generated materials (no grass, dirt and stone), that is a new version of the family
  (`planet_v3`) and a change to the files.

## What changed in the engine (the limits that were set for a planet of 64 kilometres)

The first planet is 1 percent of the Earth's size and several limits had been set where an `f32` was exact to a hundredth of a voxel at 131 kilometres and then kept when positions became `f64`. A walker stood
on a planet of any size (**[measured]**: Earth-sized in a pack, before any change), and a free ship **fell through** any planet over some 130 kilometres in radius (**[measured]**: 500 kilometres and the Earth's,
with `tests/big_planets.rs`, which fails on the old code). Four changes, each with a test that fails without it:

1. **A planet's body in a frame is there when its ground is near the frame, and not only its middle** (`grid_bodies`, `PLANET_REACH_BRICKS`): a ship over the Earth's ground is 200,000 bricks from the Earth's middle.
2. **What a planet carries is what is within 120,000 voxels of its ground** (`server_world.rs`, `GREATEST_INFLUENCE`; it was 120,000 from its middle, which for ground of more than 80 kilometres was inside it): a walker
   dropped over a planet of the Earth's size that goes round at 100 m/s landed 950 m from where it was over it (**[measured]**) and now lands within a centimetre. Planets of 80 kilometres of ground and less, the first
   planet among them, have the sphere they had. What a planet keeps carrying is kept 30,000 voxels farther out and not a quarter of the whole radius (`kept_out_to`).
3. **A body's ground may reach 100 million bricks** (`data_packs`, `GREATEST_EXTENT_BRICKS`; it was 1 million: 32,000 kilometres, which no giant and not the Sun fits in).
4. **Bodies are made parents first** (`game_shell`, `parents_first`): the Moon's file sorts before the Moon's planet's, and a body that goes round another was an error unless its file sorted after it. A ring of bodies and a
   body that goes round what is not there are still refused.

5. **The game's own late bodies** (`game_shell`, `PackageSpec::late_builtin_bodies`): made after those of the packs, as far as what goes round what allows (a body of a pack that goes round the Earth of the solar system
   is made after it).

And the arrival of a player (`landing.rs`): a level may name the body players arrive on (`arrival_body`: the Earth in Cosmos); without one it is the first planet (a level that has one planet, as before). It may also say where on it (`arrival_spot`): in
Cosmos the equator at longitude 0 (the owner, 2026-12-22), where a new world begins at noon; without one it is the pole.

## Measured

(release build, this machine, one server and a loopback client in a test; numbers of the tests, not of a window)

- **A walker stands on a planet of the Earth's size** (6,371 km, hills of 100 voxels, in a pack; before any change): lands and stands in a third of a second of setting up, as on the first planet.
- **A free ship fell through every planet over some 130 km in radius** (500 km: down 1,900 m in 20 seconds, still falling; the Earth's: the same), and rests on the ground of all three sizes since the change
  (`tests/big_planets.rs`): its base at the top of the highest ground under it to a ten-thousandth of a voxel.
- **A raft at rest on the ground at the equator of an Earth-sized planet that turns in 86,164 s (465 m/s) and goes round at 20 m/s stays on its ground**: in the planet's own coordinates it moved 1e-4 m in five
  seconds, and goes round with the ground at 464.6 m/s against the planet's middle (`tests/big_planets.rs`).
- **A ship in a circle 400 km over the Earth** (7,672 m/s, in the level of the solar system, with the Earth going round the Sun at 30 km/s): a minute of play later its distance from the Earth's middle is the circle's to a
  millimetre and its speed against the Earth to 0.0002 m/s (`tests/cosmos_flight.rs`). **It is on a rail round the Earth**, which is the game's rule for a ship that nothing disturbs, so this says that the rail
  is fitted at the Earth's real size and that the ship is carried through the Earth's own motion, not that the physics holds a circle; the next test does that.
- **A ship pushed up from the ground of the Earth** with twice its weight for 170 seconds crosses the edge of what the Earth carries (120 km up) without a jump (the path from the Earth's middle bends by under
  2 metres a tick, where a speed taken wrong at the edge would be 1,500) and, let go at 142 km going 1,694 m/s, climbs to **298,337 metres, where the energy says 298,339** (`2 / (2/r - v^2/GM)`, with the GM
  of the Earth): it is pulled by the Earth's real pull the whole way, in the frame that goes with the Earth and then in the world's.
- **What it costs:** about **0.5 milliseconds a tick** for the whole of that flight (ten bodies on rails, one ship and the Earth's ground; 500 ticks in 0.22 to 0.29 seconds), a hundredth of a tick.
  **In a world whose players never go to the level** the ten bodies cost **0.27 milliseconds a tick** (a server tick with a player standing in the first level: 0.030 ms without them, 0.30 with, over 1,000 ticks,
  three rounds), a half of a percent of a tick of 50: their rails are worked out every tick in numbers of 128 bits or more. It could be nothing if a level's rails were not worked out while nobody is in it;
  **not done** (the owner's call: it makes a planet's place a function of the time it was last looked at, which a rail is not now).

## What it does not do, and what the owner should know

- **(Done 2026-12-22, another way than proposed: see "Bodies far off" below. What follows is as it was.) Planets are drawn only out to 10,000 km** (`Cave::grid_detail().maximum_distance` is one number for every planet of every level, 1e7 voxels, which was "a hundred of the first planet's radii"), so from the Earth the
  Moon, the Sun and the other planets are **not drawn at all**, and the Earth itself is drawn only from within 1.6 of its radii: **a map of the solar system would show nothing**. The remedy is one number or
  a distance by planet (about 500 of its radii: where it is a few pixels across), and it is **not done**: the same number sets the fog's radius and the nodes the server is asked for, the test `planet.rs` pins it to 1e9 or
  less (so that the far side of a star is not asked for), and I could not look at it: a view in the test harness never settles when the camera does not move with a planet that goes round at 30 km/s, and
  there is no window here. **This is the first thing to try in a window.** (Tried 2026-12-22: the view follows a moving planet now, so both of the last two reasons are gone; the distance is as it was.)
- **(Done 2026-12-22.) The sky and the light of the Sun are not built**: see "The Sun's light" below.
- **A walker aboard a body feels the pull of the other bodies in full, except the Sun's** (the frame is in free fall with the planet, which leaves out only what the planet goes round): on the Earth that is the Moon's
  pull, 3e-6 of the Earth's, and the way up turns by a hundred-millionth of a turn a second. It is the rule of every planet on a rail, and it is small here; **not changed**.
- **The Moon's month on its ellipse is 27.45 days** (the Earth's mass alone; the real one is 27.32). The Moon itself goes by its series and keeps the real month; a ship that goes round it is not touched by the difference.
- **Time warp and dates** were built after this level (`time-warp-spec.md`): `/time rate` and `/time set` with real dates.
- **The planets are on rails and do not feel one another or a ship** (as every planet): no perturbation of the Moon's orbit, no tide.
- **Distances:** the Earth is 150 million kilometres from the Sun, Neptune 4.5 billion. Coordinates are `i128` bricks and `f64` offsets; the rails are worked out in 128-bit numbers.

## Bodies far off (2026-12-22)

The ground of a planet is drawn within 10,000 km of it (`Cave::grid_detail`), as before. **A body beyond that is painted on the sky** as a ball: in the direction it is from the camera, as much of the view as it takes up,
lit from the Sun, under whatever is drawn (a hill, a planet's ground, a ship). Its colour and whether it shines are in its body file (`far_look`; the package tells clients, so a world made before has them).

- **Not by drawing its ground from farther, which was proposed and said yes to (about 500 radii):** a mesher of a planet costs 10 to 37 ms a picture however far off it is (measured 2026-12-22, `history/build-log.md`), and from the Earth
  even 500 radii does not reach the planets: they are seen at thousands of their radii.
- **Sizes. [mine]** A disc is drawn four times as big as it is, up to the size the sun has in the sky of the other levels (1.15 degrees to the radius), from which it is as it is; so the Sun and the Moon are nearly equal, as in
  the real sky, and neither is a speck. A body too small for a disc is a point of 2.5 pixels, evenly lit: the planets from the Earth are a thousandth of a pixel to a quarter of one, and would not be seen at all.
- **What is where (from the arrival place, on the equator at longitude 0):** the Sun is 67 degrees up when a world begins, sets at about 18:00 and is straight under at midnight; the points that are planets come and go
  with it. `/time set` and `/time skip` move the hour.
- **Not done:** the colours are one per body and are not the ground's: within 10,000 km the Moon or Mars turns to what its ground is, which is grass and stone (question 1); Saturn has no rings; nothing names the points,
  which look much like stars at night; the map (in a level with planets, with perspective) shows them from where its camera is, and was not looked at.

## The Sun's light (2026-12-22)

The owner said yes to the real Sun lighting the ground. **A level with a body that shines is lit from it**: the light comes from where that body is from the camera; the Sun's own ball is not in the way of its light;
the planets' balls still are (night, and an eclipse by the Moon); the stars stand still in the level, so they wheel over a planet as it turns; the sky's colour, the sunset and the lights' levels are those of the
level's `sun`, whose twenty-minute day is used for nothing else here. A day is the planet's own, 24 hours at the normal rate of time, and `/time rate` shortens it.

- `.time` says the time where the player is, by the Sun over the planet under them (none in space, or at a pole). `.time HH:MM` pins it for that player as the hour **over the place they stand**: overhead at 12, in the
  east at 6, in the west at 18, underfoot at midnight. **[mine]** On a planet that turns the other way (Venus, Uranus) the hours run backwards.
- **A player put on the ground of a planet that turns boards it before moving** (`movement.rs`, `board_turning_ground`), stood up from the ground and at rest on it. Found by the test: a body put in the level was at
  rest against the middle of the planet, and on boarding slid west at the 465 metres a second of the ground (380 m in ten seconds). The pole has no such speed, so it had not been seen. The same was so of `/tp` onto a
  turning planet.
- **Not done:** the blue of the air is one colour for every planet and for the Moon; the Sun does not light a lamp's side shading; Linux and the integrated GPU are not looked at.

## Questions for the owner

1. **Is "no new hard-coded materials" met by the family the first planet has** (grass, dirt, stone and the deposits of generated materials), or should the ground of a body be all generated materials? (The second needs a new
   version of the generator, `planet_v3`, and is not small.)
2. **The Sun and the Moon** are in the level (the planets are eight). Say if either should go.
3. **(Answered yes, 2026-12-22: "The Sun's light".) Do you want the real Sun to light the level?**
4. **(Answered, 2026-12-22: the equator.) Where should a player arrive?** (A launch to the east from there starts with 465 m/s of the Earth's spin.)
5. **(Answered yes, 2026-12-11, and built 2026-12-22 as a painted ball, below.) May planets be drawn from farther?** (see the first item of "What it does not do": a distance by planet of about 500 of its radii, so that the Moon, the Sun and the planets are seen from where a few pixels are
   seen, and a map has something to show.) I would do it next and look at it in a window with you.
