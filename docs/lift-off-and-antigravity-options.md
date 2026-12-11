# Weight, mass and getting off the ground (research and options, 2026-12-11)

**Options; nothing is built** apart from `engine/physics/tests/weight_apart_from_mass.rs`, which pins what the engine does with a weight that is not the mass. The owner asked (2026-12-11) whether
gravitational and inertial mass can be separated in Cave, whether either could be negative, what would happen in real life, and for unconventional ways to make antigravity and to help new players leave
the ground quickly with easier fuel and thrust. Tags: **[measured]** a program was run; **[read]** from the code; **[computed]** a throwaway script of mine; **[agent]** a research agent's reading of a page I did not
open; **[inference]** mine.

## The short answer

- **The passive gravitational mass of a ship can be split from its inertial mass for the price of one multiplication, and it may be negative. [measured]** A ship pulled by a share `r` of its weight speeds up by `r` times the pull
  (exactly: 1, 0.5, 0.1 and 2 give 5, 2.5, 0.5 and 10 m/s^2 at a pull of 5); with `r` below nothing it rises, and rests against a roof like anything that rests. A walker pulled upward falls to the ceiling, stands on it
  head down and walks along it. Both are tests now.
- **The inertial mass must never be negative. [measured]** A body of a negative inertial mass obeys a push the wrong way round in free space and is not stopped by a contact: it fell through the floor and passed through a
  roof, and a positive cube and a negative one of the same size that touched reached 65 kilometres a second in two seconds. The solver is not built for it and a ship must not be given it (a ship whose masses sum to nothing or less has no mass
  properties today, which is right [measured, `weight_apart_from_mass.rs`], and per-block negative inertial masses must not be added: **[inference]** a ship that sums above nothing can still have an inertia tensor that is not positive, which I did not try).
- **In real life the masses are not separated and nothing propellantless works. [agent]** Passive gravitational and inertial mass agree to 2 x 10^-15, and antimatter falls down. Negative mass is consistent on paper (Bondi 1957) and runs away: a positive mass and a negative one chase each other
  and accelerate forever, which is why a negative mass cannot stand on a floor. The claimed antigravity and reactionless drives (Podkletnov, Woodward, EmDrive, lifters) are refuted, contested or ionic wind. What does work is a rocket, a track (a mass driver), a head start from a spinning planet and, where there is air, buoyancy. See "Real life".
- **The planet already makes lift-off cheap, and fuel does not exist yet. [read, computed]** A circular orbit is 798 m/s and escape 1,129 m/s (radius 63,710 m, pull 10); the dev engine pushes 200 kN with no fuel, one block
  of it lifts 19 other blocks at the pull of 10, and engines are creative only. A chemical ascent flown well takes 27 percent of the lift-off mass as propellant and a plain gravity turn 40 (Kerbal Space Program's Kerbin takes about 3.5 km/s of delta-v, two to four times as much). So the questions that decide how hard a new player's first launch is are the ones of the survival engine and fuel that are not designed yet; antigravity is a
  **second** matter, and a good one to have as content (rare materials, pads) and not as the way in. **Cutting the weight and not the inertia is the one thing here that real life cannot do and that saves fuel** (the orbit speed falls with it).
- **Recommended** (opinion, moderate confidence; details below): design the first engine and fuel to the numbers of "What a first ship costs" (a thrust over weight of about 2, any block as propellant); build a per-block gravitational ratio (small) and let a few rare
  generated materials carry it; keep ships with a ratio off rails at first; build a launch rail later, and consider a spinning planet. Do not build negative inertial mass, a propellantless drive or a switchable weight field that costs nothing.

## What the engine does with mass today

| Part | What it does | Where |
|---|---|---|
| Inertial mass of a ship | the sum of `engine:density * filled / 512` kilograms for each voxel, with the centre and tensor of inertia from the same sums; a ship whose sum is not above nothing has **no** properties and is not weighed | `engine/physics/src/mass.rs`; `grid_bodies/src/plugin.rs` (`MassMoments`, `set_mass`) **[read]** |
| Passive gravitational mass of a ship | **the same number**: each tick the plugin applies `force = field * record.mass` to the centre of mass (Rapier's own gravity is zero in the plugin), so every ship falls alike by construction | `plugin.rs`, `apply_gravity` **[read]** |
| Active gravitational mass | only a ship of 10^19 kilograms or more pulls (`PULLING_MASS`); `gravity_at` leaves out any pull of mass `<= 0`; planets pull by `G * mass` (`mass_parameter_of`) | `voxel_space/src/gravity.rs`; `server_world.rs`; `coasting.rs` **[read]** |
| Walkers | no mass in the step: gravity is an acceleration, and the walker's up is against it (so it walks on a wall or a ceiling) | `physics/src/character.rs`; `tests/oriented.rs` (sideways), the new test (upward) **[measured]** |
| Rails | a ship at rest from pushes goes on an orbit fitted from its place and speed and `mu` (`Orbit::from_place`), and **the fit refuses a `mu` of nothing or less** | `world_storage/src/fit_orbit.rs`; `wide_kepler/src/fit.rs:51` **[read]** |
| Engines | `ENGINE_THRUST` 200,000 N a block at full throttle, no fuel, no gimbal, only while someone sits; the pilot's hover assist holds a ship up against any pull | `games/voxunami_cave/src/flight.rs`, `ships.rs` **[read]** |
| Suit thrusters | 350 N on 75 kg: 4.67 m/s^2, so a walker cannot hover at the first planet's 10 (weight 750 N) and adds to a jump there; the jump is 3.6 m/s | `character.rs` **[read]** |
| Atmosphere | none that pushes: there is a sky to draw and a drag in the pilot's hover assist, but no air to buoy, brake or lift | grep of the engine **[read]** |

The first planet: radius 63,710 m, surface pull 10 m/s^2 (owner), held and not spinning (`planet-spec.md`); a planet's `spin` is a data field of a recipe (`rails-and-recipes-spec.md`).

## What was measured on the engine

A throwaway program (`docs/history/spikes/physics/negative_mass_probe.rs`, run on the real `BodyWorld` with Rapier, 8,000 kilogram cube, a tick of a twentieth of a second) and the tests that keep its safe half.

| Case | Result |
|---|---|
| Force of `r` times the weight, `r` = 1, 0.5, 0, -1, 2, after 1 s | speed -5, -2.5, 0, +5, -10 m/s: exactly `r` times the pull; `r` = 0 does not move at all |
| `r` = -1 with a roof at 32 | rises, stops with its top at the roof (bottom at 30.00), speed 0, stable for 250 ticks |
| Inertial mass -8,000 (inertia positive or negative), pushed +x with 10 kN | speed -1.25 where the positive one gets +1.25: Rapier takes it in free space |
| Inertial mass -8,000 on a floor, pull as for a negative mass (it should fall) | goes through the floor to -21 and on |
| Inertial mass -8,000 against a roof | goes through it |
| Positive cube (8,000) at 10 m/s hits a positive one at rest | both 5 m/s, momentum kept |
| Positive at 10 m/s hits an equal **negative** one at rest | both reach -65,710 m/s (backward) in 40 ticks, and go on; the sum of mass times speed is kept, which is why a check of momentum does not notice |
| Negative at 10 m/s hits a positive one at rest | both reach +133,000 m/s (forward) |
| Negative hits negative | behaves as two positives |
| Walker, pull [0, +5, 0], roof from height 20 | falls, grounded at 1.63 below the roof, up = [0, -1, 0], speed 0; then walks 4 voxels along it in a second |

**Not run:** a ship with a ratio on a rail; a ship with a ratio inside the frame of a moving planet; a negative ratio near a planet over many seconds; a player in a window. **What I did not build:** anything of the options below.

## What a first ship costs (the numbers the on-ramp rests on)

**[computed]** twice, with two guidances in throwaway scripts (`docs/history/spikes/physics/ascent_gravity_turn.py` and `ascent_skimming.py`, run with `python`; no air; the first planet; a push of the stated thrust over the full weight on the ground, held constant; chemical 300 s unless said). The physics agent's own script gave the first
table to the digit **[agent, agreed]**.

- **A skimming ascent**: the push is steered to hold the height, so none of it climbs. The least a pilot who flies well can spend.
- **A gravity turn**: straight up for 4 s, a kick of a degree, then thrust along the speed until the orbit clears the ground by 500 m. What a plain pilot gets: **about half as much again** in propellant (40 percent against 27 at a thrust over weight of 1.5). (Crude below a thrust-to-weight of 1.5: it did not reach orbit, which says nothing of whether a better guidance does.)

| Thrust over weight | Skimming: delta-v, burn, propellant of the lift-off mass | Gravity turn: propellant, burn |
|---|---|---|
| 1.01 | 1,792 m/s, 177 s, 46 percent | none reached |
| 1.05 | 1,373 m/s, 131 s, 37 percent | none reached |
| 1.2 | 1,070 m/s, 89 s, 31 percent | none reached |
| **1.5** | 928 m/s, 62 s, 27 percent | 40 percent, 79 s |
| **2** | 861 m/s, 43 s, 25 percent | 39 percent, 57 s |
| 3 | 823 m/s, 27 s, 24 percent | 36 percent, 35 s |
| 5 | 807 m/s, 16 s, 24 percent | 34 percent, 20 s |

**[agent]** Kerbin of Kerbal Space Program takes about 3.5 km/s, against 0.8 to 1.5 here. The least possible (an orbit of 798 m/s at once) is 24 percent at 300 s, 17 at 450 s, 3 at 3,000 s. **Above a thrust-to-weight of about 2 nothing is gained; below 1.2 the fuel climbs steeply** (a push that barely beats the weight spends the burn holding the ship up).
At 450 s a skimming ascent at 1.5 needs 19 percent, a gravity turn 29; at 3,000 s 3 and 4.

- **Hovering is the expensive thing a beginner can do:** it burns `g / exhaust speed` of the ship's mass every second, 0.34 percent at 300 s, so a minute of hover is 18 percent of the ship **[agent, checked: 10 / 2,942]**. A hover assist that is free (creative's) hides the one lesson a launch teaches.
- **An electric engine saves fuel and cannot lift off for want of power:** a ship of 10 tonnes at a thrust of its weight needs about 2.5 GW at 3,000 s (`F v / 2 eta`, eta 0.6) **[computed]**; real hardware gives 34 mN a kilowatt (NEXT: 237 mN at 6.9 kW) **[agent]**. In the game the engine's power is a number the game chooses.
- **A ship of 100 blocks** (1,000 kg each) at 1.5 needs 7.5 of the dev engine's 200 kN blocks and 27 to 40 blocks of propellant: **a payload of 52 to 65 blocks**, if fuel is any block thrown at 2.9 km/s. **Fuel is not what makes a launch hard here; the thrust-to-weight rule and a pilot who knows it are.**

**A head start** (a spin, or a launch rail) of speed along the ground before ignition, skimming, thrust over weight 1.5, 300 s **[computed]**:

| Head start | 0 | 111 | 222 | 334 | 400 | 600 | 700 m/s |
|---|---|---|---|---|---|---|---|
| Propellant | 27 percent | 23 | 19 | 16 | 13 | 7 | 3 |

**A ship pulled by only a share `r` of its weight** (the same engines, a push of 1.5 times the **full** weight, skimming): at `r` = 1, 0.75, 0.5, 0.25 the orbit speed is 798, 691, 564, 399 m/s and the propellant is 27, 22, 18, 13 percent (the gravity turn: 40, 35, 27, 19). A weight cut that stays on in orbit
**lowers the orbit**, and at `r` = 0 there is none.

**A launch rail** to the circular speed: `v^2 / 2a` of track, **[computed]** 10.8 km at 3 g, 3.2 km at 10 g, 1.6 km at 20 g, at 0.088 kWh a kilogram whatever the length (the agent's script, which took the pull as 10, gave 10.6 and 3.2 km). **[agent]** O'Neill's test driver reached 40 m/s at 33 g; a rail that gives 200 m/s needs about 100 m at
20 g (checked: 40,000 / 392 = 102 m); NASA's study of a 3 km mountain track found about 80 percent more payload for an expendable rocket (a Wikipedia summary, not read).

## Real life

**[agent]** (a research stream that read pages through a small summarising model: every figure is second-hand, and the primary papers it could not read are Bondi's table, Forward's text and the Nature paper of ALPHA-g. **[inference]** are the agent's or mine, and said.)

**The three masses.** Inertial mass resists a push; passive gravitational mass is what a field pulls on; active gravitational mass is what makes the field. The weak equivalence principle says passive is in proportion to inertial for every material: it holds to about 2 x 10^-15 (MICROSCOPE 2022,
eta = (-1.5 +- 2.3 +- 1.5) x 10^-15) and 10^-13 by torsion balance and lunar ranging; Newton's third law needs active in proportion to passive and holds to 4 x 10^-14 (lunar ranging 2023). General relativity has no action and reaction, so Bondi (1957) treated all three as separable.
**Antimatter falls down:** antihydrogen fell at about 0.75 g with an uncertainty of 0.2 to 0.3 g (ALPHA-g 2023: consistent with 1 g, against repulsion), and its inertial mass is positive. **Every test is of positive masses; none probes a negative sign.** So **in real life the two masses are not separated**: a game that does it does it by decree,
as Space Engineers does with its artificial mass.

**Negative mass.** Bondi found no contradiction if all three masses are negative: negative matter **repels everything** (a positive body and a negative one both accelerate away from it) while positive matter **attracts everything** (both accelerate toward it), a push accelerates a negative mass **opposite** to the push, and so a positive mass and a negative one **chase each other: the positive flees and the negative follows, both accelerating steadily in one line without end** (the runaway; Forward's "diametric drive" of 1990), with the momentum
and the kinetic energy of an equal pair both staying zero (Bonnor called it preposterous; Luttinger had the Newtonian pair in 1951). **Established:** the pair is consistent; Schwarzschild with a negative mass is a solution; the positive-energy theorem forbids a negative total mass for ordinary matter; no particle has been seen. **Speculative:** Farnes's 2018 negative-mass fluid as dark matter and dark energy, which he calls a toy model and Socas-Navarro finds does not fit the halos.

- **A floor, a wall and a liquid [inference]:** a floor can only push, a push on negative inertia accelerates the body **into** it, so a negative mass cannot rest on a floor or be held by a container; pushed on a wall it presses harder until it breaks through. **This is what our solver did (measured above): negative bodies fell through floors and roofs.**
  **The blow-up of a pair in our solver is a numerical one** (65 km/s in 2 s, and growing, and not the steady `G m / r^2` of Bondi's), the same character and not the same physics.
- **Negative ballast in a ship [inference]:** a lump of `-|m|` bolted to a ship of `M` makes net `M - |m|`; the ship falls at `g`, hover thrust and fuel scale with the net, and **the mass ratio for a given delta-v does not change** (it depends on delta-v over exhaust speed). **A real negative mass, which obeys the equivalence principle, cuts the push needed and not the fuel share. The fuel share falls only when the weight is cut and the inertia is not** (our `r` below one),
  because that also lowers the orbit speed. This is the one thing the game can do that real life cannot, which is the reason to do it.
- **Real negative effective mass** (a spin-orbit-coupled condensate in 2017, acoustic and mechanical metamaterials, holes at the top of a band) is the response of a quasiparticle in a medium: the lattice takes the momentum and the sample's mass is positive. It is not a gravitational mass and no use for weight.

**Propellantless and antigravity claims, by status [agent]:** the Mach-effect or Woodward thruster is **contested, leaning refuted** (the Dresden torsion balances found the signal fell as the balance improved and put it down to vibration); the EmDrive is **refuted** (2021: thermal and magnetic artifacts, three orders of magnitude);
Podkletnov's shielding is **fringe** (Woods 2001 and Hathaway 2003 saw nothing); a Biefeld-Brown lifter is an **ionic wind in air, not antigravity** (a 2.5 kg glider flew 40 to 45 m in 2018; no thrust in vacuum was reported); the Alcubierre drive is **speculative mathematics** that needs a negative energy density (about 10^11 times the visible universe's mass for a wall of
hundreds of Planck lengths); the Casimir negative energy is **measured and tiny**. **None is a basis for anything; the honest game version of each is a power cost.**

**What works [agent, with my checks where marked]:**
- **The rocket** is the floor: 24 percent propellant at 300 s for an orbit at once, 27 for a good skimming ascent (checked), and **hovering costs 0.34 percent of the ship a second** (checked). Nuclear thermal gives 850 to 1,000 s but a thrust over weight near 7 against 70 for chemical. Electric cannot lift off (above).
- **A mass driver or a maglev track** gives speed without propellant: 3.2 km at 10 g to the orbit speed here, 0.09 kWh a kilogram against 31 MJ a kilogram on the Earth; the launch loop (Lofstrom's: 2,000 km long, 17 GW, never built) and the orbital ring (about 9 kWh/kg) are Earth-sized.
- **A space elevator** needs 48 MPa per (kg/m^3) on the Earth (steel gives 0.2 to 0.3, nanotubes are not made long); for this planet with a day of an hour, the synchronous orbit is 237 km up and needs about 0.39, which steel-class material meets, with a taper of 4.7 **[agent's arithmetic, not checked]**; the Moon and Mars already work with real materials.
- **Buoyancy:** displaced air is 1.28 g a litre, a vacuum sphere of 10 m lifts about 5 tonnes at sea level, buckling is the limit; a balloon needs an atmosphere, and a scale height of 8.3 km is **an eighth of this planet's radius** (the Earth's is about a seven-hundredth), so an atmosphere here is a choice and a thick one. Rockoons reached 21 km.
- **Levitation by field** does not scale: a frog at 16 teslas; water at 10 m/s^2 needs `B dB/dz` of 1,400 T^2/m. **Gravity assists, the Oberth effect and staging** give nothing at lift-off (at a mass ratio near 1.3 staging gains little).
- **Spin:** a day of an hour gives 111 m/s eastward at the equator, of 30 minutes 222, of 10 minutes 667 (84 percent of the orbit speed, **and then the equator weighs 30 percent as much in real life** (`w^2 R` is 70 percent of the pull): a planet near breaking up; this engine does not take the weight from a spin, **[inference]**).

## What other games do

**[agent]** (pages read by the agent, one research stream; several wikis blocked it, and what rests only on a search summary is said so. I did not re-read the pages.)

- **Space Engineers is the nearest game, and it split weight from mass in effect.** Its Earth-like planet is 120 km across at 1 g, its moons 19 km at 0.25 g. A flat gravity generator is a box of up to 150 m a side with a field from -1 g to +1 g at about 0.57 MW; fields add as
  vectors; it moves only players, loose items and grids that carry **Artificial Mass** (a powered block that "creates" 50,000 kg of mass for gravity to pull, while it weighs 9,544 kg and draws 0.6 MW). **Planetary gravity weakens the generators, and the wiki calls the effect
  "negligible on planets": artificial gravity is a space tool and does not help lift-off (the reading that this was meant is the agent's, no developer says so).** Marek Rosa calls artificial gravity a gameplay compromise. Players report that a gravity drive's acceleration upsets the dampers and autopilot.
- **Thrust in Space Engineers:** a hydrogen thruster of the large grid gives 1.08 MN for 1,420 kg (about 760 N/kg), an ion thruster 345.6 kN for 4,380 kg (79 N/kg, 3.36 MW); the launch guide says thrust must beat weight, about 9.81 kN a tonne at 1 g, cargo counted, hydrogen "the only practical
  choice for first-time players". Its second game's tutorial overloads the starter ship with ore, and the forum answers split three ways (add thrust, warn, teach). **Ours is 200 N/kg per engine block at 1,000 kg a block: between its ion and its hydrogen.**
- **Kerbal Space Program:** a tenth the scale of the Earth with a dense planet, advised launch thrust-to-weight 1.2 to 1.5 (below 1 "won't make an inch"), beginners told to budget 3,800 to 4,000 m/s; its remedies for beginners are staging (few parts at first) and tutorials. Nothing was found on why a tenth.
- **Mechanisms for weight in other games:** Mass Effect's element zero raises or lowers **mass** inside a field (lore: cheap surface-to-orbit with low mass, artificial gravity with high; it says nothing of inertia, which would move with it); a Minecraft add-on's Levitite Core cancels a ship's **weight** (one core a ship,
  thrusters and a controller still needed); Valkyrien Skies lets a light enough ship float by buoyancy; Besiege's balloon has a buoyancy and a mass of its own; Starbound and Galacticraft give each body its own pull (moons half, so jumps are higher); Outer Wilds and Terraria bound flight by a budget that refills
  on the ground or at set places; No Man's Sky makes a launch cost a refillable charge and no more (a cheap gate); Elite's flight assist counters your own thrust inputs.
- **What the agent found no source for:** a game that documents how a weight-only field feels against a mass-only one; design writing on hover assist or an autopilot as onboarding; starter-thrust or catapult tuning. **[inference of the agent, and mine]** a weight-only field gives free hover but leaves turning and braking as sluggish as the ship was, and ends in free fall, so it does not make orbit trivial by itself if it fades
  with the pull; a mass-reduction field makes every thrust better everywhere, orbit included, so it must be bound by power or a hard cap.

## The options

Sizes: **S** a day or two with its tests; **M** a phase; **L** more. Every option that declares a property moves the golden pins as phase 5 of the squishy blocks did (9 pins, 440 bytes in each package): plan for the re-pin.

### A. Weight apart from mass (the unconventional answer, and cheap)

**A1. A gravitational ratio on a block, S to M.** A property `engine:gravity_charge` (thousandths, signed, default 1,000 = "weighs what it is heavy"; or an additive signed mass beside `engine:density`). The plugin sums two numbers a ship: its inertial mass (as now) and its gravitational mass
(density times the ratio, summed), and `apply_gravity` multiplies the field by the second: one line, `plugin.rs:3035`. The ship's ratio `r` is the second over the first. Everything else is bookkeeping: a second sum beside `MassMoments`, the property read like the density,
the pin of the new sum (a ship with all ratios 1,000 must come out **bit for bit** as now), the readout of weight against mass in the flight HUD, and `weigh`-style commands that say both. **Rules that must hold:** the inertial mass of a ship must stay above nothing; the gravitational mass of a block may be below nothing;
a ship's total gravitational mass may be below nothing (it rises).

**A2. Rails for a ratio, M.** **[inference]** An object whose every pull is `r` times the normal moves exactly as a normal object would in a universe whose every mass parameter is multiplied by `r`, and the sphere of influence (a ratio of pulls) does not change. So the rail code, which takes `mu` as an argument,
works for `r > 0` if the ship's fit uses `r * mass_parameter_of(planet)`; the fit refuses `mu <= 0` (`wide_kepler/src/fit.rs:51`), so a ship with `r <= 0` must stay a free body (not on a rail) until a repulsive branch is written, which is a job for `wide_kepler` and not small. A ship that goes in the frame of a moving planet
leaves out the pull of what the planet goes round, which is right for `r = 1` only: for another ratio the leftover `(1 - r)` times that pull should be added, or left out as small and said so. **Not run.**

**A3. Rare materials that weigh less than they are heavy, S once A1 is built.** The generated materials already carry properties drawn from the world's secret (a rare one is squishy, 1 in 80 of the metals). A **buoyant ore** is a material with a ratio drawn from a share of its own: for example one material in 100, a ratio from -0.5 to 0.6, tied to what shows (the owner chose
tied properties) to the **lightest tenth of densities**, so a pale light stone is the one that floats. Mixed with ordinary blocks a ship's ratio is the mass-weighted mean, which is a **ballast puzzle** (neutral buoyancy at a chosen share), and a hull of pure buoyant ore rises by itself. The numbers and the odds are mine to propose, the owner's to set. It needs a place near the spawn where a new player finds some, or the
cheapest first ship is the one that cannot be built: planets' deposits are drawn from the secret and are not placed for the player today.

**A4. A walker's ratio, S.** The suit or a boot as an item with a ratio below one: a higher jump (a jump of `3.6^2 / 2g` is 0.65 m at a pull of 10 and 1.3 m at 5, and a ratio of 0.3 makes it 2.2 m), a walk on the ceiling for a negative one. The walker's step takes an acceleration, so this is a multiplication of the pull given to `step_with_gravity` [measured]. What must be settled is whether a walker may be pulled upward by a boot
(a fall off the world into the sky, and a stuck player).

**A5. A pad that lifts what is over it, M.** A block (power, a radius) that gives ships whose centre is in its box an extra acceleration up, like Space Engineers' flat generator. **Momentum must be kept to be honest: the force on the ship is a force on the pad's ship, and the pad rests on the planet,** so a pad on the ground pushes the planet (a magnetic or acoustic cushion: it needs the ground, which is the real-life condition of every levitation that works).
That makes it a **lift pad and not a weight cut**: it works within its radius and stops at its edge, so it gives a first few hundred metres of free climb and no orbit. What must be guarded: stacked pads sum (Space Engineers lets fields exceed 1 g), so a limit of one per ship or a cap.

**What A must never become:** a field or block that can be switched on at the bottom of a lift and off at the top gives back the work of the fall: lift a mass with the weight off, put the weight on and let it fall into a generator. The engine has no generator that works from weight today; any later one, and any switch for a ratio, must charge at least `m g h` for the switch or must not be built.

### B. Make the push cheap (does not touch the masses)

**B1. Fuel is a block, or any block, M with the survival engines.** The reason the first ship is hard is the number of kilograms it must throw away: 27 to 40 percent of it with a chemical engine (24 at the very least), 3 to 4 with an electric one that needs a power the game must give. If a propellant is **any** block (dirt, a bucket of stone; O'Neill's mass-driver reaction engine threw lunar soil)
a tank is a box of ordinary blocks and the player carries what is under their feet; the exhaust speed is the engine's choice. A voxel game has the most of this resource of any.
**B2. A launch rail, M to L.** A track of blocks and a carriage that is a ship held on a line (the joints and cars exist) and pushed with the force of an engine for the length of the track, giving 200 to 800 m/s before ignition (the head-start table above: **600 m/s leaves 7 percent propellant**, 334 leaves 16); with a ship bound to an aim it is a project for a mid-game base, at the equator or on a mountain. The track's length is the player's
work, the energy is 0.088 kWh a kilogram at the full orbital speed, and it must not be a free ride to orbit: a rail that gives under about a quarter of the orbit speed is a help and one that gives the whole is the game.
**B3. Hover and ascent assists, S to M.** Hover assist exists in creative (`/ship pilot`). A survival version that holds the ship up at a cost of thrust, and an ascent aid that points the nose to hold the height (the skimming ascent of the table, 27 percent against a plain pilot's 40), teaches the rule and is the most-found beginner help **[agent]**; it must be off above an altitude so that it does not fly the orbit for the player. **A hover that burns fuel (0.34 percent of the ship a second) is the lesson that a thrust-to-weight of 2 is the least waste.**
**B4. The first body: a moon, data only.** A second body with a pull of 2.5 and a radius of 5 km has a circular orbit of `sqrt(g R)` = 112 m/s **[computed]**, a seventh of the planet's. A pack can declare it (moons are in the recipe format); the first planet keeps the owner's 10. It is the Space Engineers pattern (moons at 0.25 g) and what Starbound and Galacticraft do. The step up to the planet must be taught.
**B5. A fast spin, data only (the recipe's `spin`; the owner's first planet is held).** `2 pi R / period` at the equator, eastward: a period of 3,600 s gives 111 m/s (propellant 27 to 23 percent), 1,800 s gives 222 (19), **1,200 s gives 334 (16 percent)**; the physics agent's 600 s gives 667, 84 percent of the orbit speed, and
then the equator weighs 30 percent less in real life, a planet near breaking up. **[inference]** with no air the whole of it is kept. **A new player stands at the pole (decided), where a spin gives nothing**, so a spin makes the equator the place to launch from, which is a first goal and a map to learn. **Not tried:** what a walker, a ship at rest on the ground and the bricks of the ground do on a spinning planet in this engine, and
whether the walker's weight should fall with the spin (this engine would not).

### C. An atmosphere (the conventional answer; L)

Balloons, wings, rotors and a parachute all need a medium, and the engine has none. **[inference]** An atmosphere of an exponential density (a scale height of 8 km as on the Earth, or tuned) would give buoyant gas cells whose lift is the density of the gas in a block against the air (the block densities exist), wings and rotors as blocks, aerobraking and the thrust-and-drag curve of every engine
(the ion thruster of Space Engineers works at 30 percent in thick air **[agent, from a summary]**). It is the largest change here and the one that gives a gentle ramp (a balloon, then a plane, then a rocket); it is not unconventional, and a weight ratio is the cheap way to fake it.

### Do not build

- **Negative inertial mass** (measured above): the solver breaks, and a pair of equal and opposite ones runs away.
- **A propellantless drive** as a physical idea: a block that pushes its own ship with no reaction already exists (the dev engine), and **every** honest version in real physics needs negative mass and runs away, while the ones that were tried in a laboratory are refuted or contested (see "Real life"). If a fuel-free engine is wanted as content it is a **power** question and a game one, and it is the least interesting way to be easy.
- **A mass-reduction field that is always on**: it makes every thrust better everywhere, orbit included **[inference]**; if one is wanted it must be bound by power and by a hard cap (Space Engineers' fields cost 0.57 to 0.6 MW **[agent]**).

## Recommendation

(Opinion; confidence moderate. The order is the one that makes each step verifiable and worth having if the next is never built.)

1. **Decide the survival engine and fuel to the numbers above first** (B1, B3, and the first ship's table), because it fixes what "hard" is and everything else is a way around it: **a first engine with a thrust over weight of about 2 for a ship** (above that nothing is gained, below 1.2 the fuel climbs) and any block as propellant; the electric engine as a later part that needs a power.
2. **Data-only helps, if the owner wants them** (B4 a moon, B5 a spin): the cheapest, and they change the first world, which is the owner's.
3. **A1, then A3, then A4** (a ratio on a block, rare buoyant materials, a boot): about a phase together, with the re-pin, and the part that is fun in a window: a ship of ore that rises, a ceiling to walk on. **Confidence: high that it works (measured); low about the feel (not tried in a window); the odds and ranges are a guess.**
4. **A2 only if** a ship with a ratio must go on a rail (a free body costs the physics world and the exactness the owner wants); until then, **a ship whose ratio is not 1 must stay off rails**, which is a one-line rule in the plugin and the safe default.
5. **B2 (a launch rail)** as a mid-game project; **A5 (a pad)** if a starter structure is wanted that does not need a rail.
6. **C (an atmosphere)** only as a decision of its own: it is a game about flight and not a feature of this one.

## Questions for the owner

1. May a ship or a walker be pulled **upward** (a ratio below nothing), or must the ratio stay between 0 and 1? Below nothing it climbs without end: a ship at a ratio of -0.1 leaves the planet and is still going at about 360 m/s far away, with no fuel (`sqrt(2 * 0.1 * g R)`, **[computed]**), and has to be stopped by something.
2. Does survival have **fuel**, and is a propellant any block? (B1)
3. Are **rare buoyant materials** wanted, with what odds, and found where? (A3)
4. May a ship with a ratio **not 1 stay off rails** for now? (A2)
5. Is a second body (a low-pull moon, B4) acceptable as the first world's first step, or must a new player start on the planet of 10?
6. May the first planet spin (B5), so that the equator is the place to launch from, or is it held as decided?

## What I did not verify

A ship with a ratio on a rail or in a moving frame; the feel of any of it in a window; the odds and ranges of A3, which are mine; the ascent tables beyond the two guidances (a skimming ascent and a crude gravity turn: a real pilot lies between them); every statement tagged **[agent]**, which rests on pages I did not read (and on search summaries where the agent says so);
spin and a launch rail on the engine; whether a pad's force on the planet can be applied (the planet is held or on a rail and is not pushed by anything today).
